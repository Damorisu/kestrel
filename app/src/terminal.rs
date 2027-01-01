use crate::link::{Caller, Trouble};
use kestrel_base::id::Id;
use kestrel_guard::mask;
use kestrel_proto::{Call, Mode, Refusal, Reply, Watch};
use kestrel_sys::{
    process::{Signal, terminate},
    signal::SignalPipe,
    terminal::take_terminal,
};
use std::ffi::OsString;
use std::io::{Read, Write, stdin, stdout};
use std::net::{SocketAddr, TcpStream};
use std::os::fd::AsFd;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::thread;
use std::time::{Duration, Instant};

const SHELL: &str = "/bin/zsh";
const OWN: [&str; 2] = ["KESTREL_BIN", "KESTREL_TERMINAL"];
const UNSTARTED: u8 = 127;
const STOPPED: [u8; 2] = [130, 131];
const PAUSE: Duration = Duration::from_millis(100);
const PATIENCE: Duration = Duration::from_secs(15);
const BEAT: Duration = Duration::from_millis(50);
const STEADY: Duration = Duration::from_secs(60);
const FIRST: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 1_000 });
const CHECK: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 5_000 });
const GRACE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 30 });
const ANSWER: Duration = Duration::from_secs(2);
const LEAVING: Duration = Duration::from_secs(5);
const MAX_AGAIN: u32 = 5;

fn shell() -> PathBuf {
    let shell = std::env::var_os("SHELL").map(PathBuf::from);
    let shell = shell.filter(|shell| shell.is_absolute() && shell.is_file());
    shell.unwrap_or_else(|| SHELL.into())
}

fn plain(shell: &Path) -> Command {
    let mut command = Command::new(shell);
    for key in OWN {
        command.env_remove(key);
    }
    command
}

fn code(status: ExitStatus) -> u8 {
    let signal = status.signal().map(|signal| signal.saturating_add(128));
    let code = status.code().or(signal);
    code.and_then(|code| u8::try_from(code).ok())
        .unwrap_or(UNSTARTED)
}

fn say(text: &str) {
    let mut out = stdout().lock();
    let _ = writeln!(out, "{text}");
    let _ = out.flush();
}

fn wrapped(shell: &Path) -> &'static [&'static str] {
    match shell.file_name().and_then(|name| name.to_str()) {
        Some("fish") => &["exec $argv"],
        _ => &["exec \"$@\"", "kestrel"],
    }
}

fn begin(caller: &Caller, id: Id) -> Option<Reply> {
    let start = Instant::now();
    loop {
        match caller.join(Mode::Command).ok()?.ask(Call::Begin { id }) {
            Err(Trouble::Refused(Refusal::Working)) if start.elapsed() < PATIENCE => {
                thread::sleep(PAUSE);
            }
            answer => return answer.ok(),
        }
    }
}

fn answers(port: u16, path: &str) -> bool {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&address, ANSWER) else {
        return false;
    };
    let limits = stream.set_read_timeout(Some(ANSWER));
    let limits = limits.and_then(|()| stream.set_write_timeout(Some(ANSWER)));
    let request =
        format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    let mut head = [0; 12];
    let sent = limits.and_then(|()| stream.write_all(request.as_bytes()));
    let heard = sent.and_then(|()| stream.read_exact(&mut head));
    heard.is_ok() && head.starts_with(b"HTTP/1.") && matches!(head.get(9), Some(b'2' | b'3'))
}

struct Keeper<'a> {
    ask: &'a dyn Fn(Call) -> Option<Reply>,
    id: Id,
    watch: Watch,
    signals: Option<&'static SignalPipe>,
}

impl Keeper<'_> {
    fn heard(&self, signal: Signal) -> bool {
        self.signals.is_some_and(|signals| signals.take(signal))
    }

    fn check(&self, start: Instant, told: &mut Option<bool>) {
        let Some((port, path)) = self.watch.port.zip(self.watch.health.as_ref()) else {
            return;
        };
        let healthy = answers(port, path);
        let known = healthy || told.is_some() || start.elapsed() >= GRACE;
        if *told != Some(healthy) && known {
            *told = Some(healthy);
            let id = self.id;
            let _ = (self.ask)(Call::Pulse { id, healthy });
        }
    }

    fn attend(&self, child: &mut Child, start: Instant) -> (u8, bool) {
        let (mut by_hand, mut leaving) = (false, None::<Instant>);
        let (mut told, mut next) = (None, start + FIRST);
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let code = code(status);
                    return (code, by_hand || STOPPED.contains(&code));
                }
                Ok(None) => {}
                Err(_) => return (UNSTARTED, true),
            }
            by_hand |= self.heard(Signal::Int) | self.heard(Signal::Quit);
            if self.heard(Signal::Term) {
                let _ = terminate(child.id().cast_signed());
                (by_hand, leaving) = (true, Some(Instant::now()));
            }
            if leaving.is_some_and(|since| since.elapsed() >= LEAVING) {
                let _ = child.kill();
            }
            if Instant::now() >= next {
                self.check(start, &mut told);
                next = Instant::now() + CHECK;
            }
            thread::sleep(BEAT);
        }
    }

    fn rest(&self, wait: Duration) -> bool {
        let start = Instant::now();
        while start.elapsed() < wait {
            let stop = [Signal::Int, Signal::Quit, Signal::Term];
            if stop.into_iter().any(|signal| self.heard(signal)) {
                return false;
            }
            thread::sleep(BEAT.min(wait));
        }
        true
    }

    fn keep(&self, mut run: Command) -> u8 {
        let mut again = 0;
        loop {
            let start = Instant::now();
            let (code, by_hand) = match run.spawn() {
                Ok(mut child) => self.attend(&mut child, start),
                Err(error) => {
                    say(&format!("kestrel: {error}"));
                    (UNSTARTED, true)
                }
            };
            let _ = take_terminal(stdin().as_fd());
            if start.elapsed() >= STEADY {
                again = 0;
            }
            if by_hand || !self.watch.restart.follows(code) || again >= MAX_AGAIN {
                return code;
            }
            let wait = FIRST * (1 << again);
            again += 1;
            say(&format!(
                "\u{1b}[2mexit {code}  again in {}s ({again}/{MAX_AGAIN})\u{1b}[0m",
                wait.as_secs()
            ));
            if !self.rest(wait) {
                return code;
            }
            if (self.ask)(Call::Again { id: self.id }).is_none() {
                say("kestrel: the scripts changed; look at them in the app and trust them again");
                return code;
            }
        }
    }
}

pub(crate) fn work(home: &Path, id: Id, shell: &Path) -> Option<PathBuf> {
    let caller = Caller::new(home.to_owned());
    let ask = |call| caller.join(Mode::Command).ok()?.ask(call).ok();
    let Reply::Begun {
        folder,
        command,
        program,
        watch,
    } = begin(&caller, id)?
    else {
        return None;
    };
    let folder = PathBuf::from(folder);
    let mut run = plain(shell);
    run.args(["-l", "-i", "-c"]);
    let shown = match (command, program.first()) {
        (Some(command), _) => {
            run.arg(&command);
            mask(&command)
        }
        (None, Some(name)) => {
            run.args(wrapped(shell)).args(&program);
            Path::new(name).file_name()?.to_string_lossy().into_owned()
        }
        (None, None) => return Some(folder),
    };
    say(&format!("\u{1b}]2;{shown}\u{7}\u{1b}[1m$ {shown}\u{1b}[0m"));
    let start = Instant::now();
    let watch = watch.unwrap_or(Watch::nothing());
    if let Some((variable, port)) = watch.variable.as_ref().zip(watch.port) {
        run.env(variable, port.to_string());
    }
    run.current_dir(&folder);
    let signals = SignalPipe::install(&[Signal::Int, Signal::Quit, Signal::Term]);
    let keeper = Keeper {
        ask: &ask,
        id,
        watch,
        signals: signals.ok(),
    };
    let code = keeper.keep(run);
    let seconds = start.elapsed().as_secs();
    say(&format!("\u{1b}[2mexit {code}  {seconds}s\u{1b}[0m"));
    let _ = ask(Call::Finish { id, code });
    Some(folder)
}

pub(crate) fn run(home: &Path, id: Id) -> std::io::Error {
    let shell = shell();
    let mut last = plain(&shell);
    match work(home, id, &shell) {
        Some(folder) if folder.is_dir() => drop(last.current_dir(folder)),
        Some(_) => {}
        None => say("kestrel: the daemon does not know this terminal"),
    }
    let mut name = OsString::from("-");
    name.push(shell.file_name().unwrap_or_default());
    last.arg0(name).exec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn a_signal_is_told_the_way_a_shell_tells_it() {
        for (raw, expected) in [(0, 0), (3 << 8, 3), (15, 143)] {
            assert_eq!(code(ExitStatus::from_raw(raw)), expected);
        }
    }

    #[test]
    fn a_shell_does_not_inherit_the_helpers_own_variables() {
        let shell = plain(Path::new("/bin/sh"));
        let changed: Vec<_> = shell.get_envs().collect();
        let removed = ["KESTREL_BIN", "KESTREL_TERMINAL"];
        assert_eq!(changed, removed.map(|key| (OsStr::new(key), None)));
    }
}
