#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use kestrel_base::rng::Rng;
use kestrel_vault::{Error, MAX_ATTACHMENT, Vault, linked};
use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let name = Rng::from_entropy().unwrap().next_u64();
        let name = format!("kestrel-attach-test-{name:016x}");
        let path = std::env::temp_dir().canonicalize().unwrap().join(name);
        fs::create_dir_all(path.join("볼트")).unwrap();
        fs::create_dir(path.join("밖")).unwrap();
        Self(path)
    }

    fn vault(&self) -> Vault {
        Vault::open(&self.0.join("볼트")).unwrap()
    }

    fn outside(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join("밖").join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn inside(&self, path: &str) -> PathBuf {
        self.0.join("볼트").join(path)
    }

    fn names(&self, folder: &str) -> Vec<String> {
        let entries = fs::read_dir(self.inside(folder)).unwrap();
        let name = |entry: std::io::Result<fs::DirEntry>| entry.unwrap().file_name();
        let mut names: Vec<_> = entries.map(name).collect();
        names.sort();
        let names = names.into_iter();
        names.map(|name| name.into_string().unwrap()).collect()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_file_is_copied_under_a_free_name_and_the_first_one_stays() {
    let temp = Temp::new();
    let vault = temp.vault();
    let from = temp.outside("그림 1.png", b"one");
    assert_eq!(vault.attach(&from).unwrap(), "첨부/그림 1.png");
    fs::write(&from, b"two").unwrap();
    assert_eq!(vault.attach(&from).unwrap(), "첨부/그림 1 2.png");
    let read = |path: &str| fs::read(temp.inside(path)).unwrap();
    assert_eq!(read("첨부/그림 1.png"), b"one");
    assert_eq!(read("첨부/그림 1 2.png"), b"two");
    assert_eq!(fs::read(&from).unwrap(), b"two");
}

#[test]
fn a_vault_that_already_keeps_attachments_goes_on_using_that_folder() {
    for (made, expected) in [
        ("Attachments", "Attachments/a.pdf"),
        ("ASSETS", "ASSETS/a.pdf"),
        ("그림", "첨부/a.pdf"),
    ] {
        let temp = Temp::new();
        fs::create_dir(temp.inside(made)).unwrap();
        let from = temp.outside("a.pdf", b"x");
        assert_eq!(temp.vault().attach(&from).unwrap(), expected);
    }
}

#[test]
fn names_lose_what_a_link_cannot_hold() {
    let temp = Temp::new();
    for (name, expected) in [
        ("a[1]|b#c^.png", "첨부/a 1  b c.png"),
        (".env", "첨부/env"),
        ("a%20b.png", "첨부/a b.png"),
        ("a%252Fb.png", "첨부/a b 2.png"),
        ("50%.png", "첨부/50%.png"),
        ("묶음.tar.gz", "첨부/묶음.tar.gz"),
        ("끝에 점.", "첨부/끝에 점."),
        ("낱말.이름은 길다", "첨부/낱말.이름은 길다"),
        ("노트.md", "첨부/노트.md"),
    ] {
        let from = temp.outside(name, b"x");
        assert_eq!(temp.vault().attach(&from).unwrap(), expected, "{name}");
    }
    let long = format!("{}.jpeg", "가".repeat(80));
    let placed = temp.vault().attach(&temp.outside(&long, b"x")).unwrap();
    assert!(placed.len() <= "첨부/".len() + 200 && placed.ends_with("가.jpeg"));
}

#[test]
fn only_a_plain_file_is_attached_and_nothing_is_left_behind() {
    let temp = Temp::new();
    let vault = temp.vault();
    let outside = temp.0.join("밖");
    let real = temp.outside("진짜.txt", b"x");
    symlink(&real, outside.join("링크.txt")).unwrap();
    symlink(&outside, temp.0.join("링크 폴더")).unwrap();
    fs::create_dir(outside.join("폴더")).unwrap();
    let pipe = outside.join("관");
    assert!(
        Command::new("/usr/bin/mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    for name in ["링크.txt", "폴더", "관"] {
        let attached = vault.attach(&outside.join(name));
        assert!(
            matches!(attached, Err(Error::Invalid("attachment"))),
            "{name}"
        );
    }
    let missing = vault.attach(&outside.join("없음.txt"));
    assert!(matches!(missing, Err(Error::Missing)));
    for bad in [Path::new("밖/진짜.txt"), Path::new("/"), Path::new("")] {
        assert!(vault.attach(bad).is_err(), "{bad:?}");
    }
    let large = fs::File::create(outside.join("큰.bin")).unwrap();
    large.set_len(MAX_ATTACHMENT + 1).unwrap();
    let attached = vault.attach(&outside.join("큰.bin"));
    assert!(matches!(attached, Err(Error::Limit("attachment"))));
    assert!(temp.names("").is_empty());
}

#[test]
fn a_downloaded_file_keeps_its_mark() {
    let temp = Temp::new();
    let from = temp.outside("받은 것.pdf", b"x");
    let mark = "0083;00000000;Test;";
    let name = "com.apple.quarantine";
    let marked = Command::new("/usr/bin/xattr")
        .args(["-w", name, mark])
        .arg(&from)
        .status();
    assert!(marked.unwrap().success());
    let placed = temp.vault().attach(&from).unwrap();
    let read = Command::new("/usr/bin/xattr")
        .args(["-p", name])
        .arg(temp.inside(&placed))
        .output()
        .unwrap();
    assert!(String::from_utf8(read.stdout).unwrap().starts_with("0083;"));
}

#[test]
fn a_linked_file_is_found_by_place_by_name_and_by_address() {
    let temp = Temp::new();
    let made = [
        "첨부/문서.pdf",
        "자료/깊이/표.xlsx",
        "노트/a.zip",
        ".숨김/열쇠.txt",
    ];
    for path in made {
        fs::create_dir_all(temp.inside(path).parent().unwrap()).unwrap();
        fs::write(temp.inside(path), b"x").unwrap();
    }
    let vault = temp.vault();
    for (target, wiki, expected) in [
        ("첨부/문서.pdf", true, Some("첨부/문서.pdf")),
        ("문서.pdf", true, Some("첨부/문서.pdf")),
        ("표.XLSX", true, Some("자료/깊이/표.xlsx")),
        ("옛 곳/표.xlsx", true, Some("자료/깊이/표.xlsx")),
        ("없음.xlsx", true, None),
        ("a.zip", false, Some("노트/a.zip")),
        (
            "../%EC%B2%A8%EB%B6%80/문서.pdf",
            false,
            Some("첨부/문서.pdf"),
        ),
        ("../../밖.pdf", false, None),
        ("https://example.com/a.zip", false, None),
        ("첨부", true, None),
        (".숨김/열쇠.txt", true, None),
        ("열쇠.txt", true, None),
        ("../.숨김/열쇠.txt", false, None),
        ("../밖/x", true, None),
    ] {
        let found = vault.locate("노트/처음.md", target, wiki).ok();
        assert_eq!(found.as_deref(), expected, "{target}");
    }
}

#[test]
fn pictures_are_shown_and_other_files_are_linked() {
    for (path, expected) in [
        ("첨부/그림.PNG", "![[첨부/그림.PNG]]"),
        ("첨부/사진.jpeg", "![[첨부/사진.jpeg]]"),
        ("첨부/문서.pdf", "[[첨부/문서.pdf]]"),
        ("첨부/노트.md", "[[첨부/노트]]"),
        ("첨부/이름", "[[첨부/이름]]"),
    ] {
        assert_eq!(linked(path), expected);
    }
}
