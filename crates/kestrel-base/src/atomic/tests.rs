use crate::{Error, atomic, tests::Temp};
use kestrel_sys::fs::{Dir, Kind, Metadata};
use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
    thread,
};

#[test]
fn atomic_replace() {
    let tmp = Temp::new();
    let dir = Dir::open(&tmp.0).unwrap();
    dir.create_dir(Path::new("sub")).unwrap();
    let path = PathBuf::from("sub").join("한".repeat(255));
    atomic::write_new(&dir, &path, b"one").unwrap();
    assert_eq!(fs::read(tmp.0.join(&path)).unwrap(), b"one");
    atomic::write(&dir, &path, b"two").unwrap();
    assert_eq!(dir.metadata(&path).unwrap().mode, 0o600);
    assert!(matches!(
        atomic::write_new(&dir, &path, b"three"),
        Err(Error::Sys(kestrel_sys::Error::Os { errno: 17, .. }))
    ));
    assert_eq!(fs::read(tmp.0.join(&path)).unwrap(), b"two");
    assert_eq!(
        dir.open_dir(Path::new("sub"))
            .unwrap()
            .entries()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn atomic_cleanup() {
    let tmp = Temp::new();
    let dir = Dir::open(&tmp.0).unwrap();
    dir.create_dir(Path::new("sub")).unwrap();
    for bad in ["sub", "sub/", "sub//a", "sub/./a", "../a", "/a", ""] {
        assert!(atomic::write(&dir, Path::new(bad), b"x").is_err());
    }
    assert_eq!(dir.entries().unwrap().len(), 1);
    assert!(
        dir.open_dir(Path::new("sub"))
            .unwrap()
            .entries()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn atomic_readers() {
    let tmp = Temp::new();
    let dir = Dir::open(&tmp.0).unwrap();
    let path = Path::new("data");
    let a = vec![1; 1 << 20];
    let b = vec![2; 1 << 20];
    atomic::write(&dir, path, &a).unwrap();
    thread::scope(|scope| {
        let writer = scope.spawn(|| {
            for _ in 0..8 {
                atomic::write(&dir, path, &b).unwrap();
                atomic::write(&dir, path, &a).unwrap();
            }
        });
        loop {
            let data = fs::read(tmp.0.join(path)).unwrap();
            assert!(data == a || data == b);
            if writer.is_finished() {
                break;
            }
        }
    });
}

#[test]
fn temporary_name() {
    for name in ["file".to_owned(), "한".repeat(85)] {
        let path = super::temporary(name.as_ref()).unwrap();
        let text = path.to_str().unwrap();
        assert!(text.len() <= 255);
        let (prefix, hex) = text.strip_suffix(".tmp").unwrap().rsplit_once('.').unwrap();
        assert!(name.starts_with(prefix.strip_prefix('.').unwrap()));
        assert_eq!(prefix.len(), 1 + name.len().min(231));
        assert_eq!(hex.len(), 16);
        assert!(hex.bytes().all(|b| b.is_ascii_hexdigit()));
    }
}

#[test]
fn replace_preserves_metadata_and_checks_seen() {
    let tmp = Temp::new();
    let dir = Dir::open(&tmp.0).unwrap();
    dir.create_dir(Path::new("sub")).unwrap();
    let rel = Path::new("sub/note.md");
    let full = tmp.0.join(rel);
    fs::write(&full, b"initial").unwrap();
    fs::set_permissions(&full, fs::Permissions::from_mode(0o640)).unwrap();
    assert!(
        Command::new("/usr/bin/touch")
            .args(["-t", "202001020304.05"])
            .arg(&full)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new("/usr/bin/xattr")
            .args(["-w", "user.kestrel.meta", "kept"])
            .arg(&full)
            .status()
            .unwrap()
            .success()
    );
    let created = fs::metadata(&full).unwrap().created().unwrap();

    assert!(!atomic::replace(&dir, rel, b"WRONG!!", b"new").unwrap());
    assert!(!atomic::replace(&dir, rel, b"short", b"new").unwrap());
    assert_eq!(fs::read(&full).unwrap(), b"initial");

    assert!(atomic::replace(&dir, rel, b"initial", b"updated text").unwrap());
    assert_eq!(fs::read(&full).unwrap(), b"updated text");
    let meta = fs::metadata(&full).unwrap();
    assert_eq!(meta.mode() & 0o7777, 0o640);
    assert_eq!(meta.created().unwrap(), created);
    let xattr = Command::new("/usr/bin/xattr")
        .args(["-p", "user.kestrel.meta"])
        .arg(&full)
        .output()
        .unwrap();
    assert!(xattr.status.success());
    assert_eq!(String::from_utf8(xattr.stdout).unwrap().trim(), "kept");
    assert_eq!(
        dir.open_dir(Path::new("sub"))
            .unwrap()
            .entries()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn replace_recheck_and_cleanup() {
    let tmp = Temp::new();
    let dir = Dir::open(&tmp.0).unwrap();
    let rel = Path::new("note.md");
    let full = tmp.0.join(rel);

    fs::write(&full, b"abc").unwrap();
    let changed = super::replace_with(&dir, rel, b"abc", b"mine", || {
        fs::write(&full, b"external").unwrap();
    })
    .unwrap();
    assert!(!changed);
    assert_eq!(fs::read(&full).unwrap(), b"external");
    assert_eq!(dir.entries().unwrap().len(), 1);

    fs::write(&full, b"abc").unwrap();
    let swapped = super::replace_with(&dir, rel, b"abc", b"mine", || {
        let other = tmp.0.join("other");
        fs::write(&other, b"abc").unwrap();
        fs::rename(&other, &full).unwrap();
    })
    .unwrap();
    assert!(!swapped);
    assert_eq!(fs::read(&full).unwrap(), b"abc");
    assert_eq!(dir.entries().unwrap().len(), 1);

    fs::write(&full, b"abc").unwrap();
    let linked = super::replace_with(&dir, rel, b"abc", b"mine", || {
        fs::remove_file(&full).unwrap();
        symlink("target", &full).unwrap();
    })
    .unwrap();
    assert!(!linked);
    assert_eq!(dir.metadata(rel).unwrap().kind, Kind::Symlink);
    assert_eq!(dir.entries().unwrap().len(), 1);
    fs::remove_file(&full).unwrap();

    fs::write(&full, b"abc").unwrap();
    let removed = super::replace_with(&dir, rel, b"abc", b"mine", || {
        fs::remove_file(&full).unwrap();
    });
    assert!(matches!(
        removed,
        Err(Error::Sys(kestrel_sys::Error::Os { errno: 2, .. }))
    ));
    assert!(dir.entries().unwrap().is_empty());

    fs::write(&full, b"abc").unwrap();
    let to_dir = super::replace_with(&dir, rel, b"abc", b"mine", || {
        fs::remove_file(&full).unwrap();
        fs::create_dir(&full).unwrap();
    })
    .unwrap();
    assert!(!to_dir);
    assert_eq!(dir.metadata(rel).unwrap().kind, Kind::Dir);
    assert_eq!(dir.entries().unwrap().len(), 1);
}

#[test]
fn same_target_unit() {
    let before = super::Identity {
        ino: 10,
        len: 20,
        modified: (100, 50),
    };
    let base = Metadata {
        kind: Kind::File,
        len: 20,
        mode: 0o600,
        uid: 0,
        dev: 1,
        ino: 10,
        modified: (100, 50),
    };
    assert!(super::same_target(before, &base));
    assert!(!super::same_target(
        before,
        &Metadata {
            kind: Kind::Symlink,
            ..base
        }
    ));
    assert!(!super::same_target(before, &Metadata { ino: 11, ..base }));
    assert!(!super::same_target(before, &Metadata { len: 21, ..base }));
    assert!(!super::same_target(
        before,
        &Metadata {
            modified: (100, 51),
            ..base
        }
    ));
}
