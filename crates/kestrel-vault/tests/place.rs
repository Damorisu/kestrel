#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use kestrel_base::rng::Rng;
use kestrel_md::{Part, Span, parse};
use kestrel_vault::{Error, Index, Kind, Move, Vault, local};
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt, symlink},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let name = format!(
            "kestrel-place-test-{:016x}",
            Rng::from_entropy().unwrap().next_u64()
        );
        let path = std::env::temp_dir().canonicalize().unwrap().join(name);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }

    fn vault(&self) -> Vault {
        Vault::open(&self.0).unwrap()
    }

    fn everything(&self) -> BTreeMap<String, String> {
        fn walk(folder: &Path, top: &Path, found: &mut BTreeMap<String, String>) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let name = path.strip_prefix(top).unwrap().to_str().unwrap().to_owned();
                let kind = fs::symlink_metadata(&path).unwrap().file_type();
                if kind.is_dir() {
                    found.insert(format!("{name}/"), String::new());
                    walk(&path, top, found);
                } else if kind.is_symlink() {
                    let to = fs::read_link(&path).unwrap();
                    found.insert(name, format!("→ {}", to.display()));
                } else {
                    found.insert(name, fs::read_to_string(&path).unwrap());
                }
            }
        }
        let mut found = BTreeMap::new();
        walk(&self.0, &self.0, &mut found);
        found
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_renamed_note_keeps_its_links_and_its_file() {
    let folder = Temp::new();
    folder.write("회의/첫 모임.md", "[용어](../자료/용어.md) [[첫 모임#끝]]");
    folder.write(
        "자료/용어.md",
        "[[첫 모임]] 그리고 [가](../회의/첫%20모임.md)",
    );
    folder.write("시작.md", "[[회의/첫 모임|처음]]\n[[용어]]\n");
    folder.write("남.md", "[[용어]]");
    let file = folder.0.join("회의/첫 모임.md");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
    let before = fs::metadata(folder.0.join("남.md")).unwrap();
    let moved = folder
        .vault()
        .relocate("회의/첫 모임.md", "모음/2027/새 모임");
    let moved = moved.unwrap();
    assert_eq!(moved.path, "모음/2027/새 모임.md");
    assert_eq!((moved.notes, moved.links, moved.unread), (3, 5, 0));
    let read = |path: &str| folder.read(path);
    assert_eq!(
        read("모음/2027/새 모임.md"),
        "[용어](../../자료/용어.md) [[새 모임#끝]]"
    );
    assert_eq!(
        read("자료/용어.md"),
        "[[새 모임]] 그리고 [가](../모음/2027/새%20모임.md)"
    );
    assert_eq!(read("시작.md"), "[[모음/2027/새 모임|처음]]\n[[용어]]\n");
    let file = fs::metadata(folder.0.join(&moved.path)).unwrap();
    assert_eq!(file.mode() & 0o777, 0o640);
    let after = fs::metadata(folder.0.join("남.md")).unwrap();
    assert_eq!(
        (before.ino(), before.mtime_nsec()),
        (after.ino(), after.mtime_nsec())
    );
    assert!(fs::symlink_metadata(folder.0.join("회의/첫 모임.md")).is_err());
}

#[test]
fn letter_case_and_the_ending_can_change_in_place() {
    let folder = Temp::new();
    folder.write("Notes/readme.MD", "나");
    folder.write("a.md", "[[readme]] [가](Notes/readme.MD)");
    let vault = folder.vault();
    let moved = vault.relocate("Notes/readme.MD", "Notes/README").unwrap();
    assert_eq!((moved.path.as_str(), moved.links), ("Notes/README.MD", 0));
    let moved = vault.relocate("Notes", "notes").unwrap();
    assert_eq!((moved.path.as_str(), moved.links), ("notes", 0));
    let paths: Vec<_> = vault.scan().unwrap().into_iter().map(|e| e.path).collect();
    assert_eq!(paths, ["notes", "notes/README.MD", "a.md"]);
    let same = vault.relocate("a.md", "a.md").unwrap();
    assert_eq!((same.path.as_str(), same.links), ("a.md", 0));
    let back = vault.relocate("notes/README.MD", "NOTES/설명.md").unwrap();
    assert_eq!(back.path, "notes/설명.MD");
    assert_eq!(folder.read("a.md"), "[[설명]] [가](notes/설명.MD)");
}

#[test]
fn a_move_that_fails_leaves_everything_as_it_was() {
    let folder = Temp::new();
    folder.write("가/노트.md", "[[나]] ![그림](그림.png)");
    folder.write("가/그림.png", "그림");
    folder.write("가/다.md", "[[노트]]");
    folder.write("나.md", "[[노트]] [가](가/노트.md)");
    folder.write("하.md", "[[가/노트]]");
    folder.write("있는 글.txt", "글");
    symlink("/없는 곳", folder.0.join("숨은 링크.md")).unwrap();
    symlink("/tmp", folder.0.join("밖")).unwrap();
    let deep = vec!["ㄱ"; 32].join("/");
    let deeper = format!("{deep}/ㄱ");
    let locked = folder.0.join("하.md");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o444)).unwrap();
    let before = folder.everything();
    let vault = folder.vault();
    let why = |error: &Error| match error {
        Error::Stuck(path) if path == "하.md" => "막힘",
        Error::Taken => "이미 있음",
        Error::Invalid(_) => "이름",
        Error::Missing => "없음",
        _ => "다른 까닭",
    };
    let cases = [
        ("가/노트.md", "새 폴더/안/새 이름", "막힘"),
        ("가", "라/마", "막힘"),
        ("가/다.md", "가/노트", "이미 있음"),
        ("나.md", "숨은 링크", "이미 있음"),
        ("나.md", "있는 글.txt/나", "이미 있음"),
        ("나.md", "밖/나", "이미 있음"),
        ("가", "가/안/가", "이름"),
        ("가", "가/가", "이름"),
        ("나.md", "../나", "이름"),
        ("나.md", ".숨김/나", "이름"),
        ("나.md", "새 폴더/.나", "이름"),
        ("나.md", "새 폴더/가:나/다", "이름"),
        ("나.md", "", "이름"),
        ("나.md", "/나", "이름"),
        ("가", deeper.as_str(), "이름"),
        ("없음.md", "새 폴더/나", "없음"),
    ];
    for (from, to, expected) in cases {
        let error = vault.relocate(from, to).unwrap_err();
        assert_eq!(why(&error), expected, "{from} → {to}: {error:?}");
        assert_eq!(folder.everything(), before, "{from} → {to}");
    }
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).unwrap();
    let deepest = vault.relocate("나.md", &format!("{deep}/나")).unwrap();
    assert!(vault.scan().unwrap().iter().any(|e| e.path == deepest.path));
}

#[test]
fn unreadable_notes_are_counted_and_left_alone() {
    let folder = Temp::new();
    folder.write("가.md", "");
    folder.write("나.md", "[[가]]");
    fs::write(folder.0.join("다.md"), [b'[', b'[', 0xff, b']', b']']).unwrap();
    let big = format!("[[가]]\n{}", "글\n".repeat(700_000));
    folder.write("큰 글.md", &big);
    let moved = folder.vault().relocate("가.md", "새 이름").unwrap();
    assert_eq!((moved.notes, moved.links, moved.unread), (2, 2, 1));
    assert!(folder.read("큰 글.md").starts_with("[[새 이름]]\n글"));
}

fn discarded(vault: &Vault) -> Vec<String> {
    let entries = vault.discarded().unwrap().into_iter();
    entries.map(|entry| entry.path).collect()
}

#[test]
fn a_discarded_note_comes_back_where_it_was() {
    let folder = Temp::new();
    folder.write("회의/첫 모임.md", "하나");
    folder.write("회의/그림.png", "그림");
    folder.write("시작.md", "[[첫 모임]]");
    let vault = folder.vault();
    assert!(vault.discarded().unwrap().is_empty());
    let first = vault.discard("회의/첫 모임.md").unwrap();
    assert_eq!(first, "회의/첫 모임.md");
    assert_eq!(folder.read(".trash/회의/첫 모임.md"), "하나");
    assert_eq!(folder.read("시작.md"), "[[첫 모임]]");
    folder.write("회의/첫 모임.md", "둘");
    assert_eq!(
        vault.discard("회의/첫 모임.md").unwrap(),
        "회의/첫 모임 (지움 2).md"
    );
    let folder_too = vault.discard("회의").unwrap();
    assert_eq!(folder_too, "회의 (지움 2)");
    let there = ["회의", "회의/첫 모임.md", "회의/첫 모임 (지움 2).md"];
    assert_eq!(discarded(&vault), there);
    fs::create_dir(folder.0.join("회의")).unwrap();
    assert_eq!(discarded(&vault), there[1..]);
    assert_eq!(
        vault.restore("회의/첫 모임 (지움 2).md").unwrap(),
        "회의/첫 모임.md"
    );
    assert_eq!(folder.read("회의/첫 모임.md"), "둘");
    assert_eq!(
        vault.restore("회의/첫 모임.md").unwrap(),
        "회의/첫 모임 2.md"
    );
    assert_eq!(folder.read("회의/첫 모임 2.md"), "하나");
    assert_eq!(vault.restore("회의 (지움 2)").unwrap(), "회의 2");
    assert_eq!(folder.read("회의 2/그림.png"), "그림");
    let left = folder.everything().into_keys();
    let left: Vec<_> = left.filter(|path| path.starts_with(".trash")).collect();
    assert_eq!(left, [".trash/"]);
    let error = vault.restore("회의/첫 모임.md").unwrap_err();
    assert!(matches!(error, Error::Missing));
    let shown = vault.scan().unwrap().into_iter().map(|entry| entry.path);
    let shown: Vec<_> = shown.collect();
    assert_eq!(
        shown,
        ["회의", "회의/첫 모임.md", "회의/첫 모임 2.md", "시작.md"]
    );
}

#[test]
fn a_note_in_a_folder_discarded_twice_comes_back_to_the_folder_it_left() {
    let folder = Temp::new();
    let vault = folder.vault();
    for text in ["하나", "둘"] {
        folder.write("회의/안/첫 모임.md", text);
        vault.discard("회의").unwrap();
    }
    let second = "회의 (지움 2)/안/첫 모임.md";
    let there = discarded(&vault);
    assert!(there.len() == 6 && there.iter().any(|path| path == second));
    assert_eq!(vault.restore(second).unwrap(), "회의/안/첫 모임.md");
    assert_eq!(folder.read("회의/안/첫 모임.md"), "둘");
    assert_eq!(discarded(&vault), ["회의/안/첫 모임.md"]);
    let again = vault.restore("회의/안/첫 모임.md").unwrap();
    assert_eq!(again, "회의/안/첫 모임 2.md");
    assert_eq!(folder.read(&again), "하나");
    assert!(discarded(&vault).is_empty());
}

#[test]
fn the_trash_never_leads_out_of_the_vault() {
    let (folder, outside) = (Temp::new(), Temp::new());
    folder.write("가/나.md", "글");
    outside.write("밖.md", "밖");
    symlink(&outside.0, folder.0.join(".trash")).unwrap();
    let (before, away) = (folder.everything(), outside.everything());
    let vault = folder.vault();
    for path in ["가/나.md", "가"] {
        assert!(matches!(vault.discard(path), Err(Error::File(_))));
    }
    assert!(matches!(vault.discarded(), Err(Error::File(_))));
    assert!(matches!(vault.restore("밖.md"), Err(Error::File(_))));
    assert_eq!((folder.everything(), outside.everything()), (before, away));
    fs::remove_file(folder.0.join(".trash")).unwrap();
    fs::create_dir(folder.0.join(".trash")).unwrap();
    symlink(&outside.0, folder.0.join(".trash/가")).unwrap();
    assert!(matches!(vault.discard("가/나.md"), Err(Error::Taken)));
    for path in ["", "../가", ".trash", ".trash/가", "/가", "가/../가"] {
        let refused = |result: Result<String, Error>| matches!(result, Err(Error::Invalid(_)));
        assert!(
            refused(vault.discard(path)) && refused(vault.restore(path)),
            "{path}"
        );
    }
    assert!(matches!(vault.discard("없음.md"), Err(Error::Missing)));
    assert!(matches!(vault.restore("없음.md"), Err(Error::Missing)));
    assert_eq!(folder.read("가/나.md"), "글");
    assert_eq!(outside.everything().len(), 1);
}

const NAMES: [&str; 8] = [
    "가",
    "나",
    "다 라",
    "A",
    "표 (1)",
    "100%",
    "왜? & [답]",
    "a.b",
];
const FOLDERS: [&str; 6] = ["", "가/", "나/", "나/다/", "자료 #1/", "A/"];

fn address(from: &str, to: &str, rng: &mut Rng) -> String {
    let encode = |text: &str| {
        let mut out = String::new();
        for c in text.chars() {
            if " %#()&[]?".contains(c) {
                out.push_str(&format!("%{:02x}", u32::from(c)));
            } else {
                out.push(c);
            }
        }
        out
    };
    if rng.next_u64().is_multiple_of(4) {
        return format!("/{}", encode(to));
    }
    format!("{}{}", "../".repeat(from.matches('/').count()), encode(to))
}

fn random_link(from: &str, rng: &mut Rng) -> String {
    let folder = *rng.pick(&FOLDERS).unwrap();
    let name = *rng.pick(&NAMES).unwrap();
    let file = format!("{folder}그림.png");
    let note = address(from, &format!("{folder}{name}.md"), rng);
    match rng.next_u64() % 9 {
        0 | 1 => format!("[[{name}]]"),
        2 => format!("[[{folder}{name}|별칭]]"),
        3 => format!("![[/{folder}{name}.md#자리]]"),
        4 | 5 => format!("[글]({note}#자리)"),
        6 => format!("[글](<{note}> '제목')"),
        7 => format!("![그림]({})", address(from, &file, rng)),
        _ => format!("![[{file}]]"),
    }
}

fn is_file(folder: &Temp, path: &str) -> bool {
    path.ends_with(".png") && folder.0.join(path).is_file()
}

fn reached(vault: &Temp, index: &Index, from: &str, line: &str) -> Option<String> {
    let mut found = None;
    parse(line).unwrap().visit(&mut |part| {
        let Part::Inline(inline) = part else { return };
        match &inline.span {
            Span::Wiki { note, .. } => {
                let named = index.named(note).map(|entry| entry.path.clone());
                found = named.or_else(|| is_file(vault, note).then(|| note.clone()));
            }
            Span::Link { target, .. } | Span::Image { target, .. } => {
                let noted = local(from, target).and_then(|(path, _)| index.placed(&path));
                let folder = from.rsplit_once('/').map_or("", |(folder, _)| folder);
                let folder = if target.starts_with('/') { "" } else { folder };
                let path = target.trim_start_matches('/').replace("%20", " ");
                let path = path.replace("%23", "#");
                let mut parts: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
                for part in path.split('/') {
                    if part == ".." {
                        parts.pop();
                    } else if part != "." {
                        parts.push(part);
                    }
                }
                let path = parts.join("/");
                let file = is_file(vault, &path);
                found = noted
                    .map(|e| e.path.clone())
                    .or_else(|| file.then_some(path));
            }
            _ => {}
        }
    });
    found
}

type Reaching = BTreeMap<(String, usize), (String, Option<String>)>;

fn reaching(folder: &Temp) -> Reaching {
    let mut index = Index::default();
    index.list(folder.vault().scan().unwrap());
    let mut all = BTreeMap::new();
    for entry in index.notes() {
        for (row, line) in folder.read(&entry.path).lines().enumerate() {
            let to = reached(folder, &index, &entry.path, line);
            all.insert((entry.path.clone(), row), (line.to_owned(), to));
        }
    }
    all
}

#[test]
fn every_link_reaches_the_same_note_after_a_random_move() {
    let (mut done, mut refused) = (0, 0);
    for seed in 0..250 {
        let mut rng = Rng::from_seed(seed);
        let folder = Temp::new();
        for _ in 0..12 {
            let place = *rng.pick(&FOLDERS).unwrap();
            let path = format!("{place}{}.md", rng.pick(&NAMES).unwrap());
            let lines = (0..6).map(|row| format!("{row}: {} 끝", random_link(&path, &mut rng)));
            folder.write(&path, &lines.collect::<Vec<_>>().join("\n"));
            folder.write(&format!("{place}그림.png"), "그림");
        }
        let vault = folder.vault();
        let entries = vault.scan().unwrap();
        let entry = rng.pick(&entries).unwrap().clone();
        let to = format!(
            "{}{}",
            rng.pick(&FOLDERS).unwrap(),
            rng.pick(&["가", "새 이름", "a.b"]).unwrap()
        );
        let (before, files) = (reaching(&folder), folder.everything());
        let moved = match vault.relocate(&entry.path, &to) {
            Ok(moved) => moved,
            Err(error) => {
                let known = matches!(error, Error::Taken | Error::Invalid(_) | Error::Stuck(_));
                assert!(known, "{seed}: {error:?}");
                assert_eq!(folder.everything(), files, "{seed}");
                refused += 1;
                continue;
            }
        };
        done += 1;
        let step = Move {
            from: entry.path.clone(),
            to: moved.path.clone(),
        };
        let place = |path: &str| step.place(path).unwrap_or_else(|| path.to_owned());
        let after = reaching(&folder);
        assert_eq!(after.len(), before.len(), "{seed}");
        for ((path, row), (line, to)) in &before {
            let (new, now) = &after[&(place(path), *row)];
            if let Some(to) = to {
                let context = format!("{seed} {} → {}: {path} {line} → {new}", step.from, step.to);
                assert_eq!(now.as_deref(), Some(place(to).as_str()), "{context}");
            }
            assert_eq!(
                new.starts_with(&format!("{row}: ")),
                line.starts_with(&format!("{row}: "))
            );
            assert!(new.ends_with(" 끝"), "{seed} {new}");
        }
        let old = match entry.kind {
            Kind::Note => entry.path.trim_end_matches(".md"),
            Kind::Folder => entry.path.as_str(),
        };
        if vault.relocate(&moved.path, old).is_ok() {
            for (at, (_, to)) in reaching(&folder) {
                let first = &before[&at].1;
                assert!(first.is_none() || *first == to, "{seed} {at:?}");
            }
        }
    }
    assert!(done > 120 && refused > 20, "{done} {refused}");
}

#[test]
fn many_links_are_changed_in_time() {
    let folder = Temp::new();
    for n in 0..2_000 {
        let link = if n % 20 == 0 {
            "[[가운데]]"
        } else {
            "[[글 1]]"
        };
        folder.write(&format!("묶음 {}/글 {n}.md", n % 10), link);
    }
    folder.write("가운데.md", "");
    let vault = folder.vault();
    let clock = Instant::now();
    let moved = vault.relocate("가운데.md", "새 가운데").unwrap();
    let took = clock.elapsed();
    assert_eq!(moved.links, 100);
    assert!(took < Duration::from_secs(5), "{took:?}");
}

#[test]
fn a_note_is_made_together_with_its_folder_or_not_at_all() {
    let folder = Temp::new();
    folder.write("자료.md", "글");
    folder.write("표/하나.md", "글");
    let vault = folder.vault();
    let made = vault.create_in("데일리/2026", "2026-12-23").unwrap();
    assert_eq!(made, "데일리/2026/2026-12-23.md");
    assert_eq!(vault.create_in("", "맨 위").unwrap(), "맨 위.md");
    symlink(std::env::temp_dir(), folder.0.join("바깥")).unwrap();
    let before = folder.everything();
    let refused = [
        ("데일리/2026", "2026-12-23"),
        ("새것/더 새것", "a/b"),
        ("새것/.숨김", "글"),
        ("새것/..", "글"),
        ("자료.md", "글"),
        ("바깥", "글"),
        (".trash", "글"),
    ];
    for (folder, title) in refused {
        assert!(vault.create_in(folder, title).is_err(), "{folder}/{title}");
    }
    assert_eq!(folder.everything(), before);
}
