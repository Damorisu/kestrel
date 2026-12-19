use crate::{
    Error,
    abi::*,
    fs::{Dir, Kind},
    random, time,
};
use std::{
    env, fs,
    io::{Read, Write},
    os::unix::fs::{MetadataExt, symlink},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

pub(super) struct Temp(pub(super) PathBuf);
impl Temp {
    pub(super) fn new(label: &str) -> Self {
        let p = env::temp_dir().join(format!("kestrel-sys-{}-{label}", std::process::id()));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    pub(super) fn dir(&self) -> Dir {
        Dir::open(&self.0).unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap()
    }
}
fn p(s: &str) -> &Path {
    Path::new(s)
}

#[test]
fn abi_probe() {
    let temp = Temp::new("abi");
    let mut src = String::from(
        "#include <poll.h>\n#include <spawn.h>\n#include <sys/wait.h>\n#include <signal.h>\n#include <stddef.h>\n#include <stdio.h>\n#include <time.h>\n#include <fcntl.h>\n#include <errno.h>\n#include <sys/stat.h>\n#include <dirent.h>\nint main(void){\n",
    );
    let checks = [
        ("POSIX_SPAWN_SETPGROUP", POSIX_SPAWN_SETPGROUP as i64),
        ("POSIX_SPAWN_SETSIGDEF", POSIX_SPAWN_SETSIGDEF as i64),
        ("POSIX_SPAWN_SETSIGMASK", POSIX_SPAWN_SETSIGMASK as i64),
        (
            "POSIX_SPAWN_CLOEXEC_DEFAULT",
            POSIX_SPAWN_CLOEXEC_DEFAULT as i64,
        ),
        ("F_DUPFD_CLOEXEC", F_DUPFD_CLOEXEC as i64),
        ("WNOHANG", WNOHANG as i64),
        ("SIGHUP", SIGHUP as i64),
        ("SIGINT", SIGINT as i64),
        ("SIGQUIT", SIGQUIT as i64),
        ("SIGKILL", SIGKILL as i64),
        ("SIGTERM", SIGTERM as i64),
        ("SIGSTOP", SIGSTOP as i64),
        ("SIGCHLD", SIGCHLD as i64),
        ("SIGUSR1", SIGUSR1 as i64),
        ("SIGUSR2", SIGUSR2 as i64),
        ("ECHILD", ECHILD as i64),
        ("sizeof(posix_spawnattr_t)", size_of::<Handle>() as i64),
        ("_Alignof(posix_spawnattr_t)", align_of::<Handle>() as i64),
        (
            "sizeof(posix_spawn_file_actions_t)",
            size_of::<Handle>() as i64,
        ),
        (
            "_Alignof(posix_spawn_file_actions_t)",
            align_of::<Handle>() as i64,
        ),
        ("sizeof(pid_t)", size_of::<i32>() as i64),
        ("_Alignof(pid_t)", align_of::<i32>() as i64),
        ("sizeof(sigset_t)", size_of::<u32>() as i64),
        ("_Alignof(sigset_t)", align_of::<u32>() as i64),
        ("SIGPIPE", 13),
        ("ENOENT", 2),
        ("F_DUPFD", 0),
        ("POLLIN", POLLIN as i64),
        ("POLLOUT", POLLOUT as i64),
        ("POLLERR", POLLERR as i64),
        ("POLLHUP", POLLHUP as i64),
        ("POLLNVAL", POLLNVAL as i64),
        ("SA_RESTART", SA_RESTART as i64),
        ("SA_NOCLDSTOP", SA_NOCLDSTOP as i64),
        ("F_SETFD", F_SETFD as i64),
        ("FD_CLOEXEC", FD_CLOEXEC as i64),
        ("EAGAIN", EAGAIN as i64),
        ("sizeof(struct pollfd)", size_of::<PollFd>() as i64),
        ("_Alignof(struct pollfd)", align_of::<PollFd>() as i64),
        (
            "offsetof(struct pollfd,fd)",
            std::mem::offset_of!(PollFd, fd) as i64,
        ),
        (
            "offsetof(struct pollfd,events)",
            std::mem::offset_of!(PollFd, events) as i64,
        ),
        (
            "offsetof(struct pollfd,revents)",
            std::mem::offset_of!(PollFd, revents) as i64,
        ),
        ("sizeof(struct sigaction)", size_of::<SigAction>() as i64),
        ("_Alignof(struct sigaction)", align_of::<SigAction>() as i64),
        (
            "offsetof(struct sigaction,sa_handler)",
            std::mem::offset_of!(SigAction, handler) as i64,
        ),
        (
            "offsetof(struct sigaction,sa_mask)",
            std::mem::offset_of!(SigAction, mask) as i64,
        ),
        (
            "offsetof(struct sigaction,sa_flags)",
            std::mem::offset_of!(SigAction, flags) as i64,
        ),
        ("sizeof(nfds_t)", size_of::<u32>() as i64),
        ("_Alignof(nfds_t)", align_of::<u32>() as i64),
        ("F_SETFL", F_SETFL as i64),
        ("sizeof(mode_t)", size_of::<u16>() as i64),
        ("sizeof(clockid_t)", size_of::<u32>() as i64),
        ("sizeof(time_t)", size_of::<i64>() as i64),
        ("O_RDONLY", O_RDONLY as i64),
        ("O_WRONLY", O_WRONLY as i64),
        ("O_RDWR", O_RDWR as i64),
        ("O_NONBLOCK", O_NONBLOCK as i64),
        ("O_CREAT", O_CREAT as i64),
        ("O_EXCL", O_EXCL as i64),
        ("O_DIRECTORY", O_DIRECTORY as i64),
        ("O_CLOEXEC", O_CLOEXEC as i64),
        ("O_NOFOLLOW_ANY", O_NOFOLLOW_ANY as i64),
        ("AT_FDCWD", AT_FDCWD as i64),
        ("AT_SYMLINK_NOFOLLOW", AT_SYMLINK_NOFOLLOW as i64),
        ("AT_REMOVEDIR", AT_REMOVEDIR as i64),
        ("EINTR", EINTR as i64),
        ("ENOTSUP", ENOTSUP as i64),
        ("RENAME_EXCL", RENAME_EXCL as i64),
        ("CLOCK_MONOTONIC_RAW", CLOCK_MONOTONIC_RAW as i64),
        ("S_IFMT", S_IFMT as i64),
        ("S_IFREG", S_IFREG as i64),
        ("S_IFDIR", S_IFDIR as i64),
        ("S_IFLNK", S_IFLNK as i64),
        ("DT_UNKNOWN", DT_UNKNOWN as i64),
        ("DT_DIR", DT_DIR as i64),
        ("DT_REG", DT_REG as i64),
        ("DT_LNK", DT_LNK as i64),
        ("sizeof(struct stat)", size_of::<Stat>() as i64),
        ("_Alignof(struct stat)", align_of::<Stat>() as i64),
        ("offsetof(struct stat,st_dev)", DEV as i64),
        ("offsetof(struct stat,st_mode)", MODE as i64),
        ("offsetof(struct stat,st_ino)", INO as i64),
        ("offsetof(struct stat,st_uid)", UID as i64),
        ("offsetof(struct stat,st_mtimespec)", MTIME as i64),
        ("offsetof(struct stat,st_size)", SIZE as i64),
        ("sizeof(struct tm)", size_of::<Tm>() as i64),
        ("_Alignof(struct tm)", align_of::<Tm>() as i64),
        ("offsetof(struct tm,tm_gmtoff)", GMTOFF as i64),
        ("sizeof(struct timespec)", size_of::<Timespec>() as i64),
        ("_Alignof(struct timespec)", align_of::<Timespec>() as i64),
        ("offsetof(struct timespec,tv_sec)", SEC as i64),
        ("offsetof(struct timespec,tv_nsec)", NSEC as i64),
        ("sizeof(struct dirent)", size_of::<Dirent>() as i64),
        ("_Alignof(struct dirent)", align_of::<Dirent>() as i64),
        ("offsetof(struct dirent,d_type)", TYPE as i64),
        ("offsetof(struct dirent,d_name)", NAME as i64),
        ("EEXIST", 17),
    ];
    for (expr, _) in checks {
        src.push_str(&format!("printf(\"%lld\\n\",(long long)({expr}));\n"))
    }
    src.push_str("return 0;}\n");
    fs::write(temp.0.join("probe.c"), src).unwrap();
    assert!(
        Command::new("xcrun")
            .current_dir(&temp.0)
            .env("TMPDIR", &temp.0)
            .args([
                "clang",
                "-arch",
                "arm64",
                "-mmacosx-version-min=14.2",
                "-Wall",
                "-Werror",
                "probe.c",
                "-o",
                "probe"
            ])
            .status()
            .unwrap()
            .success()
    );
    let output = Command::new(temp.0.join("probe")).output().unwrap();
    assert!(output.status.success());
    let result = String::from_utf8(output.stdout).unwrap();
    assert_eq!(result.lines().count(), checks.len());
    for ((expr, value), line) in checks.into_iter().zip(result.lines()) {
        assert_eq!(line.parse::<i64>().unwrap(), value, "{expr}")
    }
}
#[test]
fn paths() {
    let temp = Temp::new("paths");
    let d = temp.dir();
    assert!(matches!(Dir::open(p(".")), Err(Error::Invalid(_))));
    for s in [
        "",
        "/a",
        "a/",
        "a//b",
        ".",
        "..",
        "a/../b",
        "a\0b",
        &"a".repeat(256),
        &[255, 255, 255, 254, 1].map(|n| "a".repeat(n)).join("/"),
        &vec!["a"; 65].join("/"),
    ] {
        assert!(matches!(d.open_file(p(s)), Err(Error::Invalid(_))), "{s}");
    }
    for s in [
        "a".repeat(255),
        vec!["a"; 64].join("/"),
        vec!["a".repeat(255); 4].join("/"),
    ] {
        assert!(matches!(d.open_file(p(&s)), Err(Error::Os { .. })));
    }
}
#[test]
fn links() {
    let t = Temp::new("links");
    let root = t.0.join("root");
    fs::create_dir(&root).unwrap();
    let d = Dir::open(&root).unwrap();
    fs::write(t.0.join("file"), b"outside").unwrap();
    fs::create_dir(t.0.join("empty")).unwrap();
    symlink(&t.0, root.join("link")).unwrap();
    symlink(t.0.join("file"), root.join("final")).unwrap();
    d.create_file(p("local")).unwrap();
    for s in ["link/file", "final"] {
        assert!(d.open_file(p(s)).is_err());
        assert!(d.open_or_create(p(s)).is_err());
        assert!(d.create_file(p(s)).is_err());
    }
    for s in ["link/empty", "link"] {
        assert!(d.open_dir(p(s)).is_err());
        assert!(d.remove_dir(p(s)).is_err());
        assert!(d.create_dir(p(s)).is_err());
    }
    assert!(d.create_dir(p("link/new")).is_err());
    assert!(d.create_file(p("link/new")).is_err());
    assert!(d.open_or_create(p("link/new")).is_err());
    assert!(d.remove_file(p("link/file")).is_err());
    assert!(d.metadata(p("link/file")).is_err());
    for op in [Dir::rename, Dir::rename_new] {
        assert!(op(&d, p("link/file"), &d, p("moved")).is_err());
        assert!(op(&d, p("local"), &d, p("link/new")).is_err());
    }
    assert_eq!(d.metadata(p("final")).unwrap().kind, Kind::Symlink);
    assert!(matches!(
        d.rename_new(p("local"), &d, p("final")),
        Err(Error::Os { errno: 17, .. })
    ));
    assert_eq!(d.metadata(p("final")).unwrap().kind, Kind::Symlink);
    d.rename_new(p("final"), &d, p("moved")).unwrap();
    d.rename(p("moved"), &d, p("final")).unwrap();
    assert_eq!(d.metadata(p("final")).unwrap().kind, Kind::Symlink);
    d.remove_file(p("final")).unwrap();
    d.rename(p("local"), &d, p("link")).unwrap();
    assert_eq!(d.metadata(p("link")).unwrap().kind, Kind::File);
    assert_eq!(fs::read(t.0.join("file")).unwrap(), b"outside");
    assert!(t.0.join("empty").is_dir());
    assert!(!t.0.join("new").exists());
}

#[test]
fn entries_parallel() {
    let t = Temp::new("entries");
    let d = t.dir();
    d.create_dir(p("b")).unwrap();
    d.create_file(p("a")).unwrap();
    symlink("b", t.0.join("c")).unwrap();
    let expected = d.entries().unwrap();
    assert_eq!(
        expected
            .iter()
            .map(|e| (e.name.to_str().unwrap(), e.kind))
            .collect::<Vec<_>>(),
        [("a", Kind::File), ("b", Kind::Dir), ("c", Kind::Symlink)]
    );
    assert_eq!(expected, d.entries().unwrap());
    thread::scope(|s| {
        let a = s.spawn(|| d.entries().unwrap());
        let b = s.spawn(|| d.entries().unwrap());
        assert_eq!(expected, a.join().unwrap());
        assert_eq!(expected, b.join().unwrap());
    });
}
#[test]
fn swap_race() {
    let t = Temp::new("race");
    let root = t.0.join("root");
    fs::create_dir(&root).unwrap();
    let d = Dir::open(&root).unwrap();
    d.create_dir(p("live")).unwrap();
    let inside = d.open_dir(p("live")).unwrap();
    fs::write(root.join("live/data"), b"inside").unwrap();
    fs::write(t.0.join("data"), b"outside").unwrap();
    let live = root.join("live");
    let parked = root.join("parked");
    let link = root.join("link");
    symlink(&t.0, &link).unwrap();
    let end = time::monotonic_raw() + Duration::from_secs(10);
    let done = AtomicBool::new(false);
    thread::scope(|s| {
        let worker = s.spawn(|| {
            let mut count = 0;
            while !done.load(Ordering::Relaxed) && count < 5000 && time::monotonic_raw() < end {
                fs::rename(&live, &parked).unwrap();
                fs::rename(&link, &live).unwrap();
                thread::yield_now();
                fs::rename(&live, &link).unwrap();
                fs::rename(&parked, &live).unwrap();
                thread::yield_now();
                count += 1;
            }
            count
        });
        let mut attempts = 0;
        for _ in 0..5000 {
            if time::monotonic_raw() >= end {
                break;
            }
            if let Ok(mut file) = d.open_file(p("live/data")) {
                let mut buf = String::new();
                file.read_to_string(&mut buf).unwrap();
                assert_eq!(buf, "inside");
            }
            if d.create_file(p("live/new")).is_ok() {
                assert!(!t.0.join("new").exists());
                inside.remove_file(p("new")).unwrap();
            }
            attempts += 1;
        }
        done.store(true, Ordering::Relaxed);
        assert!(worker.join().unwrap() > 0);
        assert!(attempts >= 2000);
    });
    assert!(!t.0.join("new").exists());
}

fn child(test: &str, tz: &str) {
    let out = Command::new(env::current_exe().unwrap())
        .args(["--exact", test])
        .env("TZ", tz)
        .env("KESTREL_SYS_CHILD", test)
        .output()
        .unwrap();
    assert!(
        out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"),
        "{out:?}"
    );
}
unsafe extern "C" {
    safe fn umask(mask: u16) -> u16;
}
#[test]
fn modes() {
    if env::var("KESTREL_SYS_CHILD").as_deref() != Ok("tests::modes") {
        return child("tests::modes", "UTC");
    }
    umask(0o022);
    let t = Temp::new("modes");
    let d = t.dir();
    d.create_dir(p("sub")).unwrap();
    d.create_file(p("sub/a")).unwrap();
    d.open_or_create(p("sub/b")).unwrap();
    for (s, mode) in [("sub", 0o700), ("sub/a", 0o600), ("sub/b", 0o600)] {
        assert_eq!(fs::metadata(t.0.join(s)).unwrap().mode() & 0o7777, mode);
        assert_eq!(u32::from(d.metadata(p(s)).unwrap().mode), mode);
    }
}
#[test]
fn open_or_create_preserves_contents() {
    let t = Temp::new("reopen");
    let d = t.dir();
    d.open_or_create(p("file"))
        .unwrap()
        .write_all(b"abc")
        .unwrap();
    let mut file = d.open_or_create(p("file")).unwrap();
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes, b"abc");
    file.write_all(b"d").unwrap();
    assert_eq!(fs::read(t.0.join("file")).unwrap(), b"abcd");
}
#[test]
fn rename_policy() {
    let t = Temp::new("rename");
    let d = t.dir();
    let other = d.try_clone().unwrap();
    d.create_file(p("a"))
        .unwrap()
        .write_all(b"contents")
        .unwrap();
    other.create_file(p("b")).unwrap();
    assert_eq!(
        d.rename_new(p("a"), &other, p("b")),
        Err(Error::Os {
            call: "renameatx_np",
            errno: 17
        })
    );
    assert_eq!(other.metadata(p("b")).unwrap().len, 0);
    d.rename(p("a"), &other, p("b")).unwrap();
    assert_eq!(fs::read(t.0.join("b")).unwrap(), b"contents");
    assert!(!t.0.join("a").exists());
    d.sync().unwrap();
}
#[test]
fn entropy() {
    for n in [0, 1, 256, 257, 10000] {
        let mut buf = vec![0; n];
        random::fill(&mut buf).unwrap();
        if n == 10000 {
            let mut other = buf.clone();
            random::fill(&mut other).unwrap();
            assert_ne!(buf, other)
        }
    }
}
#[test]
fn zones() {
    if env::var("KESTREL_SYS_CHILD").as_deref() != Ok("tests::zones") {
        for tz in ["Asia/Seoul", "America/New_York"] {
            child("tests::zones", tz)
        }
        return;
    }
    let expected = if env::var("TZ").unwrap() == "Asia/Seoul" {
        [32400, 32400]
    } else {
        [-18000, -14400]
    };
    assert_eq!(
        [1704067200, 1719792000].map(|s| time::local_offset(s).unwrap()),
        expected
    );
}
#[test]
fn monotonic() {
    let mut before = time::monotonic_raw();
    for _ in 0..1000 {
        let now = time::monotonic_raw();
        assert!(now >= before);
        before = now
    }
}
#[test]
fn metadata_fields() {
    let t = Temp::new("metadata");
    let d = t.dir();
    d.create_dir(p("dir")).unwrap();
    assert!(matches!(d.open_file(p("dir")), Err(Error::Invalid(_))));
    assert!(
        Command::new("/usr/bin/mkfifo")
            .arg(t.0.join("fifo"))
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(d.metadata(p("fifo")).unwrap().kind, Kind::Other);
    assert!(matches!(d.open_file(p("fifo")), Err(Error::Invalid(_))));
    assert!(matches!(
        d.open_or_create(p("fifo")),
        Err(Error::Invalid(_))
    ));
    d.create_file(p("dir/file"))
        .unwrap()
        .write_all(b"abc")
        .unwrap();
    let m = d.metadata(p("dir/file")).unwrap();
    let sys = fs::metadata(t.0.join("dir/file")).unwrap();
    assert_eq!(
        (m.uid, m.dev, m.ino, m.len, m.modified),
        (
            sys.uid(),
            sys.dev() as i32,
            sys.ino(),
            sys.len(),
            (sys.mtime(), sys.mtime_nsec() as u32)
        )
    );
    d.remove_file(p("dir/file")).unwrap();
    d.remove_dir(p("dir")).unwrap();
}

#[test]
fn local_offset_overflow() {
    assert!(matches!(
        time::local_offset(i64::MAX),
        Err(Error::Os {
            call: "localtime_r",
            ..
        })
    ));
}

#[test]
fn invalid_zone_offset() {
    let test = "tests::invalid_zone_offset";
    if env::var("KESTREL_SYS_CHILD").as_deref() != Ok(test) {
        return child(test, "XXX-25");
    }
    assert!(matches!(time::local_offset(0), Err(Error::Invalid(_))));
}

#[test]
fn trusted_root_link() {
    let t = Temp::new("root-link");
    let root = t.0.join("root");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("file"), b"local").unwrap();
    symlink("file", root.join("link")).unwrap();
    let alias = t.0.join("alias");
    symlink(&root, &alias).unwrap();
    let d = Dir::open(&alias).unwrap();
    d.open_file(p("file")).unwrap();
    assert!(d.open_file(p("link")).is_err());
}

#[test]
fn os_error_display() {
    let error = Error::Os {
        call: "openat",
        errno: 2,
    };
    assert_eq!(error.to_string(), "openat: errno 2");
}
