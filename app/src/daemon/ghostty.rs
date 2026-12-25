use kestrel_base::id::Id;
use kestrel_proto::Refusal;
use kestrel_sys::process::{ExitStatus, Io, Signal, Spawn};
use std::io::Read;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

const OSASCRIPT: &str = "/usr/bin/osascript";
const OPEN: &str = include_str!("open.applescript");
const SHOW: &str = include_str!("show.applescript");
const LONGEST: Duration = Duration::from_secs(150);
const PAUSE: Duration = Duration::from_millis(20);
const MAX_TOLD: u64 = 4 << 10;
const MAX_HANDLE: usize = 100;
const UNFOUND: i32 = -1728;
const UNLISTED: i32 = -1719;
const BARRED: i32 = -1743;
const UNASKED: i32 = -1744;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Spot {
    pub(super) window: String,
    pub(super) terminal: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Job {
    Open {
        id: Id,
        folder: String,
        window: Option<String>,
    },
    Show(Spot),
}

pub(super) fn perform(job: &Job) -> Result<Option<Spot>, Refusal> {
    match job {
        Job::Open { id, folder, window } => {
            let program = std::env::current_exe().ok();
            let program = program.and_then(|path| path.into_os_string().into_string().ok());
            let program = program.ok_or(Refusal::Unopened)?;
            let window = window.as_deref().unwrap_or_default();
            let told = tell(OPEN, &[&program, folder, &id.to_string(), window])?;
            spot(&told).map(Some).ok_or(Refusal::Unopened)
        }
        Job::Show(spot) => tell(SHOW, &[&spot.terminal]).map(|_| None),
    }
}

pub(super) fn is_handle(text: &str) -> bool {
    (1..=MAX_HANDLE).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_graphic())
}

fn spot(told: &str) -> Option<Spot> {
    let (window, terminal) = told.trim().split_once(' ')?;
    let whole = is_handle(window) && is_handle(terminal);
    whole.then(|| Spot {
        window: window.to_owned(),
        terminal: terminal.to_owned(),
    })
}

fn refusal(told: &str) -> Refusal {
    let code = told.rsplit_once('(').and_then(|(_, rest)| {
        let (code, _) = rest.split_once(')')?;
        code.parse().ok()
    });
    match code {
        _ if told.contains("syntax error") => Refusal::Absent,
        _ if told.contains("macos-applescript") => Refusal::Disabled,
        Some(BARRED | UNASKED) => Refusal::Barred,
        Some(UNFOUND | UNLISTED) => Refusal::Missing,
        _ => Refusal::Unopened,
    }
}

fn read(pipe: Option<impl Read>) -> String {
    let mut bytes = Vec::new();
    if let Some(pipe) = pipe {
        let _ = pipe.take(MAX_TOLD).read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn tell(script: &str, values: &[&str]) -> Result<String, Refusal> {
    let unopened = |_| Refusal::Unopened;
    let mut spawn = Spawn::new(Path::new(OSASCRIPT)).map_err(unopened)?;
    spawn.args(["-e", script]).map_err(unopened)?;
    spawn.args(values).map_err(unopened)?;
    spawn.cwd(Path::new("/")).map_err(unopened)?;
    spawn.stdout(Io::Pipe).stderr(Io::Pipe);
    if let Some(home) = std::env::var_os("HOME") {
        spawn.env("HOME".as_ref(), &home).map_err(unopened)?;
    }
    let mut child = spawn.spawn().map_err(unopened)?;
    let start = Instant::now();
    let status = loop {
        match child.try_wait().map_err(unopened)? {
            Some(status) => break status,
            None if start.elapsed() < LONGEST => thread::sleep(PAUSE),
            None => {
                let _ = child.signal(Signal::Kill);
                break child.wait().map_err(unopened)?;
            }
        }
    };
    if status == ExitStatus::Exited(0) {
        Ok(read(child.stdout.take()))
    } else {
        Err(refusal(&read(child.stderr.take())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_two_plain_handles_make_a_spot() {
        let made = spot("tab-group-600 A1B2-C3\n").unwrap();
        assert_eq!(
            (&*made.window, &*made.terminal),
            ("tab-group-600", "A1B2-C3")
        );
        let long = format!("{} a", "w".repeat(101));
        for told in ["", "one", "a  b", "a b c", "가 b", &long] {
            assert_eq!(spot(told), None, "{told}");
        }
    }

    #[test]
    fn each_failure_of_ghostty_has_its_own_reason() {
        for (told, expected) in [
            ("17:50: syntax error: … (-1728)", Refusal::Absent),
            (
                "execution error: AppleScript is disabled by the macos-applescript configuration. (-10000)",
                Refusal::Disabled,
            ),
            ("execution error: 허용되지 않음 (-1743)", Refusal::Barred),
            ("execution error: … (-1744)", Refusal::Barred),
            ("execution error: … (-1728)", Refusal::Missing),
            ("execution error: … (-1719)", Refusal::Missing),
            ("execution error: … (-1712)", Refusal::Unopened),
            ("", Refusal::Unopened),
        ] {
            assert_eq!(refusal(told), expected, "{told}");
        }
    }

    #[test]
    fn values_reach_a_script_as_they_are() {
        let script = "on run argv\nreturn (item 1 of argv) & \"|\" & (item 2 of argv)\nend run";
        let odd = "/가 나/\"$(id)\" `id` 'x'";
        assert_eq!(tell(script, &[odd, ""]).unwrap(), format!("{odd}|\n"));
        let missing = "tell application id \"com.example.none\" to activate";
        assert_eq!(tell(missing, &[]), Err(Refusal::Absent));
    }
}
