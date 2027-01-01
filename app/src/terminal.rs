use crate::link::{Caller, Trouble};
use kestrel_base::id::Id;
use kestrel_guard::mask;
use kestrel_proto::{Call, Mode, Refusal, Reply};
use kestrel_sys::{process::Signal, signal::SignalPipe, terminal::take_terminal};
use std::ffi::OsString;
use std::io::{Write, stdin, stdout};
use std::os::fd::AsFd;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::thread;
use std::time::{Duration, Instant};

const SHELL: &str = "/bin/zsh";
const OWN: [&str; 2] = ["KESTREL_BIN", "KESTREL_TERMINAL"];
const UNSTARTED: u8 = 127;
const PAUSE: Duration = Duration::from_millis(100);
const PATIENCE: Duration = Duration::from_secs(15);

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

pub(crate) fn work(home: &Path, id: Id, shell: &Path) -> Option<PathBuf> {
    let caller = Caller::new(home.to_owned());
    let ask = |call| caller.join(Mode::Command).ok()?.ask(call).ok();
    let Reply::Begun {
        folder,
        command,
        program,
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
    let _held = SignalPipe::install(&[Signal::Int, Signal::Quit]);
    let start = Instant::now();
    let code = match run.current_dir(&folder).status() {
        Ok(status) => code(status),
        Err(error) => {
            say(&format!("kestrel: {error}"));
            UNSTARTED
        }
    };
    let _ = take_terminal(stdin().as_fd());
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
