use super::*;
use kestrel_proto::{Source, Space};

const GITHUB: &str = "https://github.com/o/r.git";
const SLOW: &str = "git@github.com:o/slow.git";
const LATE: &str = "git@github.com:o/late.git";
const LOUD: &str = "git@github.com:o/loud.git";

fn git(place: &Place, folder: &str, args: &[&str]) -> String {
    let who = ["-c", "user.name=a", "-c", "user.email=a@example.invalid"];
    let done = Command::new("/usr/bin/git")
        .args(who)
        .args(args)
        .current_dir(folder)
        .env_clear()
        .env("HOME", &place.0)
        .output()
        .unwrap();
    assert!(done.status.success(), "{args:?} {done:?}");
    String::from_utf8(done.stdout).unwrap().trim().to_owned()
}

fn infers_orphans(place: &Place, folder: &str) -> bool {
    let version = git(place, folder, &["--version"]);
    let version = version.trim_start_matches("git version ");
    let mut parts = version.split('.').map(|part| part.parse::<u32>().unwrap());
    (parts.next().unwrap(), parts.next().unwrap()) >= (2, 42)
}

pub(super) fn github(place: &Place) -> String {
    let above = place.folder("github/o/r.git");
    git(place, &above, &["init", "-q", "-b", "main", "."]);
    fs::write(Path::new(&above).join("글.txt"), "하나\n").unwrap();
    git(place, &above, &["add", "-A"]);
    git(place, &above, &["commit", "-qm", "one"]);
    git(place, &above, &["branch", "feat/old"]);
    git(place, &above, &["checkout", "-q", "--detach"]);
    git(
        place,
        &above,
        &["commit", "-q", "--allow-empty", "-m", "pull"],
    );
    git(place, &above, &["update-ref", "refs/pull/12/head", "HEAD"]);
    git(place, &above, &["checkout", "-q", "main"]);
    let ssh = place.0.join("ssh");
    let script = "case \"$*\" in\n*late*) sleep 1.6; exit 1 ;;\n\
                  *loud*) head -c 3000000 /dev/zero >&2 ;;\nesac\nexec sleep 20\n";
    fs::write(&ssh, script).unwrap();
    let hub = place.0.join("work/github");
    let settings = format!(
        "[url \"{}/\"]\n\tinsteadOf = https://github.com/\n[protocol \"file\"]\n\tallow = always\n\
         [core]\n\tsshCommand = \"/bin/sh {}\"\n[ssh]\n\tvariant = ssh\n",
        hub.display(),
        ssh.display()
    );
    fs::write(place.0.join(".gitconfig"), settings).unwrap();
    above
}

fn clone(wire: &mut Wire, repository: &str, path: &str) -> Result<Id, Refusal> {
    added(wire.ask(Call::Clone {
        repository: repository.to_owned(),
        path: path.to_owned(),
    }))
}

fn make(wire: &mut Wire, project: Id, source: Source) -> Result<Id, Refusal> {
    added(wire.ask(Call::Make { project, source }))
}

fn added(reply: Result<Reply, Trouble>) -> Result<Id, Refusal> {
    match reply {
        Ok(Reply::Added(id)) => Ok(id),
        Err(Trouble::Refused(refusal)) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

fn fresh(name: &str) -> Source {
    Source::New(name.to_owned())
}

fn existing(name: &str) -> Source {
    Source::Branch(name.to_owned())
}

fn branches(wire: &mut Wire, project: Id) -> Result<Vec<String>, Refusal> {
    match wire.ask(Call::Branches { project }) {
        Ok(Reply::Branches(mut names)) => {
            names.sort();
            Ok(names)
        }
        Err(Trouble::Refused(refusal)) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

fn space(wire: &mut Wire, id: Id) -> Space {
    let projects = list(wire);
    let mut spaces = projects.into_iter().flat_map(|project| project.spaces);
    spaces.find(|space| space.id == id).unwrap()
}

fn cloned(place: &Place, wire: &mut Wire) -> (Id, String) {
    let folder = place.folder("mine");
    let project = clone(wire, GITHUB, &folder).unwrap();
    (project, format!("{folder}/r"))
}

#[test]
fn a_workspace_is_made_from_a_new_an_existing_and_a_pulled_branch() {
    let place = Place::new();
    let above = github(&place);
    let running = place.start();
    let mut wire = place.join(Mode::Window);
    let (project, folder) = cloned(&place, &mut wire);
    let listed = list(&mut wire);
    assert_eq!((&*listed[0].name, listed[0].id), ("r", project));
    let first = listed[0].spaces[0].clone();
    assert_eq!(first.path, folder);
    assert_eq!(first.branch.as_deref(), Some("main"));
    assert_eq!(branches(&mut wire, project).unwrap(), ["feat/old"]);
    let before = files(Path::new(&folder));
    let main = git(&place, &folder, &["rev-parse", "main"]);
    for args in [
        ["config", "remote.upstream.url", GITHUB],
        ["config", "remote.origin.url", "https://github.com/o/none"],
        ["update-ref", "refs/remotes/another/feat/old", &main],
    ] {
        git(&place, &folder, &args);
    }
    let root = place.0.join(".kestrel/worktrees/r");
    for (source, branch, kept) in [
        (fresh("feat/새것"), "feat/새것", "feat-새것"),
        (existing("feat/old"), "feat/old", "feat-old"),
        (Source::Pull(12), "pr-12", "pr-12"),
        (fresh("feat-old"), "feat-old", "feat-old-2"),
    ] {
        let id = make(&mut wire, project, source).unwrap();
        let made = space(&mut wire, id);
        assert_eq!(made.branch.as_deref(), Some(branch));
        assert_eq!((&*made.name, made.archived), (branch, false));
        assert_eq!(Path::new(&made.path), root.join(kept));
        let text = fs::read_to_string(root.join(kept).join("글.txt")).unwrap();
        assert_eq!(text, "하나\n");
    }
    let part = make(&mut wire, project, existing("feat"));
    assert_eq!(part, Err(Refusal::Unseen));
    let head = |folder: &str, name: &str| git(&place, folder, &["rev-parse", name]);
    assert_eq!(head(&folder, "pr-12"), head(&above, "refs/pull/12/head"));
    assert_eq!(head(&folder, "feat/새것"), head(&folder, "main"));
    let tracked = git(&place, &folder, &["config", "branch.feat/old.remote"]);
    assert_eq!(tracked, "origin");
    let changed = files(Path::new(&folder));
    let own = |all: Vec<(PathBuf, Vec<u8>)>| -> Vec<_> {
        let inside = Path::new(&folder).join(".git");
        let own = all
            .into_iter()
            .filter(|(path, _)| !path.starts_with(&inside));
        own.collect()
    };
    assert_eq!(own(changed), own(before));
    assert!(branches(&mut wire, project).unwrap().is_empty());
    let mode = fs::metadata(root).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    let before = list(&mut wire);
    running.stop();
    let running = place.start();
    assert_eq!(list(&mut place.join(Mode::Window)), before);
    running.stop();
}

#[test]
fn a_window_sees_a_new_workspace_before_its_answer() {
    let place = Place::new();
    github(&place);
    let running = place.start();
    let (project, _) = cloned(&place, &mut place.join(Mode::Window));
    let link = Link::start(place.0.clone()).unwrap();
    let begun = [next(&link), next(&link), next(&link)];
    assert!(matches!(begun, [_, _, Happening::Overview(_)]));
    let source = fresh("a");
    let make = Call::Make { project, source };
    link.tell(Step::Ask(make.clone()));
    let Happening::Overview(listed) = next(&link) else {
        panic!();
    };
    let id = listed.projects[0].spaces[1].id;
    let added = Happening::Answer(make, Ok(Reply::Added(id)));
    assert_eq!(next(&link), added);
    running.stop();
}

#[test]
fn what_git_cannot_do_leaves_nothing_behind() {
    let place = Place::new();
    github(&place);
    let running = place.start();
    let mut wire = place.join(Mode::Window);
    let (project, folder) = cloned(&place, &mut wire);
    let mine = place.folder("mine");
    assert_eq!(clone(&mut wire, GITHUB, &mine), Err(Refusal::Exists));
    let none = "https://github.com/o/none.git";
    assert_eq!(clone(&mut wire, none, &mine), Err(Refusal::Unseen));
    assert!(!Path::new(&mine).join("none").exists());
    for bad in ["/none", place.0.join(".kestrel/state").to_str().unwrap()] {
        assert_eq!(clone(&mut wire, GITHUB, bad), Err(Refusal::Unusable));
    }
    assert!(!place.0.join(".kestrel/state/r").exists());
    for (source, refusal) in [
        (fresh("main"), Refusal::Exists),
        (fresh("main/part"), Refusal::Exists),
        (existing("none"), Refusal::Unseen),
        (Source::Pull(99), Refusal::Unseen),
    ] {
        assert_eq!(make(&mut wire, project, source), Err(refusal));
    }
    let kept = fs::read_dir(place.0.join(".kestrel/worktrees/r")).unwrap();
    assert_eq!(kept.count(), 0);
    let inner = place.folder("mine/r/안쪽");
    let plain = place.folder("그냥");
    for folder in [inner, plain] {
        let project = add(&mut wire, &folder).unwrap();
        assert_eq!(branches(&mut wire, project), Err(Refusal::Unversioned));
        let made = make(&mut wire, project, fresh("a"));
        assert_eq!(made, Err(Refusal::Unversioned));
    }
    let bare = place.folder("커밋 없음");
    git(&place, &bare, &["init", "-q", "."]);
    let infers = infers_orphans(&place, &bare);
    let bare = add(&mut wire, &bare).unwrap();
    let made = make(&mut wire, bare, fresh("a"));
    if infers {
        let branch = space(&mut wire, made.unwrap()).branch;
        assert_eq!(branch.as_deref(), Some("a"));
    } else {
        assert_eq!(made, Err(Refusal::Failed));
        let kept = fs::read_dir(place.0.join(".kestrel/worktrees/커밋 없음")).unwrap();
        assert_eq!(kept.count(), 0);
    }
    let gone = make(&mut wire, Id::new().unwrap(), fresh("a"));
    assert_eq!(gone, Err(Refusal::Missing));
    fs::rename(&folder, format!("{folder}-moved")).unwrap();
    let moved = make(&mut wire, project, fresh("a"));
    assert_eq!(moved, Err(Refusal::Unusable));
    running.stop();
}

#[test]
fn settings_of_a_repository_never_run_a_program() {
    let place = Place::new();
    github(&place);
    let running = place.start();
    let mut wire = place.join(Mode::Window);
    let (project, folder) = cloned(&place, &mut wire);
    let mark = place.0.join("ran");
    let run = format!("touch '{}'; cat", mark.display());
    let inner = Path::new(&folder).join(".git");
    fs::write(inner.join("info/attributes"), "*.txt filter=bad\n").unwrap();
    let evil = place.0.join("evil");
    fs::write(&evil, format!("[filter \"bad\"]\n\tsmudge = \"{run}\"\n")).unwrap();
    let evil = evil.to_str().unwrap();
    let set = |key: &str, value: &str| drop(git(&place, &folder, &["config", key, value]));
    let unset = |key: &str| drop(git(&place, &folder, &["config", "--unset-all", key]));
    for (n, (key, value)) in [
        ("protocol.ext.allow", "always"),
        ("filter.bad.smudge", &*run),
        ("filter.bad.process", &run),
        ("include.path", evil),
        ("includeIf.onbranch:never/**.path", evil),
        ("hook.a.command", &run),
        ("credential.helper", &run),
        ("credential.https://github.com.helper", &run),
        ("core.sshCommand", &run),
        ("core.askPass", &run),
        ("core.alternateRefsCommand", &run),
        ("lfs.customtransfer.a.path", &run),
        ("lfs.extension.a.smudge", &run),
        ("http.proxy", "http://localhost:1"),
        ("http.https://github.com/.sslVerify", "false"),
    ]
    .into_iter()
    .enumerate()
    {
        set(key, value);
        for source in [fresh(&format!("never/{n}")), Source::Pull(12)] {
            assert_eq!(
                make(&mut wire, project, source),
                Err(Refusal::Unsafe),
                "{key}"
            );
        }
        assert_eq!(branches(&mut wire, project).unwrap(), ["feat/old"]);
        unset(key);
    }
    set("extensions.worktreeConfig", "true");
    fs::copy(evil, inner.join("config.worktree")).unwrap();
    let own = make(&mut wire, project, fresh("never/own"));
    assert_eq!(own, Err(Refusal::Unsafe));
    fs::remove_file(inner.join("config.worktree")).unwrap();
    let hook = inner.join("hooks/post-checkout");
    fs::write(&hook, format!("#!/bin/sh\n{run}\n")).unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o700)).unwrap();
    set("core.hooksPath", inner.join("hooks").to_str().unwrap());
    set("core.fsmonitor", hook.to_str().unwrap());
    let ext = format!("ext::/usr/bin/touch {}", mark.display());
    for (key, value) in [("remote.origin.vcs", "ext"), ("remote.origin.url", &ext)] {
        set(key, value);
        let pulled = make(&mut wire, project, Source::Pull(12));
        assert_eq!(pulled, Err(Refusal::Failed));
    }
    make(&mut wire, project, fresh("fine")).unwrap();
    assert!(!mark.exists());
    running.stop();
}

#[test]
fn an_archived_workspace_is_hidden_and_comes_back() {
    let place = Place::new();
    github(&place);
    let running = place.start();
    let mut wire = place.join(Mode::Window);
    let (project, folder) = cloned(&place, &mut wire);
    let first = list(&mut wire)[0].spaces[0].id;
    let id = make(&mut wire, project, existing("feat/old")).unwrap();
    let kept = PathBuf::from(space(&mut wire, id).path);
    let archive = |wire: &mut Wire, id, archived| wire.ask(Call::Archive { id, archived });
    let missing = Err(Trouble::Refused(Refusal::Missing));
    assert_eq!(archive(&mut wire, first, true), missing);
    assert_eq!(archive(&mut wire, project, true), missing);
    assert_eq!(archive(&mut wire, id, true), Ok(Reply::Done));
    assert!(space(&mut wire, id).archived && kept.join("글.txt").exists());
    assert_eq!(branches(&mut wire, project).unwrap(), ["feat/old"]);
    assert_eq!(archive(&mut wire, id, false), Ok(Reply::Done));
    assert!(!space(&mut wire, id).archived);
    assert_eq!(archive(&mut wire, id, true), Ok(Reply::Done));
    let again = make(&mut wire, project, existing("feat/old"));
    assert_eq!(again, Ok(id));
    assert!(!space(&mut wire, id).archived);
    fs::remove_dir_all(&kept).unwrap();
    assert!(space(&mut wire, id).missing);
    let again = make(&mut wire, project, existing("feat/old"));
    assert_eq!(again, Ok(id));
    assert!(!space(&mut wire, id).missing && kept.join("글.txt").exists());
    assert_eq!(make(&mut wire, project, existing("main")), Ok(first));
    let by_hand = place.0.join("work/손으로");
    let path = by_hand.to_str().unwrap();
    git(
        &place,
        &folder,
        &["worktree", "add", "-q", "-b", "hand", path],
    );
    assert_eq!(branches(&mut wire, project).unwrap(), ["hand"]);
    let other = add(&mut wire, path).unwrap();
    let taken = make(&mut wire, project, existing("hand"));
    assert_eq!(taken, Err(Refusal::Taken(other)));
    assert_eq!(wire.ask(Call::Remove { id: other }), Ok(Reply::Done));
    let hand = make(&mut wire, project, existing("hand")).unwrap();
    assert_eq!(space(&mut wire, hand).path, path);
    running.stop();
}

#[test]
fn a_repository_cannot_pass_off_another_folder_as_its_own() {
    let place = Place::new();
    github(&place);
    let running = place.start();
    let mut wire = place.join(Mode::Window);
    let (project, folder) = cloned(&place, &mut wire);
    let by_hand = place.0.join("work/손으로");
    let path = by_hand.to_str().unwrap();
    git(
        &place,
        &folder,
        &["worktree", "add", "-q", "-b", "hand", path],
    );
    let private = PathBuf::from(place.folder("문서"));
    let link = Path::new(&folder).join(".git/worktrees/손으로/gitdir");
    let told = |folder: &Path| format!("{}\n", folder.join(".git").display());
    assert_eq!(fs::read_to_string(&link).unwrap(), told(&by_hand));
    fs::write(&link, told(&private)).unwrap();
    let made = make(&mut wire, project, existing("hand"));
    assert_eq!(made, Err(Refusal::Unversioned));
    git(&place, private.to_str().unwrap(), &["init", "-q", "."]);
    let made = make(&mut wire, project, existing("hand"));
    assert_eq!(made, Err(Refusal::Unusable));
    assert_eq!(list(&mut wire)[0].spaces.len(), 1);
    running.stop();
}

#[test]
fn a_daemon_stays_while_git_works_and_ends_it_when_told_to_stop() {
    let place = Place::new();
    github(&place);
    let running = place.start();
    let slow = PathBuf::from(place.folder("slow"));
    let start = Instant::now();
    let wires: Vec<_> = (0..4)
        .map(|n| {
            let mut wire = place.join(Mode::Window);
            let folder = place.folder(&format!("slow/{n}"));
            thread::spawn(move || clone(&mut wire, SLOW, &folder).is_err())
        })
        .collect();
    let begun = |n: usize| slow.join(format!("{n}/slow/.git")).exists();
    while !(0..4).all(begun) {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(10));
    }
    let mut wire = place.join(Mode::Window);
    let fifth = clone(&mut wire, SLOW, &place.folder("slow/5"));
    assert_eq!(fifth, Err(Refusal::Full));
    let told = Instant::now();
    running.stop();
    assert!(told.elapsed() < Duration::from_secs(3));
    drop(wire);
    for wire in wires {
        let _ = wire.join();
    }
    for n in 0..4 {
        assert!(!slow.join(format!("{n}/slow")).exists());
    }
}

#[test]
fn a_daemon_finishes_what_git_began_even_if_nobody_waits() {
    let place = Place::new();
    github(&place);
    let mut running = place.start();
    let daemon = running.1.take().unwrap();
    let mut stream = UnixStream::connect(socket(&place.0)).unwrap();
    let clone = Call::Clone {
        repository: LATE.to_owned(),
        path: place.folder("late"),
    };
    let mode = Mode::Window;
    for (n, call) in (1..).zip([Call::Hello { mode }, clone]) {
        let line = request(rpc::Id::Int(n), &call);
        stream.write_all(line.as_bytes()).unwrap();
    }
    let start = Instant::now();
    while !place.0.join("work/late/late/.git").exists() {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(5));
    }
    let start = Instant::now();
    drop(stream);
    thread::sleep(REST + Duration::from_millis(300));
    assert!(!daemon.is_finished());
    daemon.join().unwrap().unwrap();
    assert!(start.elapsed() >= REST + Duration::from_millis(1_300));
}

#[test]
fn a_git_that_never_stops_talking_is_ended() {
    let place = Place::new();
    github(&place);
    let running = place.start();
    let mut wire = place.join(Mode::Window);
    let folder = place.folder("loud");
    let start = Instant::now();
    assert_eq!(clone(&mut wire, LOUD, &folder), Err(Refusal::Failed));
    assert!(start.elapsed() < Duration::from_secs(5));
    assert!(!Path::new(&folder).join("loud").exists());
    running.stop();
}

#[test]
fn a_project_holds_only_so_many_workspaces() {
    let place = Place::new();
    let folder = place.folder("가득");
    git(&place, &folder, &["init", "-q", "."]);
    let project = Id::new().unwrap();
    let space = |n: usize| {
        let path = format!("{folder}{}", "/x".repeat(n));
        format!(
            r#"{{"id":"{}","name":"{n}","path":"{path}"}}"#,
            Id::new().unwrap()
        )
    };
    let spaces: Vec<_> = (0..200).map(space).collect();
    let text = format!(
        r#"{{"version":1,"projects":[{{"id":"{project}","name":"가득","spaces":[{}]}}]}}"#,
        spaces.join(",")
    );
    place.saved(text.as_bytes());
    let running = place.start();
    let mut wire = place.join(Mode::Window);
    assert_eq!(list(&mut wire)[0].spaces.len(), 200);
    assert_eq!(make(&mut wire, project, fresh("a")), Err(Refusal::Full));
    assert!(!place.0.join(".kestrel/worktrees").exists());
    running.stop();
}
