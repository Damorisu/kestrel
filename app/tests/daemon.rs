#![cfg(test)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::thread;
use std::time::{Duration, Instant};

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        static LAST: AtomicU32 = AtomicU32::new(0);
        let name = format!("kp-{}-{}", std::process::id(), LAST.fetch_add(1, Relaxed));
        let home = std::env::temp_dir().join(name);
        fs::create_dir(&home).unwrap();
        Self(home)
    }

    fn command(&self, program: &Path, words: &[&str]) -> Command {
        let mut command = Command::new(program);
        command.args(words).env("HOME", &self.0);
        command
    }

    fn kestrel(&self, words: &[&str]) -> Command {
        self.command(Path::new(env!("CARGO_BIN_EXE_kestrel")), words)
    }

    fn run(&self, words: &[&str]) -> (Option<i32>, String, String) {
        self.finish(self.kestrel(words))
    }

    fn finish(&self, mut command: Command) -> (Option<i32>, String, String) {
        let Output {
            status,
            stdout,
            stderr,
        } = command.output().unwrap();
        let text = |bytes| String::from_utf8(bytes).unwrap();
        (status.code(), text(stdout), text(stderr))
    }

    fn daemon(&self) -> Daemon {
        let mut daemon = self.kestrel(&["daemon"]);
        let child = daemon.stderr(Stdio::null()).spawn().unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        let running = format!("running  pid {}  ", child.id());
        while !self.run(&["status"]).1.starts_with(&running) {
            assert!(Instant::now() < until);
            thread::sleep(Duration::from_millis(5));
        }
        Daemon(child)
    }

    fn socket(&self) -> PathBuf {
        self.0.join(".kestrel/run/kestreld.sock")
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Daemon(Child);

impl Daemon {
    fn signal(mut self, name: &str) -> Option<i32> {
        let mut kill = Command::new("/bin/kill");
        let sent = kill.args([name, &self.0.id().to_string()]).status();
        assert!(sent.unwrap().success());
        self.0.wait().unwrap().code()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn nothing_is_started_by_asking() {
    let home = Home::new();
    let nothing = (Some(1), "not running\n".to_owned(), String::new());
    assert_eq!(home.run(&["status"]), nothing);
    assert_eq!(home.run(&["stop"]).0, Some(0));
    assert!(fs::read_dir(&home.0).unwrap().next().is_none());
}

#[test]
fn commands_that_need_a_daemon_start_a_single_one_that_stays() {
    let home = Home::new();
    let mut asking = Vec::new();
    for _ in 0..4 {
        let mut command = home.kestrel(&["projects"]);
        command.stdout(Stdio::null()).stderr(Stdio::piped());
        asking.push(command.spawn().unwrap());
    }
    for asked in asking {
        let asked = asked.wait_with_output().unwrap();
        let told = String::from_utf8(asked.stderr).unwrap();
        let answered = told.is_empty() || told.starts_with("refused: not allowed");
        assert!(answered, "{told}");
    }
    let shown = home.run(&["status"]).1;
    let pid = shown.strip_prefix("running  pid ").unwrap();
    let pid = pid.split_whitespace().next().unwrap();
    let mut ps = Command::new("/bin/ps");
    let parent = ps.args(["-o", "ppid=,tty=", "-p", pid]).output().unwrap();
    let parent = String::from_utf8(parent.stdout).unwrap();
    let parent: Vec<_> = parent.split_whitespace().collect();
    assert_eq!(parent, ["1", "??"]);
    let run = fs::read_dir(home.0.join(".kestrel/run")).unwrap();
    assert_eq!(run.count(), 2);
    let mut kill = Command::new("/bin/kill");
    assert!(kill.args(["-TERM", pid]).status().unwrap().success());
    let until = Instant::now() + Duration::from_secs(20);
    let mut gone = Instant::now();
    while gone.elapsed() < Duration::from_millis(500) {
        if home.socket().exists() {
            gone = Instant::now();
        }
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(home.run(&["status"]).1, "not running\n");
}

#[test]
fn a_daemon_that_nobody_needs_ends_by_itself() {
    let home = Home::new();
    let mut daemon = home.daemon();
    let start = Instant::now();
    assert_eq!(daemon.0.wait().unwrap().code(), Some(0));
    let took = start.elapsed();
    let expected = Duration::from_secs(2)..Duration::from_secs(9);
    assert!(expected.contains(&took), "{took:?}");
    assert!(!home.socket().exists());
}

#[test]
fn only_one_daemon_runs_for_a_home() {
    let (home, other) = (Home::new(), Home::new());
    let daemon = home.daemon();
    let (code, _, told) = home.run(&["daemon"]);
    assert_eq!(
        (code, told.as_str()),
        (Some(1), "daemon: already running\n")
    );
    let second = other.daemon();
    assert!(home.socket().exists() && other.socket().exists());
    assert_eq!(second.signal("-INT"), Some(0));
    assert_eq!(daemon.signal("-TERM"), Some(0));
    assert!(!home.socket().exists() && !other.socket().exists());
}

#[test]
fn a_killed_daemon_leaves_nothing_in_the_way() {
    let home = Home::new();
    assert_eq!(home.daemon().signal("-KILL"), None);
    assert!(home.socket().exists());
    assert_eq!(home.run(&["status"]).1, "not running\n");
    let daemon = home.daemon();
    assert_eq!(daemon.signal("-TERM"), Some(0));
}

#[test]
fn another_build_is_turned_away_whatever_it_is_called() {
    let home = Home::new();
    let daemon = home.daemon();
    let other = home.0.join("kestrel");
    fs::copy(env!("CARGO_BIN_EXE_kestrel"), &other).unwrap();
    let same = home.finish(home.command(&other, &["status"]));
    assert_eq!(same.0, Some(0), "{same:?}");
    let mut sign = Command::new("/usr/bin/codesign");
    sign.args(["--force", "--sign", "-", "--identifier", "other"]);
    assert!(sign.arg(&other).output().unwrap().status.success());
    for words in [
        ["status"].as_slice(),
        &["stop"],
        &["projects"],
        &["add", "/tmp"],
    ] {
        let (code, shown, told) = home.finish(home.command(&other, words));
        assert_eq!((code, shown.as_str()), (Some(1), ""), "{words:?}");
        assert!(told.starts_with("refused: a different build"), "{told}");
    }
    assert_eq!(daemon.signal("-TERM"), Some(0));
}

#[test]
fn everything_it_writes_is_private() {
    let home = Home::new();
    let daemon = home.daemon();
    let mode = |name: &str| {
        let path = home.0.join(".kestrel").join(name);
        fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777
    };
    for folder in ["", "run", "logs", "state"] {
        assert_eq!(mode(folder), 0o700, "{folder}");
    }
    for file in ["run/kestreld.lock", "run/kestreld.sock", "logs/daemon.log"] {
        assert_eq!(mode(file), 0o600, "{file}");
    }
    assert_eq!(daemon.signal("-TERM"), Some(0));
    let root = home.0.join(".kestrel");
    fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
    let (code, _, told) = home.run(&["daemon"]);
    let refused = "daemon: cannot use ~/.kestrel privately\n";
    assert_eq!((code, told.as_str()), (Some(1), refused));
}

#[test]
#[ignore = "speed"]
fn speed_a_daemon_with_nothing_to_do_rests() {
    let home = Home::new();
    let daemon = home.daemon();
    let spent = || {
        let pid = daemon.0.id().to_string();
        let mut ps = Command::new("/bin/ps");
        let shown = ps.args(["-o", "cputime=", "-p", &pid]).output();
        let text = String::from_utf8(shown.unwrap().stdout).unwrap();
        let (minutes, seconds) = text.trim().split_once(':').unwrap();
        minutes.parse::<f64>().unwrap() * 60.0 + seconds.parse::<f64>().unwrap()
    };
    let before = spent();
    thread::sleep(Duration::from_secs(2));
    assert!(spent() - before < 0.02);
}
