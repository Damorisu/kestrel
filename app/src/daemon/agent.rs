use super::fence::Scratch;
use super::guard::is_guarded;
use crate::state::{ROOT, private};
use kestrel_agent::{
    Adapter, Heard, Look, Screen, Verdict, adapter, arguments, environment, errand, listed,
    listing, watch,
};
use kestrel_base::atomic;
use kestrel_guard::{mask, mask_lines, mask_text};
use kestrel_json::{Limits, Value, jsonl};
use kestrel_proto::{Act, Checkup, Provider, Refusal, Setup};
use kestrel_sys::{
    fs::{Dir, ensure_private_dir},
    process::{Child, ExitStatus, Io, Signal, Spawn},
};
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex, PoisonError,
    mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
};
use std::thread;
use std::time::{Duration, Instant};

const SHARED: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];
const SYSTEM: [&str; 4] = ["/usr/bin", "/bin", "/usr/sbin", "/sbin"];
const PASSED: [&str; 6] = ["USER", "LOGNAME", "SHELL", "LANG", "LC_ALL", "LC_CTYPE"];
const TEMPORARY: &str = "TMPDIR";
const CODEX: &str = "codex";
const OPEN: &str = "/usr/bin/open";
const INSTRUCTIONS: &str = "instructions.md";
const WATCH: &str = "guard";
const RULES: &str = "Rules of this app:\n\nGrep leaves out files that look like secrets (.env, private keys, credentials), and the user is asked before anything else reads one. Read such a file only when the task needs it, and say why first. Do not look for another way around this.\n";
const OWN_GUIDE: &str = ".claude/CLAUDE.md";
const GUIDES: [&str; 2] = ["CLAUDE.md", "AGENTS.md"];
const MAX_GUIDE: u64 = 64 << 10;
const MAX_WORDS: usize = 2 << 10;
const MAX_LISTING: u64 = 64 << 10;
const LINES: usize = 64;
const LAST_WORDS: Duration = Duration::from_millis(500);
const LEAVING: Duration = Duration::from_millis(if cfg!(test) { 500 } else { 5_000 });
const PATIENCE: Duration = Duration::from_millis(if cfg!(test) { 500 } else { 2_000 });
const PAUSE: Duration = Duration::from_millis(20);
const GREETING: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 15 });
const SIGNING_IN: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 11 * 60 });
const QUIET: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 1_000 });
const PIECE: usize = 4 << 10;
const MAX_SAID: usize = 1 << 20;

pub(super) enum Told {
    Heard(Value),
    Ended(Option<ExitStatus>, String),
}

pub(super) struct Runner {
    pub(super) process: Option<kestrel_sys::lineage::ProcInfo>,
    pen: Option<SyncSender<Vec<u8>>>,
    child: Arc<Mutex<Child>>,
}

pub(super) struct Task<'a> {
    pub(super) provider: Provider,
    pub(super) program: &'a Path,
    pub(super) folder: &'a Path,
    pub(super) arguments: &'a [OsString],
    pub(super) scratch: Option<Scratch>,
}

fn with(child: &Mutex<Child>) -> std::sync::MutexGuard<'_, Child> {
    child.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn folders(home: &Path) -> Vec<PathBuf> {
    let own = home.join(".local/bin");
    if cfg!(test) {
        return vec![own];
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::split_paths(&path).filter(|folder| folder.is_absolute());
    let mut folders = vec![own];
    for folder in SHARED.map(PathBuf::from).into_iter().chain(path) {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    folders
}

pub(super) fn is_program(path: &Path) -> bool {
    let known = path.metadata().ok();
    known.is_some_and(|known| known.is_file() && known.permissions().mode() & 0o111 != 0)
}

fn find(home: &Path, name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        let path = PathBuf::from(name);
        return Some(path).filter(|path| path.is_absolute() && is_program(path));
    }
    let folders = folders(home).into_iter();
    let mut all = folders.map(|folder| folder.join(name));
    all.find(|program| is_program(program))
}

pub(crate) fn locate(home: &Path, setup: &Setup) -> Result<PathBuf, Refusal> {
    let program = match &setup.command {
        Some(command) => find(home, &errand(command, "").ok_or(Refusal::Invalid)?.program),
        None => find(home, setup.provider.name()),
    };
    program.ok_or(Refusal::Uninstalled)
}

fn paths(home: &Path) -> Option<OsString> {
    let mut paths = folders(home);
    for folder in SYSTEM.map(PathBuf::from) {
        if !paths.contains(&folder) {
            paths.push(folder);
        }
    }
    std::env::join_paths(paths).ok()
}

fn guide(file: File, title: &str) -> Option<String> {
    let mut bytes = Vec::new();
    file.take(MAX_GUIDE).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let includes = |line: &str| {
        let name = line.trim().strip_prefix('@');
        name.is_some_and(|name| GUIDES.contains(&name))
    };
    let lines: Vec<_> = text.lines().filter(|line| !includes(line)).collect();
    let text = lines.join("\n");
    let text = text.trim();
    (!text.is_empty()).then(|| format!("{title}\n\n{text}\n"))
}

pub(super) fn guides(home: &Path, folder: &Path, own: &str) -> Vec<String> {
    let own = File::open(home.join(own)).ok();
    let own = own.and_then(|file| guide(file, "Instructions from the user:"));
    let workspace = Dir::open(folder).ok();
    let shared = GUIDES.iter().filter_map(|name| {
        let file = workspace.as_ref()?.open_file(Path::new(name)).ok()?;
        guide(file, &format!("Instructions of this workspace ({name}):"))
    });
    own.into_iter().chain(shared).collect()
}

pub(super) fn instruct(home: &Path, folder: &Path, dir: &Dir, id: &str) -> Option<PathBuf> {
    let rules = [RULES.to_owned()].into_iter();
    let guides: Vec<_> = rules.chain(guides(home, folder, OWN_GUIDE)).collect();
    atomic::write(dir, Path::new(INSTRUCTIONS), guides.join("\n").as_bytes()).ok()?;
    let own = home.join(ROOT).join(super::agents::FOLDER);
    Some(own.join(id).join(INSTRUCTIONS))
}

pub(super) fn stand_by(home: &Path, dir: &Dir, provider: Provider) -> Option<PathBuf> {
    let (file, text) = watch(provider)?;
    let file = Path::new(file);
    let within = ensure_private_dir(dir, Path::new(WATCH)).ok()?;
    let within = ensure_private_dir(&within, file.parent()?).ok()?;
    atomic::write(&within, Path::new(file.file_name()?), text.as_bytes()).ok()?;
    let own = home.join(ROOT).join(super::agents::FOLDER);
    Some(own.join(WATCH))
}

fn write(mut stdin: impl Write, lines: Receiver<Vec<u8>>) {
    for line in lines {
        if stdin.write_all(&line).is_err() {
            break;
        }
    }
}

fn keep_words(mut stderr: impl Read, words: &Mutex<String>) {
    let mut chunk = [0; 1024];
    let (mut screen, mut within) = (Screen::default(), false);
    let mut keep = |lines: String| {
        if lines.is_empty() {
            return;
        }
        let masked = mask_lines(&lines, &mut within);
        let mut words = words.lock().unwrap_or_else(PoisonError::into_inner);
        words.push_str(&masked);
        let extra = words.ceil_char_boundary(words.len().saturating_sub(MAX_WORDS));
        words.drain(..extra);
    };
    loop {
        match stderr.read(&mut chunk) {
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Ok(read) if read > 0 => screen.put(chunk.get(..read).unwrap_or_default()),
            _ => return keep(screen.rest()),
        }
        keep(screen.take());
    }
}

fn listen(stdout: impl Read, tell: &impl Fn(Told) -> bool) {
    let limits = Limits {
        max_bytes: jsonl::DEFAULT_MAX_LINE,
        ..Limits::default()
    };
    let mut lines = jsonl::Reader::from(stdout);
    loop {
        match lines.next_value(&limits) {
            Ok(Some((value, _))) => {
                if !tell(Told::Heard(value)) {
                    return;
                }
            }
            Err(jsonl::Error::Json(_) | jsonl::Error::LineTooLong) => {}
            Ok(None) | Err(jsonl::Error::Io(_)) => return,
        }
    }
}

fn pour(mut stdout: impl Read, pieces: &SyncSender<Vec<u8>>) {
    let mut piece = [0; PIECE];
    loop {
        let read = match stdout.read(&mut piece) {
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Ok(read) if read > 0 => piece.get(..read).unwrap_or_default(),
            _ => return,
        };
        if pieces.send(read.to_vec()).is_err() {
            return;
        }
    }
}

fn overhear(stdout: impl Read + Send, tell: &impl Fn(Told) -> bool) {
    let say = |text: &str| {
        let text = text.trim_end().trim_start_matches('\n');
        text.is_empty() || tell(Told::Heard(Value::String(text.to_owned())))
    };
    let (put, pieces) = sync_channel(LINES);
    thread::scope(|scope| {
        scope.spawn(move || pour(stdout, &put));
        let (mut screen, mut within) = (Screen::default(), false);
        let (mut said, mut gone, mut waits) = (0, 0, false);
        loop {
            let piece = match waits {
                true => pieces.recv_timeout(QUIET),
                false => pieces.recv().map_err(RecvTimeoutError::from),
            };
            waits = match piece {
                Ok(piece) => {
                    screen.put(&piece);
                    !screen.is_full()
                }
                Err(RecvTimeoutError::Timeout) => false,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            if waits {
                continue;
            }
            let text = mask_lines(&screen.take(), &mut within);
            said += text.len();
            if said > MAX_SAID {
                gone += text.lines().count();
            } else if !say(&text) {
                return;
            }
        }
        let rest = mask_lines(&screen.rest(), &mut within);
        if said + rest.len() > MAX_SAID {
            gone += rest.lines().count();
        }
        say(&match gone {
            0 => rest,
            gone => format!("… {gone}줄 줄임 …"),
        });
    });
}

fn leave(child: &Mutex<Child>) -> Option<ExitStatus> {
    let mut signals = vec![(PATIENCE, Signal::Kill), (LEAVING, Signal::Term)];
    let mut since = Instant::now();
    loop {
        let mut one = with(child);
        let ended = one.has_ended().ok()?;
        if ended && (signals.is_empty() || !one.has_company()) {
            return one.try_wait().ok()?;
        }
        let due = |(patience, signal): &mut (Duration, Signal)| {
            let left_behind = ended && *signal == Signal::Term;
            left_behind || since.elapsed() >= *patience
        };
        if let Some((_, signal)) = signals.pop_if(due) {
            let _ = one.signal_group(signal);
            since = Instant::now();
        }
        drop(one);
        thread::sleep(PAUSE);
    }
}

fn prepare(home: &Path, task: &Task) -> Option<Spawn> {
    let mut spawn = Spawn::new(task.program).ok()?;
    spawn.args(task.arguments).ok()?.cwd(task.folder).ok()?;
    let mut give = |name: &str, value: &OsStr| spawn.env(name.as_ref(), value).map(drop).ok();
    give("HOME", home.as_os_str())?;
    give("PATH", &paths(home)?)?;
    let scratch = task.scratch.as_ref();
    let scratch = scratch.map(|scratch| scratch.path().as_os_str().to_owned());
    if let Some(temporary) = scratch.or_else(|| std::env::var_os(TEMPORARY)) {
        give(TEMPORARY, &temporary)?;
    }
    for name in PASSED {
        if let Some(value) = std::env::var_os(name) {
            give(name, &value)?;
        }
    }
    if task.provider == Provider::Codex {
        private(home, CODEX).ok()?;
        give("CODEX_HOME", home.join(ROOT).join(CODEX).as_os_str())?;
    }
    for (name, value) in environment(task.provider) {
        give(name, value.as_ref())?;
    }
    spawn.new_session();
    Some(spawn)
}

fn visit(home: &Path, address: &str) -> Option<()> {
    let own = home.join(".local/bin/open");
    let mut spawn = Spawn::new(if cfg!(test) { &own } else { Path::new(OPEN) }).ok()?;
    spawn.args(["-u", address]).ok()?;
    spawn.env("HOME".as_ref(), home.as_os_str()).ok()?;
    let child = Mutex::new(spawn.spawn().ok()?);
    (leave(&child)? == ExitStatus::Exited(0)).then_some(())
}

fn list(home: &Path, task: &Task) -> Option<String> {
    let mut spawn = prepare(home, task)?;
    spawn.stdout(Io::Pipe);
    let mut child = spawn.spawn().ok()?;
    let stdout = child.stdout.take()?;
    let child = Mutex::new(child);
    let mut told = Vec::new();
    let status = thread::scope(|scope| {
        scope.spawn(|| stdout.take(MAX_LISTING).read_to_end(&mut told));
        leave(&child)
    });
    let told = String::from_utf8_lossy(&told).into_owned();
    (status == Some(ExitStatus::Exited(0))).then_some(told)
}

fn greeted(
    home: &Path,
    (runner, told): (&Runner, &Receiver<Told>),
    (mut adapter, patience): (Box<dyn Adapter>, Duration),
    checkup: &mut Checkup,
) -> Result<(), String> {
    runner.write(&adapter.greet());
    let start = Instant::now();
    let silent = || "대답하지 않습니다".to_owned();
    let guard = |_: &Look| Verdict::Ask(String::new());
    loop {
        let rest = patience.saturating_sub(start.elapsed());
        let message = match told.recv_timeout(rest).map_err(|_| silent())? {
            Told::Heard(message) => message,
            Told::Ended(_, words) => {
                let words = mask_text(&words);
                let first = words.lines().map(str::trim).find(|line| !line.is_empty());
                let first = first.map(mask);
                return Err(first.unwrap_or_else(silent));
            }
        };
        let heard = adapter
            .hear(&message, 0, &guard)
            .map_err(|unfit| unfit.0.to_owned())?;
        for heard in heard {
            match heard {
                Heard::Known { version, models } => {
                    (checkup.version, checkup.models) = (Some(version), models);
                    return Ok(());
                }
                Heard::SignedOut => checkup.signed_out = true,
                Heard::Act(Act::Trouble(why)) => checkup.trouble = Some(why),
                Heard::Visit(address) => {
                    visit(home, &address).ok_or("로그인할 브라우저를 열지 못했습니다")?;
                }
                Heard::Reply(reply) => drop(runner.write(&reply)),
                _ => {}
            }
        }
    }
}

fn meet(
    home: &Path,
    talk: (Box<dyn Adapter>, Duration),
    checkup: &mut Checkup,
) -> Result<(), String> {
    let provider = checkup.provider;
    let program = find(home, provider.name()).ok_or("설치되어 있지 않습니다")?;
    checkup.path = Some(program.display().to_string());
    if !is_guarded(provider, home) {
        return Err("묻지 않고 실행하게 설정되어 있습니다 (toolPermission)".to_owned());
    }
    let folder = home.join(ROOT).join(super::agents::FOLDER);
    let (tell, told) = sync_channel(LINES);
    let (opening, listing) = (arguments(provider, None), listing(provider));
    let task = |arguments| Task {
        provider,
        program: &program,
        folder: &folder,
        arguments,
        scratch: None,
    };
    let tell = move |told| tell.send(told).is_ok();
    let runner = Runner::start(home, task(&opening), tell);
    let runner = runner.ok_or("실행하지 못했습니다")?;
    let greeted = greeted(home, (&runner, &told), talk, checkup);
    runner.see_off();
    greeted?;
    if let Some(listing) = listing {
        let told = list(home, &task(&[listing.into()]));
        checkup.models = told.map(|told| listed(&told)).unwrap_or_default();
    }
    Ok(())
}

const fn unknown(provider: Provider) -> Checkup {
    Checkup {
        provider,
        path: None,
        version: None,
        models: Vec::new(),
        trouble: None,
        signed_out: false,
    }
}

pub(super) fn check(home: &Path, provider: Provider) -> Checkup {
    let mut checkup = unknown(provider);
    let talk = (adapter(provider, 0, None), GREETING);
    if let Err(trouble) = meet(home, talk, &mut checkup) {
        checkup.trouble = Some(trouble);
    }
    checkup
}

pub(super) fn forget(home: &Path, provider: Provider, adapter: Box<dyn Adapter>) {
    let _ = meet(home, (adapter, GREETING), &mut unknown(provider));
}

pub(super) fn sign_in(
    home: &Path,
    provider: Provider,
    adapter: Box<dyn Adapter>,
) -> (Checkup, bool) {
    let failed = meet(home, (adapter, SIGNING_IN), &mut unknown(provider)).err();
    let (mut checkup, entered) = (check(home, provider), failed.is_none());
    if checkup.trouble.is_none() && !entered {
        (checkup.trouble, checkup.signed_out) = (failed, true);
    }
    (checkup, entered)
}

impl Runner {
    pub(super) fn start(
        home: &Path,
        task: Task,
        tell: impl Fn(Told) -> bool + Send + 'static,
    ) -> Option<Self> {
        let mut spawn = prepare(home, &task)?;
        spawn.stdin(Io::Pipe).stdout(Io::Pipe).stderr(Io::Pipe);
        let mut child = spawn.spawn().ok()?;
        let (stdin, stdout) = (child.stdin.take()?, child.stdout.take()?);
        let stderr = child.stderr.take()?;
        let process = kestrel_sys::lineage::proc_info(child.pid()).ok().flatten();
        let child = Arc::new(Mutex::new(child));
        let (pen, lines) = sync_channel(LINES);
        let words = Arc::new(Mutex::new(String::new()));
        let (kept, own) = (words.clone(), child.clone());
        let (silent, silence) = sync_channel::<()>(0);
        let (is_plain, scratch) = (task.provider == Provider::Plain, task.scratch);
        let builder = |name: &str| thread::Builder::new().name(format!("agent {name}"));
        let started = builder("write")
            .spawn(move || write(stdin, lines))
            .and_then(|_| {
                builder("words").spawn(move || {
                    keep_words(stderr, &kept);
                    drop(silent);
                })
            })
            .and_then(|_| {
                builder("read").spawn(move || {
                    if is_plain {
                        overhear(stdout, &tell);
                    } else {
                        listen(stdout, &tell);
                    }
                    let status = leave(&own);
                    drop(scratch);
                    let _ = silence.recv_timeout(LAST_WORDS);
                    let mut words = words.lock().unwrap_or_else(PoisonError::into_inner);
                    tell(Told::Ended(status, std::mem::take(&mut *words)));
                })
            });
        if started.is_err() {
            let _ = with(&child).signal_group(Signal::Kill);
            let _ = with(&child).wait();
            return None;
        }
        Some(Self {
            process,
            pen: Some(pen),
            child,
        })
    }

    pub(super) fn write(&self, message: &Value) -> bool {
        let mut line = Vec::new();
        let line = jsonl::write(&mut line, message).ok().map(|()| line);
        let sent = self.pen.as_ref().zip(line);
        sent.is_some_and(|(pen, line)| pen.try_send(line).is_ok())
    }

    pub(super) fn hand(&mut self, input: Option<String>) {
        if let Some((pen, input)) = self.pen.take().zip(input) {
            let _ = pen.try_send(input.into_bytes());
        }
    }

    pub(super) fn close(&mut self) {
        self.pen = None;
    }

    fn see_off(mut self) {
        self.close();
        let child = self.child.clone();
        let builder = thread::Builder::new().name("agent leave".to_owned());
        if builder.spawn(move || leave(&child)).is_err() {
            self.signal(Signal::Kill);
        }
    }

    pub(super) fn is_closed(&self) -> bool {
        self.pen.is_none()
    }

    pub(super) fn signal(&self, signal: Signal) {
        let _ = with(&self.child).signal_group(signal);
    }

    pub(super) fn is_gone(&self) -> bool {
        !matches!(with(&self.child).has_ended(), Ok(false))
    }

    pub(super) fn collect(&self) -> Option<ExitStatus> {
        let mut child = with(&self.child);
        let _ = child.signal_group(Signal::Kill);
        child.try_wait().ok()?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kestrel_proto::MAX_WRITING;

    #[test]
    fn long_lines_do_not_pass_a_secret_to_the_next_piece() {
        let secret = "synthetic1234567";
        for name in ["Bearer ", "password = ", "token: \""] {
            let field = format!("{name}{secret}\"");
            for at in 0..=field.len() + 32 {
                let pad = "x".repeat(MAX_WRITING - at - 1);
                let line = format!("{pad} {field} {}\nnext", "y".repeat(80));
                let mut screen = Screen::default();
                for part in line.as_bytes().chunks(8192) {
                    screen.put(part);
                }
                let shown = mask_text(&screen.rest());
                assert!(shown.contains("줄임") && shown.ends_with("next"));
                assert!(
                    !shown.contains("syn") && !shown.contains("567"),
                    "{name} {at}"
                );
            }
        }
    }

    #[test]
    fn a_discarded_key_boundary_still_changes_the_following_lines() {
        let [begin, end] =
            ["BEGIN OPENSSH", "END OPENSSH"].map(|edge| format!("-----{edge} PRIVATE KEY-----"));
        for pad in [MAX_WRITING - 10, MAX_WRITING + 3000] {
            let long = "x".repeat(pad);
            for head in [
                format!("{long}{begin}"),
                format!("{long}{}\n{begin}", "x".repeat(64)),
            ] {
                let mut screen = Screen::default();
                let mut within = false;
                for line in [head, "synthetic123".into(), format!("{long}{end}")] {
                    screen.put(format!("{line}\n").as_bytes());
                    let shown = mask_lines(&screen.take(), &mut within);
                    assert!(!shown.contains("synthetic"));
                }
                assert!(!within);
                assert_eq!(mask_lines("next", &mut within), "next");
            }
        }
    }

    #[test]
    fn stderr_is_masked_before_the_tail_is_kept() {
        let words = Mutex::new(String::new());
        let line = format!("Bearer {}", "synthetic".repeat(MAX_WORDS));
        keep_words(line.as_bytes(), &words);
        assert_eq!(words.into_inner().unwrap(), "Bearer •••");
    }
}
