use super::{MAX, generate};
use crate::{fuzz, rng::Rng, tests::Temp};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

#[test]
fn deterministic_inputs() {
    let mut a = Rng::from_seed(1);
    let mut b = Rng::from_seed(1);
    let seeds: &[&[u8]] = &[b"", b"abc", &[7; MAX]];
    for _ in 0..1000 {
        let data = generate(&mut a, seeds);
        assert!(data.len() <= MAX);
        assert_eq!(data, generate(&mut b, seeds));
    }
}

#[test]
fn harness_child() {
    let Ok(mode) = std::env::var("KESTREL_CHECK_MODE") else {
        assert!(fuzz::run("../bad", &[], |_| Ok(())).is_err());
        assert!(fuzz::run("probe", &[&[0; 4097]], |_| Ok(())).is_err());
        return;
    };
    let calls = AtomicUsize::new(0);
    let result = fuzz::run("probe", &[b"abcd", b""], |bytes| {
        let n = calls.fetch_add(1, Ordering::Relaxed);
        assert!(bytes.len() <= 4096);
        match mode.as_str() {
            "hang" => loop {
                thread::park()
            },
            "panic" => assert!(!bytes.windows(2).any(|w| w == [0xab, 0xcd]), "found"),
            "replay" => assert!(bytes.windows(2).any(|w| w == [0xab, 0xcd])),
            "error" if n == 99 => return Err("stop".into()),
            _ => {}
        }
        Ok(())
    });
    if mode == "replay" {
        assert_eq!(result.unwrap().cases, 1);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    } else {
        let failure = result.unwrap_err();
        assert_eq!(failure.seed, 1);
        assert_eq!(failure.case + 1, calls.load(Ordering::Relaxed) as u64);
        assert_eq!(
            failure.message,
            if mode == "panic" { "found" } else { "stop" }
        );
        assert!(failure.path.is_file());
    }
}

fn probe(tmp: &Temp, mode: &str, replay: Option<&Path>) -> PathBuf {
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .args(["--exact", "fuzz::tests::harness_child"])
        .env("KESTREL_CHECK_MODE", mode)
        .env("KESTREL_FUZZ_DIR", &tmp.0)
        .env("KESTREL_FUZZ_SEED", "1")
        .env("KESTREL_FUZZ_SECONDS", "10")
        .env_remove("KESTREL_FUZZ_REPLAY");
    if let Some(path) = replay {
        child.env("KESTREL_FUZZ_REPLAY", path);
    }
    let output = child.output().unwrap();
    assert_eq!(
        output.status.code(),
        Some(if mode == "hang" { 101 } else { 0 }),
        "{output:?}"
    );
    if let Some(path) = replay {
        return path.into();
    }
    let files: Vec<_> = fs::read_dir(tmp.0.join("probe"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1);
    let file = files[0].clone();
    if mode == "hang" {
        assert!(String::from_utf8_lossy(&output.stderr).contains(file.to_str().unwrap()));
    }
    file
}

#[test]
fn panic_replay() {
    let tmp = Temp::new();
    let file = probe(&tmp, "panic", None);
    assert!(
        fs::read(&file)
            .unwrap()
            .windows(2)
            .any(|w| w == [0xab, 0xcd])
    );
    let other = Temp::new();
    probe(&other, "replay", Some(&file));
    assert!(fs::read_dir(&other.0).unwrap().next().is_none());
}

#[test]
fn first_error() {
    let tmp = Temp::new();
    assert!(probe(&tmp, "error", None).ends_with("1-99.bin"));
}

#[test]
fn watchdog() {
    let tmp = Temp::new();
    assert!(probe(&tmp, "hang", None).ends_with("1-0-timeout.bin"));
}

#[test]
fn replay_bounds() {
    let tmp = Temp::new();
    let path = tmp.0.join("input");
    fs::write(&path, [1; MAX]).unwrap();
    assert_eq!(super::replay(&path).unwrap(), vec![1; MAX]);
    fs::write(&path, [1; MAX + 1]).unwrap();
    assert!(matches!(
        super::replay(&path),
        Err(crate::Error::Limit("replay"))
    ));
}

#[test]
fn environment() {
    let tmp = Temp::new();
    let path = tmp.0.join("input");
    fs::write(&path, [0xab, 0xcd]).unwrap();
    for (seconds, seed, valid) in [
        ("1", "0", true),
        ("86400", "18446744073709551615", true),
        ("0", "1", false),
        ("86401", "1", false),
        ("1", "18446744073709551616", false),
    ] {
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "fuzz::tests::harness_child"])
            .env("KESTREL_CHECK_MODE", "replay")
            .env("KESTREL_FUZZ_SECONDS", seconds)
            .env("KESTREL_FUZZ_SEED", seed)
            .env("KESTREL_FUZZ_DIR", &tmp.0)
            .env("KESTREL_FUZZ_REPLAY", &path)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(if valid { 0 } else { 101 }));
        let log = String::from_utf8_lossy(&output.stderr);
        if valid {
            assert!(log.contains("fuzz probe: 1 cases in "));
            assert!(log.contains(&format!("s, seed {seed}\n")));
        }
    }
}

#[test]
fn default_directory() {
    let tmp = Temp::new();
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "fuzz::tests::harness_child"])
        .env("TMPDIR", &tmp.0)
        .env("KESTREL_CHECK_MODE", "error")
        .env("KESTREL_FUZZ_SEED", "1")
        .env_remove("KESTREL_FUZZ_DIR")
        .env_remove("KESTREL_FUZZ_SECONDS")
        .env_remove("KESTREL_FUZZ_REPLAY")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(tmp.0.join("kestrel-fuzz/probe/1-99.bin").is_file());
}

#[test]
fn mutation_vectors() {
    assert_eq!(
        generate(&mut Rng::from_seed(22), &[b"abcd", b"xyz"]),
        [101, 98, 99, 100]
    );
    assert_eq!(
        generate(&mut Rng::from_seed(659), &[b"abcd", b"xyz"]),
        [97, 98, 99, 91]
    );
    assert_eq!(
        generate(&mut Rng::from_seed(10), &[b"abcd", b"xyz"]),
        [97, 76, 98, 99, 100]
    );
    assert_eq!(
        generate(&mut Rng::from_seed(946), &[b"abcd", b"xyz"]),
        [97, 100]
    );
    assert_eq!(
        generate(&mut Rng::from_seed(59), &[b"abcd", b"xyz"]),
        [97, 98, 99, 100, 98, 99, 100]
    );
    assert_eq!(
        generate(&mut Rng::from_seed(313), &[b"abcd", b"xyz"]),
        [97, 98, 99, 100, 120, 121, 122]
    );
}
