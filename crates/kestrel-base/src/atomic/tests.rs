use crate::{Error, atomic, tests::Temp};
use kestrel_sys::fs::Dir;
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
};

#[test]
fn atomic_replace() {
    let tmp = Temp::new();
    let dir = Dir::open(&tmp.0).unwrap();
    dir.create_dir(Path::new("sub")).unwrap();
    let path = PathBuf::from("sub").join("한".repeat(85));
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
