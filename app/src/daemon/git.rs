use super::scripts;
use crate::state::{ROOT, private};
use kestrel_base::id::Id;
use kestrel_proto::{
    MAX_BRANCHES, Refusal, Session, Source, clean_branch, is_path, repository_name,
};
use kestrel_sys::{
    fs::{Dir, ensure_private_dir},
    process::{Child, ExitStatus, Io, Signal, Spawn},
};
use std::collections::{HashMap, HashSet};
use std::fs::{File, canonicalize, create_dir, remove_dir};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering::Relaxed},
};
use std::thread;
use std::time::{Duration, Instant};

const GIT: &str = "/usr/bin/git";
const PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin:/usr/local/bin";
pub(super) const WORKTREES: &str = "worktrees";
const SETTINGS: [&str; 8] = [
    "core.hooksPath=/dev/null",
    "core.fsmonitor=false",
    "protocol.allow=never",
    "protocol.https.allow=always",
    "protocol.ssh.allow=always",
    "submodule.recurse=false",
    "gc.auto=0",
    "maintenance.auto=false",
];
const RISKY: [&str; 11] = [
    "protocol.",
    "filter.",
    "hook.",
    "credential.",
    "http.",
    "includeif.",
    "lfs.customtransfer.",
    "lfs.extension.",
    "core.sshcommand",
    "core.askpass",
    "core.alternaterefscommand",
];
const SAYINGS: [(&str, Refusal); 21] = [
    ("command not found", Refusal::Failed),
    ("xcrun:", Refusal::Gitless),
    ("xcode-select", Refusal::Gitless),
    ("Xcode license", Refusal::Gitless),
    ("already exists", Refusal::Exists),
    ("exists; cannot create", Refusal::Exists),
    ("already used by worktree", Refusal::Exists),
    ("not a git repository", Refusal::Unversioned),
    ("dubious ownership", Refusal::Unversioned),
    ("Could not resolve host", Refusal::Offline),
    ("Failed to connect", Refusal::Offline),
    ("timed out", Refusal::Offline),
    ("Network is unreachable", Refusal::Offline),
    ("Connection refused", Refusal::Offline),
    ("couldn't find remote ref", Refusal::Unseen),
    ("could not read Username", Refusal::Unseen),
    ("Authentication failed", Refusal::Unseen),
    ("not found", Refusal::Unseen),
    ("returned error: 403", Refusal::Unseen),
    ("Could not read from remote", Refusal::Unseen),
    ("does not appear to be a git", Refusal::Unseen),
];
const MOMENT: Duration = Duration::from_secs(1);
const GLANCE: Duration = Duration::from_secs(30);
const CHECKOUT: Duration = Duration::from_secs(600);
const DOWNLOAD: Duration = Duration::from_secs(1_800);
const PAUSE: Duration = Duration::from_millis(20);
const PATIENCE: Duration = Duration::from_secs(2);
const MAX_TOLD: u64 = 2 << 20;
const MAX_FOLDER: usize = 60;
const MAX_TWINS: usize = 100;

pub(super) enum Work {
    List {
        project: Id,
        folder: String,
    },
    Make {
        project: Id,
        folder: String,
        source: Source,
    },
    Clone {
        repository: String,
        path: String,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Branch {
    pub(super) name: String,
    pub(super) held: Option<String>,
}

pub(super) enum Found {
    Branches(Id, Vec<Branch>),
    Space {
        project: Id,
        name: String,
        path: String,
    },
    Project(String),
    Sessions(Id, Vec<Session>),
    Scripts(Id, scripts::Found, Then),
}

pub(super) enum Then {
    List,
    Trust(String),
    Launch(String, String),
    Again(Id),
}

#[derive(Clone)]
pub(super) struct Git {
    home: PathBuf,
    halted: Arc<AtomicBool>,
}

fn refusal(status: ExitStatus, told: &str) -> Refusal {
    let mut sayings = SAYINGS.iter();
    match sayings.find(|(saying, _)| told.contains(saying)) {
        Some((_, refusal)) => *refusal,
        None if told.is_empty() && status == ExitStatus::Exited(1) => Refusal::Exists,
        None => Refusal::Failed,
    }
}

fn read(mut file: File) -> Option<String> {
    let mut bytes = Vec::new();
    file.seek(SeekFrom::Start(0)).ok()?;
    file.take(MAX_TOLD + 1).read_to_end(&mut bytes).ok()?;
    let whole = bytes.len() as u64 <= MAX_TOLD;
    whole.then(|| String::from_utf8_lossy(&bytes).into_owned())
}

fn text(path: &Path) -> Result<&str, Refusal> {
    let path = path.to_str().filter(|path| is_path(path));
    path.ok_or(Refusal::Unusable)
}

impl Git {
    pub(super) fn new(home: &Path) -> Self {
        Self {
            home: home.to_owned(),
            halted: Arc::default(),
        }
    }

    pub(super) fn halt(&self) {
        self.halted.store(true, Relaxed);
    }

    pub(super) fn perform(&self, work: Work) -> Result<Found, Refusal> {
        match work {
            Work::List { project, folder } => {
                let branches = self.branches(Path::new(&folder))?;
                Ok(Found::Branches(project, branches))
            }
            Work::Make {
                project,
                folder,
                source,
            } => {
                let (name, path) = self.make(Path::new(&folder), source)?;
                Ok(Found::Space {
                    project,
                    name,
                    path,
                })
            }
            Work::Clone { repository, path } => {
                self.clone_into(&repository, &path).map(Found::Project)
            }
        }
    }

    fn scratch(&self) -> Option<File> {
        let run = private(&self.home, "run").ok()?;
        let name = PathBuf::from(format!("git-{}", Id::new().ok()?));
        let file = run.open_or_create(&name).ok()?;
        run.remove_file(&name).ok()?;
        Some(file)
    }

    fn spawn(&self, folder: &Path, args: &[&str], files: [&File; 2]) -> Option<Child> {
        let mut spawn = Spawn::new(Path::new(GIT)).ok()?;
        for setting in SETTINGS {
            spawn.args(["-c", setting]).ok()?;
        }
        spawn.args(args).ok()?.cwd(folder).ok()?;
        let agent = std::env::var_os("SSH_AUTH_SOCK");
        let agent = agent.as_deref().map(|agent| ("SSH_AUTH_SOCK", agent));
        let roof = folder.parent().unwrap_or(folder);
        let own = [
            ("HOME", self.home.as_os_str()),
            ("PATH", PATH.as_ref()),
            ("LC_ALL", "C".as_ref()),
            ("GIT_TERMINAL_PROMPT", "0".as_ref()),
            ("GIT_CEILING_DIRECTORIES", roof.as_os_str()),
        ];
        for (key, value) in own.into_iter().chain(agent) {
            spawn.env(key.as_ref(), value).ok()?;
        }
        let [out, err] = files.map(|file| Some(Io::Fd(file.try_clone().ok()?.into())));
        spawn.new_session().stdout(out?).stderr(err?);
        spawn.spawn().ok()
    }

    fn watch(&self, child: &mut Child, told: [&File; 2], longest: Duration) -> Option<ExitStatus> {
        let start = Instant::now();
        let mut asked: Option<Instant> = None;
        loop {
            if let Some(status) = child.try_wait().ok()? {
                return Some(status);
            }
            let long = |file: &&File| file.metadata().is_ok_and(|file| file.len() > MAX_TOLD);
            let late = start.elapsed() >= longest || self.halted.load(Relaxed);
            let over = late || told.iter().any(long);
            let signal = match asked {
                None if over => Some(Signal::Term),
                Some(asked) if asked.elapsed() >= PATIENCE => Some(Signal::Kill),
                _ => None,
            };
            if let Some(signal) = signal {
                let _ = child.signal_group(signal);
                asked = Some(Instant::now());
            }
            thread::sleep(PAUSE);
        }
    }

    fn run(&self, folder: &Path, longest: Duration, args: &[&str]) -> Result<String, Refusal> {
        let files = self.scratch().zip(self.scratch());
        let (out, err) = files.ok_or(Refusal::Failed)?;
        let child = self.spawn(folder, args, [&out, &err]);
        let status = self.watch(&mut child.ok_or(Refusal::Failed)?, [&out, &err], longest);
        let status = status.ok_or(Refusal::Failed)?;
        if status == ExitStatus::Exited(0) {
            read(out).ok_or(Refusal::Failed)
        } else {
            Err(refusal(status, &read(err).unwrap_or_default()))
        }
    }

    pub(super) fn uncommitted(&self, folder: &Path) -> Result<String, Refusal> {
        let whole = "--ignore-submodules=all";
        let args = ["diff-index", "--name-only", "-z", whole, "HEAD", "--"];
        self.run(folder, MOMENT, &args)
    }

    fn shared(&self, folder: &Path) -> Result<PathBuf, Refusal> {
        let args = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
        let told = self.run(folder, GLANCE, &args)?;
        canonicalize(told.trim_end_matches('\n')).map_err(|_| Refusal::Unversioned)
    }

    fn remote(&self, folder: &Path) -> Result<&'static str, Refusal> {
        let args = ["config", "--list", "--show-scope", "--name-only", "-z"];
        let told = self.run(folder, GLANCE, &args)?;
        let mut fields = told.split('\0');
        let mut remote = "origin";
        while let Some((scope, key)) = fields.next().zip(fields.next()) {
            if !matches!(scope, "local" | "worktree") {
                continue;
            }
            if RISKY.iter().any(|risky| key.starts_with(risky)) {
                return Err(Refusal::Unsafe);
            }
            if key == "remote.upstream.url" {
                remote = "upstream";
            }
        }
        Ok(remote)
    }

    fn refs(&self, folder: &Path, within: &[&str]) -> Result<Vec<(String, String)>, Refusal> {
        let count = format!("--count={}", 2 * MAX_BRANCHES);
        let format = "--format=%(refname)%00%(worktreepath)";
        let args = ["for-each-ref", &count, "--sort=-committerdate", format];
        let told = self.run(folder, GLANCE, &[&args[..], within].concat())?;
        let lines = told.lines().filter_map(|line| line.split_once('\0'));
        let lines = lines.map(|(name, path)| (name.to_owned(), path.to_owned()));
        Ok(lines.collect())
    }

    fn branches(&self, folder: &Path) -> Result<Vec<Branch>, Refusal> {
        let refs = self.refs(folder, &["refs/heads", "refs/remotes"])?;
        let (mut seen, mut held, mut names) = (HashSet::new(), HashMap::new(), Vec::new());
        for (name, path) in &refs {
            let remote = || Some(name.strip_prefix("refs/remotes/")?.split_once('/')?.1);
            let name = name.strip_prefix("refs/heads/").or_else(remote);
            let Some(name) = name.filter(|name| clean_branch(name) == Some(name)) else {
                continue;
            };
            if !path.is_empty() {
                held.insert(name, path);
            }
            if seen.insert(name) {
                names.push(name);
            }
        }
        let branch = |name: &str| Branch {
            name: name.to_owned(),
            held: held.get(name).map(|path| (*path).clone()),
        };
        Ok(names.into_iter().map(branch).collect())
    }

    fn above(&self, folder: &Path, branch: &str) -> Result<String, Refusal> {
        let mut found = self.refs(folder, &[&format!("refs/remotes/*/{branch}")])?;
        found.sort_by_key(|(name, _)| !name.starts_with("refs/remotes/origin/"));
        let first = found.into_iter().next();
        first.map(|(name, _)| name).ok_or(Refusal::Unseen)
    }

    fn pull(&self, folder: &Path, remote: &str, pull: u32, name: &str) -> Result<(), Refusal> {
        let refs = format!("refs/pull/{pull}/head:refs/heads/{name}");
        let quiet = ["fetch", "-q", "--no-tags", "--no-recurse-submodules"];
        let args = [&quiet[..], &["--no-write-fetch-head", "--", remote, &refs]].concat();
        self.run(folder, CHECKOUT, &args).map(drop)
    }

    fn make(&self, folder: &Path, source: Source) -> Result<(String, String), Refusal> {
        let shared = self.shared(folder)?;
        let name = match &source {
            Source::New(name) | Source::Branch(name) => name.clone(),
            Source::Pull(pull) => format!("pr-{pull}"),
        };
        let full = format!("refs/heads/{name}");
        let mut own = self.refs(folder, &[&full])?.into_iter();
        let own = own.find(|(name, _)| *name == full);
        if let (Source::New(_), Some(_)) = (&source, &own) {
            return Err(Refusal::Exists);
        }
        let kept = own.as_ref().map(|(_, path)| Path::new(path));
        if let Some(path) = kept.filter(|path| path.is_dir()) {
            let same = self.shared(path)? == shared;
            let path = same.then_some(path).ok_or(Refusal::Unusable)?;
            return Ok((name, text(path)?.to_owned()));
        }
        let remote = self.remote(folder)?;
        let from = match source {
            Source::New(_) => None,
            Source::Branch(_) if own.is_none() => Some(self.above(folder, &name)?),
            Source::Branch(_) => Some(name.clone()),
            Source::Pull(pull) => {
                self.pull(folder, remote, pull, &name)?;
                Some(name.clone())
            }
        };
        let place = self.reserve(folder, &name)?;
        let made = text(&place).and_then(|path| {
            let fresh = from.as_ref() != Some(&name);
            let branch = ["-b", &name];
            let branch = if fresh { &branch[..] } else { &[] };
            let from = from.as_deref();
            let args = [
                &["worktree", "add", "-q", "-f"],
                branch,
                &["--", path],
                from.as_slice(),
            ];
            self.run(folder, CHECKOUT, &args.concat())?;
            Ok(path.to_owned())
        });
        if made.is_err() {
            let _ = remove_dir(&place);
        }
        Ok((name, made?))
    }

    fn reserve(&self, folder: &Path, branch: &str) -> Result<PathBuf, Refusal> {
        let family = Path::new(folder.file_name().ok_or(Refusal::Unusable)?);
        let kept = |_| Refusal::Failed;
        let all = private(&self.home, WORKTREES).map_err(kept)?;
        let within: Dir = ensure_private_dir(&all, family).map_err(kept)?;
        let name = branch.replace('/', "-");
        let name: String = name.chars().take(MAX_FOLDER).collect();
        let names = (2..=MAX_TWINS).map(|n| format!("{name}-{n}"));
        let mut names = [name.clone()].into_iter().chain(names);
        let name = names.find(|name| within.create_dir(Path::new(name)).is_ok());
        let place = self.home.join(ROOT).join(WORKTREES).join(family);
        let place = canonicalize(place).map_err(|_| Refusal::Failed)?;
        Ok(place.join(name.ok_or(Refusal::Failed)?))
    }

    fn clone_into(&self, repository: &str, folder: &str) -> Result<String, Refusal> {
        let own = canonicalize(self.home.join(ROOT)).map_err(|_| Refusal::Failed)?;
        let folder = canonicalize(folder).map_err(|_| Refusal::Unusable)?;
        if folder.starts_with(own) || Dir::open(&folder).is_err() {
            return Err(Refusal::Unusable);
        }
        let place = folder.join(repository_name(repository));
        let path = text(&place)?;
        create_dir(&place).map_err(|error| match error.kind() {
            std::io::ErrorKind::AlreadyExists => Refusal::Exists,
            _ => Refusal::Unusable,
        })?;
        let quiet = ["clone", "-q", "--no-recurse-submodules", "--"];
        let args = [&quiet[..], &[repository, path]].concat();
        let made = self.run(&folder, DOWNLOAD, &args);
        if made.is_err() {
            let _ = remove_dir(&place);
        }
        made.map(|_| path.to_owned())
    }
}
