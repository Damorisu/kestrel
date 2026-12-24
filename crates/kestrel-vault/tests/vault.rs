#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use kestrel_base::rng::Rng;
use kestrel_vault::{Entry, Error, Kind, MAX_DEPTH, MAX_NOTE_BYTES, Vault};
use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

struct Temp(PathBuf);
impl Temp {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "kestrel-vault-test-{label}-{:016x}",
            Rng::from_entropy().unwrap().next_u64()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct ModeGuard(PathBuf, u32);
impl Drop for ModeGuard {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(self.1));
    }
}

struct UnlockGuard(PathBuf);
impl Drop for UnlockGuard {
    fn drop(&mut self) {
        let _ = Command::new("/usr/bin/chflags")
            .args(["nouchg"])
            .arg(&self.0)
            .status();
    }
}

fn entry_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn open_and_name() {
    let tmp = Temp::new("open");
    let root = tmp.0.join("\u{1107}\u{1169}\u{11AF}\u{1110}\u{1161}");
    fs::create_dir(&root).unwrap();
    let v = Vault::open(&root).unwrap();
    assert_eq!(v.name(), "볼타");

    let alias = tmp.0.join("alias");
    symlink(&root, &alias).unwrap();
    let va = Vault::open(&alias).unwrap();
    assert_eq!(va.name(), "alias");
    fs::write(root.join("ok.md"), "ok").unwrap();
    symlink(root.join("ok.md"), root.join("inner-link.md")).unwrap();
    assert_eq!(va.read("ok.md").unwrap(), "ok");
    assert!(matches!(va.read("inner-link.md"), Err(Error::File(_))));

    let slash = Vault::open(Path::new("/")).unwrap();
    assert_eq!(slash.name(), "볼트");

    let regular = tmp.0.join("file.md");
    fs::write(&regular, "x").unwrap();
    assert!(matches!(Vault::open(&regular), Err(Error::File(_))));
    assert!(matches!(
        Vault::open(&tmp.0.join("missing")),
        Err(Error::File(_))
    ));
    assert!(matches!(
        Vault::open(Path::new("relative")),
        Err(Error::Invalid("path"))
    ));
}

#[test]
fn scan_synthetic_vault_table() {
    let tmp = Temp::new("scan-table");
    let vault_dir = tmp.0.join("vault");
    let outside = tmp.0.join("outside");
    fs::create_dir(&vault_dir).unwrap();
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("secret.md"), "outside").unwrap();

    fs::create_dir(vault_dir.join(".hidden")).unwrap();
    fs::write(vault_dir.join(".hidden/secret.md"), "hidden").unwrap();
    fs::write(vault_dir.join(".dot.md"), "dot").unwrap();
    fs::write(vault_dir.join(".md"), "just-ext").unwrap();
    fs::write(vault_dir.join("ignore.txt"), "txt").unwrap();

    fs::create_dir(vault_dir.join("empty")).unwrap();
    fs::create_dir_all(vault_dir.join("empty-parent/empty-child")).unwrap();
    fs::create_dir(vault_dir.join("only-txt")).unwrap();
    fs::write(vault_dir.join("only-txt/readme.txt"), "no md").unwrap();
    fs::create_dir(vault_dir.join("only-link")).unwrap();
    symlink(
        vault_dir.join("root-a.MD"),
        vault_dir.join("only-link/a.md"),
    )
    .unwrap();

    let nfd_dir = "\u{1100}\u{1161}\u{1102}\u{1161}";
    let nfd_file = "\u{1102}\u{1169}\u{1110}\u{1173}.MD";
    fs::create_dir(vault_dir.join(nfd_dir)).unwrap();
    fs::write(vault_dir.join(nfd_dir).join(nfd_file), "hangul").unwrap();

    fs::create_dir(vault_dir.join("2주차")).unwrap();
    fs::write(vault_dir.join("2주차/memo.Md"), "m").unwrap();
    fs::create_dir(vault_dir.join("10주차")).unwrap();
    fs::write(vault_dir.join("10주차/memo.md"), "m").unwrap();
    fs::create_dir(vault_dir.join("1주차")).unwrap();
    fs::write(vault_dir.join("1주차/10번.md"), "a").unwrap();
    fs::write(vault_dir.join("1주차/2번.md"), "b").unwrap();
    fs::write(vault_dir.join("1주차/1번.md"), "c").unwrap();

    fs::write(vault_dir.join("root-b.mD"), "b").unwrap();
    fs::write(vault_dir.join("root-a.MD"), "a").unwrap();

    symlink(outside.join("secret.md"), vault_dir.join("link-outside.md")).unwrap();
    symlink(&outside, vault_dir.join("link-outside-dir")).unwrap();
    symlink(
        vault_dir.join("root-a.MD"),
        vault_dir.join("link-inside.md"),
    )
    .unwrap();
    symlink(vault_dir.join("1주차"), vault_dir.join("link-inside-dir")).unwrap();
    assert!(
        Command::new("/usr/bin/mkfifo")
            .arg(vault_dir.join("pipe.md"))
            .status()
            .unwrap()
            .success()
    );

    let mut deep = vault_dir.clone();
    let mut deep_rel = String::new();
    for i in 1..=MAX_DEPTH {
        let seg = format!("z{i:02}");
        deep.push(&seg);
        if !deep_rel.is_empty() {
            deep_rel.push('/');
        }
        deep_rel.push_str(&seg);
    }
    fs::create_dir_all(&deep).unwrap();
    fs::write(deep.join("ok.md"), "at depth 32").unwrap();
    fs::create_dir(deep.join("too-deep")).unwrap();
    fs::write(deep.join("too-deep/skip.md"), "at depth 33").unwrap();

    let vault = Vault::open(&vault_dir).unwrap();
    let entries = vault.scan().unwrap();

    let mut expected = vec![
        Entry {
            path: "1주차".into(),
            title: "1주차".into(),
            depth: 0,
            kind: Kind::Folder,
        },
        Entry {
            path: "1주차/1번.md".into(),
            title: "1번".into(),
            depth: 1,
            kind: Kind::Note,
        },
        Entry {
            path: "1주차/2번.md".into(),
            title: "2번".into(),
            depth: 1,
            kind: Kind::Note,
        },
        Entry {
            path: "1주차/10번.md".into(),
            title: "10번".into(),
            depth: 1,
            kind: Kind::Note,
        },
        Entry {
            path: "2주차".into(),
            title: "2주차".into(),
            depth: 0,
            kind: Kind::Folder,
        },
        Entry {
            path: "2주차/memo.Md".into(),
            title: "memo".into(),
            depth: 1,
            kind: Kind::Note,
        },
        Entry {
            path: "10주차".into(),
            title: "10주차".into(),
            depth: 0,
            kind: Kind::Folder,
        },
        Entry {
            path: "10주차/memo.md".into(),
            title: "memo".into(),
            depth: 1,
            kind: Kind::Note,
        },
    ];
    let mut chain = String::new();
    for i in 1..=MAX_DEPTH {
        let seg = format!("z{i:02}");
        if !chain.is_empty() {
            chain.push('/');
        }
        chain.push_str(&seg);
        expected.push(Entry {
            path: chain.clone(),
            title: seg,
            depth: i - 1,
            kind: Kind::Folder,
        });
    }
    expected.push(Entry {
        path: format!("{deep_rel}/ok.md"),
        title: "ok".into(),
        depth: MAX_DEPTH,
        kind: Kind::Note,
    });
    expected.extend([
        Entry {
            path: nfd_dir.into(),
            title: "가나".into(),
            depth: 0,
            kind: Kind::Folder,
        },
        Entry {
            path: format!("{nfd_dir}/{nfd_file}"),
            title: "노트".into(),
            depth: 1,
            kind: Kind::Note,
        },
        Entry {
            path: "root-a.MD".into(),
            title: "root-a".into(),
            depth: 0,
            kind: Kind::Note,
        },
        Entry {
            path: "root-b.mD".into(),
            title: "root-b".into(),
            depth: 0,
            kind: Kind::Note,
        },
    ]);

    assert_eq!(entries, expected);
    assert_eq!(
        vault.read(&format!("{nfd_dir}/{nfd_file}")).unwrap(),
        "hangul"
    );
}

#[test]
fn scan_unreadable_subfolder_and_root() {
    let tmp = Temp::new("unreadable");
    let sub = tmp.0.join("locked");
    fs::create_dir(&sub).unwrap();
    fs::write(sub.join("inside.md"), "x").unwrap();
    fs::write(tmp.0.join("visible.md"), "ok").unwrap();

    fs::set_permissions(&sub, fs::Permissions::from_mode(0o000)).unwrap();
    let _sub_guard = ModeGuard(sub.clone(), 0o700);
    let vault = Vault::open(&tmp.0).unwrap();
    let entries = vault.scan().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].path, "visible.md");

    fs::set_permissions(&tmp.0, fs::Permissions::from_mode(0o000)).unwrap();
    let _root_guard = ModeGuard(tmp.0.clone(), 0o700);
    assert!(matches!(vault.scan(), Err(Error::File(_))));
}

#[test]
fn save_preserves_mode_xattr_and_created() {
    let tmp = Temp::new("metadata");
    let note = tmp.0.join("tagged.md");
    fs::write(&note, "old body").unwrap();
    fs::set_permissions(&note, fs::Permissions::from_mode(0o640)).unwrap();
    assert!(
        Command::new("/usr/bin/touch")
            .args(["-t", "202001020304.05"])
            .arg(&note)
            .status()
            .unwrap()
            .success()
    );
    let tag_key = "com.apple.metadata:_kMDItemUserTags";
    assert!(
        Command::new("/usr/bin/xattr")
            .args(["-w", tag_key, "kestrel-blue"])
            .arg(&note)
            .status()
            .unwrap()
            .success()
    );
    let created_before = fs::metadata(&note).unwrap().created().unwrap();

    let vault = Vault::open(&tmp.0).unwrap();
    let stamp_before = vault.stamp("tagged.md").unwrap();
    vault.save("tagged.md", "old body", "old body").unwrap();
    assert_eq!(vault.stamp("tagged.md").unwrap(), stamp_before);

    vault.save("tagged.md", "old body", "new body!").unwrap();
    assert_eq!(vault.read("tagged.md").unwrap(), "new body!");
    assert_ne!(vault.stamp("tagged.md").unwrap(), stamp_before);

    let meta = fs::metadata(&note).unwrap();
    assert_eq!(meta.mode() & 0o7777, 0o640);
    assert_eq!(meta.created().unwrap(), created_before);
    let xattr = Command::new("/usr/bin/xattr")
        .args(["-p", tag_key])
        .arg(&note)
        .output()
        .unwrap();
    assert!(xattr.status.success());
    assert_eq!(
        String::from_utf8(xattr.stdout).unwrap().trim(),
        "kestrel-blue"
    );
    assert_eq!(entry_names(&tmp.0), vec!["tagged.md"]);
}

#[test]
fn save_concurrent_readers_200_writes() {
    let tmp = Temp::new("concurrent");
    let note = tmp.0.join("live.md");
    let init = "version-000:".to_owned() + &"a".repeat(2048);
    fs::write(&note, &init).unwrap();
    let vault = Vault::open(&tmp.0).unwrap();

    let ready = AtomicBool::new(false);
    let done = AtomicBool::new(false);
    let start = Instant::now();
    let mut reads = 0usize;
    thread::scope(|s| {
        let reader = s.spawn(|| {
            let mut count = 0usize;
            let mut prev = 0usize;
            while !done.load(Ordering::Acquire) {
                let text = vault.read("live.md").unwrap();
                let (head, tail) = text.split_once(':').unwrap();
                assert!(head.starts_with("version-"));
                let num: usize = head.strip_prefix("version-").unwrap().parse().unwrap();
                assert!(num >= prev);
                prev = num;
                let expected_ch = if num.is_multiple_of(2) { b'a' } else { b'b' };
                assert_eq!(tail.len(), 2048);
                assert!(tail.bytes().all(|b| b == expected_ch));
                count += 1;
                ready.store(true, Ordering::Release);
            }
            count
        });

        while !ready.load(Ordering::Acquire) {
            thread::yield_now();
        }
        let mut seen = init;
        for i in 1..=200usize {
            let ch = if i.is_multiple_of(2) { "a" } else { "b" };
            let next = format!("version-{i:03}:{}", ch.repeat(2048));
            vault.save("live.md", &seen, &next).unwrap();
            seen = next;
        }
        done.store(true, Ordering::Release);
        reads = reader.join().unwrap();
    });
    let elapsed = start.elapsed();
    assert!(reads > 0);
    assert!(
        elapsed < Duration::from_secs(5),
        "200 saves took {elapsed:?}"
    );
    assert_eq!(entry_names(&tmp.0), vec!["live.md"]);
}

#[test]
fn save_rejections_leave_disk_untouched_and_clean() {
    let tmp = Temp::new("rejections");
    let vault = Vault::open(&tmp.0).unwrap();

    let changed = tmp.0.join("changed.md");
    fs::write(&changed, "disk-val").unwrap();
    fs::set_permissions(&changed, fs::Permissions::from_mode(0o640)).unwrap();
    assert!(matches!(
        vault.save("changed.md", "same-len", "updated"),
        Err(Error::Changed)
    ));
    assert!(matches!(
        vault.save("changed.md", "short", "updated"),
        Err(Error::Changed)
    ));
    assert!(matches!(
        vault.save("changed.md", "same-len", "same-len"),
        Err(Error::Changed)
    ));
    assert_eq!(fs::read_to_string(&changed).unwrap(), "disk-val");
    assert_eq!(fs::metadata(&changed).unwrap().mode() & 0o7777, 0o640);

    assert!(matches!(
        vault.save("deleted.md", "old", "new"),
        Err(Error::Missing)
    ));
    assert!(matches!(
        vault.save("deleted.md", "same", "same"),
        Err(Error::Missing)
    ));
    assert!(!tmp.0.join("deleted.md").exists());

    let outside = tmp.0.join("outside.txt");
    fs::write(&outside, "secret").unwrap();
    let link = tmp.0.join("linked.md");
    symlink(&outside, &link).unwrap();
    assert!(matches!(
        vault.save("linked.md", "secret", "hacked"),
        Err(Error::File(_))
    ));
    assert!(matches!(
        vault.save("linked.md", "secret", "secret"),
        Err(Error::File(_))
    ));
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read_to_string(&outside).unwrap(), "secret");

    let dir_note = tmp.0.join("folder.md");
    fs::create_dir(&dir_note).unwrap();
    assert!(matches!(
        vault.save("folder.md", "", "text"),
        Err(Error::File(_))
    ));
    assert!(dir_note.is_dir());

    let ro = tmp.0.join("readonly.md");
    fs::write(&ro, "keep-ro").unwrap();
    fs::set_permissions(&ro, fs::Permissions::from_mode(0o444)).unwrap();
    let _ro_guard = ModeGuard(ro.clone(), 0o644);
    assert!(matches!(
        vault.save("readonly.md", "keep-ro", "overwrite"),
        Err(Error::ReadOnly)
    ));
    assert!(matches!(
        vault.save("readonly.md", "keep-ro", "keep-ro"),
        Err(Error::ReadOnly)
    ));
    assert_eq!(fs::read_to_string(&ro).unwrap(), "keep-ro");
    assert_eq!(fs::metadata(&ro).unwrap().mode() & 0o7777, 0o444);

    let locked = tmp.0.join("locked.md");
    fs::write(&locked, "keep-locked").unwrap();
    assert!(
        Command::new("/usr/bin/chflags")
            .args(["uchg"])
            .arg(&locked)
            .status()
            .unwrap()
            .success()
    );
    let _lock_guard = UnlockGuard(locked.clone());
    assert!(matches!(
        vault.save("locked.md", "keep-locked", "overwrite"),
        Err(Error::ReadOnly)
    ));
    assert_eq!(fs::read_to_string(&locked).unwrap(), "keep-locked");

    let big = "a".repeat(MAX_NOTE_BYTES + 1);
    assert!(matches!(
        vault.save("changed.md", "disk-val", &big),
        Err(Error::Limit("note bytes"))
    ));
    assert_eq!(fs::read_to_string(&changed).unwrap(), "disk-val");

    let names = entry_names(&tmp.0);
    assert!(names.iter().all(|n| !n.ends_with(".tmp")));
    assert_eq!(
        names,
        vec![
            "changed.md",
            "folder.md",
            "linked.md",
            "locked.md",
            "outside.txt",
            "readonly.md",
        ]
    );
}

#[test]
fn escape_and_invalid_paths_rejected_everywhere() {
    let tmp = Temp::new("escape");
    let vault_dir = tmp.0.join("vault");
    let outside = tmp.0.join("outside");
    fs::create_dir(&vault_dir).unwrap();
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("out.md"), "outside").unwrap();
    symlink(&outside, vault_dir.join("out-dir")).unwrap();
    symlink(outside.join("out.md"), vault_dir.join("out-file.md")).unwrap();

    let vault = Vault::open(&vault_dir).unwrap();

    for bad_note in [
        "",
        "/etc/passwd",
        "/tmp/a.md",
        "../outside/out.md",
        "sub/../a.md",
        "..",
        ".",
        ".hidden.md",
        ".hidden/a.md",
        "a/.hidden.md",
        ".md",
        "a//b.md",
        "a/",
        "plain.txt",
        "a\0b.md",
    ] {
        assert!(
            matches!(vault.read(bad_note), Err(Error::Invalid("path"))),
            "read {bad_note:?}"
        );
        assert!(
            matches!(vault.stamp(bad_note), Err(Error::Invalid("path"))),
            "stamp {bad_note:?}"
        );
        assert!(
            matches!(vault.save(bad_note, "", "x"), Err(Error::Invalid("path"))),
            "save {bad_note:?}"
        );
    }

    for bad_folder in [
        "/tmp",
        "../outside",
        "a/../b",
        "..",
        ".",
        ".hidden",
        "a/.hidden",
        "a//b",
        "a/",
        "a\0b",
    ] {
        assert!(
            matches!(
                vault.create(bad_folder, "title"),
                Err(Error::Invalid("path"))
            ),
            "create {bad_folder:?}"
        );
    }

    for link_note in ["out-file.md", "out-dir/out.md"] {
        assert!(
            matches!(vault.read(link_note), Err(Error::File(_))),
            "read {link_note}"
        );
        assert!(
            matches!(vault.stamp(link_note), Err(Error::File(_))),
            "stamp {link_note}"
        );
        assert!(
            matches!(vault.save(link_note, "outside", "pwn"), Err(Error::File(_))),
            "save {link_note}"
        );
    }
    assert!(matches!(
        vault.create("out-dir", "pwn"),
        Err(Error::File(_))
    ));
    assert_eq!(
        fs::read_to_string(outside.join("out.md")).unwrap(),
        "outside"
    );
    assert!(!outside.join("pwn.md").exists());
}

#[test]
fn content_roundtrip_and_limits() {
    let tmp = Temp::new("content");
    let vault = Vault::open(&tmp.0).unwrap();

    let created = vault.create("", "roundtrip").unwrap();
    assert_eq!(created, "roundtrip.md");
    assert_eq!(vault.read(&created).unwrap(), "");

    let bom_crlf = "\u{FEFF}첫 줄\r\n둘째 줄\r\n";
    vault.save(&created, "", bom_crlf).unwrap();
    assert_eq!(vault.read(&created).unwrap(), bom_crlf);
    assert_eq!(fs::read(tmp.0.join(&created)).unwrap(), bom_crlf.as_bytes());

    let longer = "길어진 글\r\n".repeat(100);
    vault.save(&created, bom_crlf, &longer).unwrap();
    assert_eq!(vault.read(&created).unwrap(), longer);

    let shorter = "짧게";
    vault.save(&created, &longer, shorter).unwrap();
    assert_eq!(vault.read(&created).unwrap(), shorter);

    vault.save(&created, shorter, "").unwrap();
    assert_eq!(vault.read(&created).unwrap(), "");
    assert_eq!(fs::read(tmp.0.join(&created)).unwrap(), b"");

    let exact_max = "x".repeat(MAX_NOTE_BYTES);
    vault.save(&created, "", &exact_max).unwrap();
    assert_eq!(vault.read(&created).unwrap().len(), MAX_NOTE_BYTES);

    let over = tmp.0.join("over.md");
    fs::write(&over, vec![b'x'; MAX_NOTE_BYTES + 1]).unwrap();
    assert!(matches!(
        vault.read("over.md"),
        Err(Error::Limit("note bytes"))
    ));

    let bad_utf8 = tmp.0.join("bin.md");
    fs::write(&bad_utf8, [0xFF, 0xFE, 0x00]).unwrap();
    assert!(matches!(vault.read("bin.md"), Err(Error::NotText)));

    assert!(matches!(vault.read("nope.md"), Err(Error::Missing)));
    assert!(matches!(vault.stamp("nope.md"), Err(Error::Missing)));
}

#[test]
fn create_titles_and_collisions() {
    let tmp = Temp::new("create");
    fs::create_dir(tmp.0.join("sub")).unwrap();
    let vault = Vault::open(&tmp.0).unwrap();

    let p1 = vault
        .create("", "  \u{1112}\u{1161}\u{11AB}\u{1100}\u{1173}\u{11AF}  ")
        .unwrap();
    assert_eq!(p1, "한글.md");
    vault.save(&p1, "", "first").unwrap();

    let p2 = vault.create("", "한글").unwrap();
    assert_eq!(p2, "한글 2.md");
    assert_eq!(vault.read(&p1).unwrap(), "first");
    assert_eq!(vault.read(&p2).unwrap(), "");

    let p3 = vault.create("sub", "Note").unwrap();
    assert_eq!(p3, "sub/Note.md");
    vault.save(&p3, "", "keep-case").unwrap();
    let p4 = vault.create("sub", "note").unwrap();
    assert_eq!(p4, "sub/note 2.md");
    assert_eq!(vault.read(&p3).unwrap(), "keep-case");

    let outside = tmp.0.join("outside.txt");
    fs::write(&outside, "safe").unwrap();
    symlink(&outside, tmp.0.join("sym.md")).unwrap();
    let psym = vault.create("", "sym").unwrap();
    assert_eq!(psym, "sym 2.md");
    assert_eq!(fs::read_to_string(&outside).unwrap(), "safe");

    let exact_200 = "a".repeat(200);
    assert_eq!(
        vault.create("", &exact_200).unwrap(),
        format!("{exact_200}.md")
    );

    for bad in [
        "",
        "   ",
        ".dot",
        " .dot",
        &"a".repeat(201),
        "a/b",
        "a\\b",
        "a:b",
        "a#b",
        "a^b",
        "a[b",
        "a]b",
        "a|b",
        "a\0b",
        "a\nb",
        "a\rb",
        "a\tb",
        "a\x1bb",
        "a\x7fb",
        "a\u{0085}b",
        "a\u{061C}b",
        "a\u{200E}b",
        "a\u{200F}b",
        "a\u{2028}b",
        "a\u{2029}b",
        "a\u{202A}b",
        "a\u{202E}b",
        "a\u{2066}b",
        "a\u{2069}b",
    ] {
        assert!(
            matches!(vault.create("", bad), Err(Error::Invalid("title"))),
            "title {bad:?}"
        );
    }

    let dup_dir = tmp.0.join("full");
    fs::create_dir(&dup_dir).unwrap();
    fs::write(dup_dir.join("x.md"), "1").unwrap();
    for n in 2..=999 {
        fs::write(dup_dir.join(format!("x {n}.md")), "n").unwrap();
    }
    assert!(matches!(vault.create("full", "x"), Err(Error::Taken)));
    symlink("nowhere", dup_dir.join("link.md")).unwrap();
    for taken in ["x", "X", "x 999", "link"] {
        assert!(matches!(
            vault.create_only("full", taken),
            Err(Error::Taken)
        ));
    }
    assert_eq!(fs::read_dir(&dup_dir).unwrap().count(), 1000);
    assert_eq!(vault.create_only("full", "y").unwrap(), "full/y.md");
    assert_eq!(fs::read_to_string(dup_dir.join("x.md")).unwrap(), "1");
    assert!(matches!(
        vault.create("no-such-folder", "x"),
        Err(Error::Missing)
    ));
    let ro_dir = tmp.0.join("ro-dir");
    fs::create_dir(&ro_dir).unwrap();
    fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o555)).unwrap();
    let _ro_dir_guard = ModeGuard(ro_dir, 0o755);
    assert!(matches!(vault.create("ro-dir", "x"), Err(Error::ReadOnly)));
    assert!(matches!(vault.create(&p1, "x"), Err(Error::File(_))));
}

#[test]
fn scan_10k_notes_timing() {
    let tmp = Temp::new("10k");
    for d in 0..100 {
        let dir = tmp.0.join(format!("folder-{d:03}"));
        fs::create_dir(&dir).unwrap();
        for n in 0..100 {
            fs::write(dir.join(format!("노트-{n:03}.md")), "body").unwrap();
        }
    }
    let vault = Vault::open(&tmp.0).unwrap();
    let start = Instant::now();
    let entries = vault.scan().unwrap();
    let elapsed = start.elapsed();
    assert_eq!(entries.len(), 10_100);
    assert_eq!(entries[0].path, "folder-000");
    assert_eq!(entries[entries.len() - 1].path, "folder-099/노트-099.md");
    assert!(
        elapsed < Duration::from_secs(5),
        "10k scan took {elapsed:?}"
    );
}
