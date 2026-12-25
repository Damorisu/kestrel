use super::spaces::github;
use super::terminals::{anyone, ghostty};
use super::*;
use crate::Error;
use crate::cli::{Task, perform};
use crate::daemon::ghostty::Job;
use kestrel_proto::Source;
use std::ffi::OsString;

struct Words<'a>(&'a mut Wire);

impl Words<'_> {
    fn say(&mut self, task: Task) -> String {
        perform(self.0, task).unwrap()
    }

    fn refused(&mut self, task: Task) -> Refusal {
        match perform(self.0, task) {
            Err(Error::Refused(refusal)) => refusal,
            other => panic!("{other:?}"),
        }
    }
}

fn at(folder: impl AsRef<Path>) -> OsString {
    folder.as_ref().into()
}

#[test]
fn a_repository_is_worked_on_from_the_command_line() {
    let place = Place::new();
    github(&place);
    let running = place.start();
    let mut wire = place.join(Mode::Command);
    let mut words = Words(&mut wire);
    let mine = place.folder("mine");
    let repository = "https://github.com/o/r.git".to_owned();
    let folder = words.say(Task::Clone(repository, at(&mine)));
    assert_eq!(folder, format!("{mine}/r"));
    let inside = Path::new(&folder).join("안/쪽");
    fs::create_dir_all(&inside).unwrap();
    assert_eq!(words.say(Task::Branches(at(&inside))), "feat/old");
    let new = Source::New("feat/new".to_owned());
    let made = words.say(Task::Space(new.clone(), at(&inside)));
    let trees = place.0.join(".kestrel/worktrees/r");
    assert_eq!(Path::new(&made), trees.join("feat-new"));
    let again = words.refused(Task::Space(new, at(&made)));
    assert_eq!(again, Refusal::Exists);
    let old = Source::Branch("feat/old".to_owned());
    let old = words.say(Task::Space(old, at(&made)));
    assert_eq!(Path::new(&old), trees.join("feat-old"));
    let pull = words.say(Task::Space(Source::Pull(12), at(&folder)));
    assert_eq!(Path::new(&pull), trees.join("pr-12"));
    assert_eq!(words.say(Task::Branches(at(&folder))), "");
    assert_eq!(words.say(Task::Archive(at(&made), true)), "");
    assert_eq!(words.say(Task::Branches(at(&folder))), "feat/new");
    let gone = words.refused(Task::Archive(at(&made), true));
    assert_eq!(gone, Refusal::Missing);
    let first = words.refused(Task::Archive(at(&folder), true));
    assert_eq!(first, Refusal::Missing);
    let listed = |branches: &[(&str, &str)]| {
        let line = |(branch, path): &(&str, &str)| format!("r\t{branch}\t{path}");
        branches.iter().map(line).collect::<Vec<_>>().join("\n")
    };
    let rest = [
        ("main", &*folder),
        ("feat/old", &old),
        ("pr-12", &pull),
        ("feat/new", &made),
    ];
    assert_eq!(words.say(Task::Projects), listed(&rest[..3]));
    assert_eq!(words.say(Task::Archive(at(&made), false)), "");
    let mut all = rest;
    all[1..].rotate_right(1);
    assert_eq!(words.say(Task::Projects), listed(&all));
    running.stop();
}

#[test]
fn a_folder_stands_for_the_nearest_project() {
    let place = Place::new();
    let running = place.start();
    let mut wire = place.join(Mode::Command);
    let mut words = Words(&mut wire);
    let (outer, inner) = (place.folder("밖"), place.folder("밖/안"));
    let beside = place.folder("밖 둘");
    for folder in [&outer, &inner, &outer] {
        assert_eq!(&words.say(Task::Add(at(folder))), folder);
    }
    let deep = place.folder("밖/안/깊이");
    let link = place.0.join("줄");
    symlink(&deep, &link).unwrap();
    let name = |words: &mut Words<'_>| {
        let listed = words.say(Task::Projects);
        let names = listed.lines().map(|line| line.split('\t').next().unwrap());
        names.collect::<Vec<_>>().join("|")
    };
    words.say(Task::Rename("새 이름".to_owned(), at(&link)));
    assert_eq!(name(&mut words), "밖|새 이름");
    for (folder, refusal) in [
        (at(&beside), Refusal::Missing),
        (at(&deep), Refusal::Missing),
        (at(place.0.join("none")), Refusal::Missing),
        (at(""), Refusal::Unusable),
    ] {
        assert_eq!(words.refused(Task::Remove(folder)), refusal);
    }
    let other = words.refused(Task::Terminals(at(&beside)));
    assert_eq!(other, Refusal::Missing);
    let before = files(&place.0.join("work"));
    assert_eq!(words.say(Task::Remove(at(&outer))), "");
    assert_eq!(name(&mut words), "새 이름");
    fs::remove_dir_all(&inner).unwrap();
    assert_eq!(words.say(Task::Remove(at(&inner))), "");
    assert_eq!(words.say(Task::Projects), "");
    assert_eq!(files(&place.0.join("work")), before);
    running.stop();
}

#[test]
fn terminals_are_opened_listed_and_shown_by_number() {
    let place = Place::new();
    let (hand, asked) = ghostty();
    let running = place.start_by(anyone, hand);
    let mut wire = place.join(Mode::Command);
    let mut words = Words(&mut wire);
    let (folder, other) = (place.folder("a"), place.folder("b"));
    for folder in [&folder, &other] {
        words.say(Task::Add(at(folder)));
    }
    assert_eq!(words.say(Task::Terminals(at(&folder))), "");
    let command = Some("TOKEN=synthetic make".to_owned());
    assert_eq!(words.say(Task::Open(at(&folder), None)), "1");
    assert_eq!(words.say(Task::Open(at(&folder), command)), "2");
    assert_eq!(words.say(Task::Open(at(&other), None)), "1");
    let listed = words.say(Task::Terminals(at(&folder)));
    let expected = "1\topening\t-\t기본\t-\n2\topening\t-\t기본\tTOKEN=••• make";
    assert_eq!(listed, expected);
    let opened: Vec<_> = asked.try_iter().collect();
    let folders = opened.iter().map(|job| match job {
        Job::Open { folder, .. } => folder.as_str(),
        Job::Show { .. } => "",
    });
    assert_eq!(folders.collect::<Vec<_>>(), [&*folder, &folder, &other]);
    assert_eq!(words.say(Task::Show(2, at(&folder))), "");
    assert!(matches!(asked.try_recv(), Ok(Job::Show { .. })));
    let none = words.refused(Task::Show(2, at(&other)));
    assert_eq!(none, Refusal::Missing);
    running.stop();
}
