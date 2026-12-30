use crate::{
    Error,
    abi::*,
    fs::{Dir, Kind, copy_metadata, ensure_private_dir},
    lineage::*,
    lock::LockFile,
    memory::pressure,
    peer::{identity, own_code},
    process::{Child, ExitStatus, Signal, Spawn, terminate},
    random, time,
    time::monotonic_raw,
};
use std::{
    env, fs,
    io::{Read, Write},
    os::{
        fd::AsFd,
        unix::{
            fs::{MetadataExt, PermissionsExt, symlink},
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

pub(super) const TIMEOUT: Duration = Duration::from_secs(5);
pub(super) struct Guard(pub(super) Child, Scope);
enum Scope {
    Group,
    Single,
}
impl Guard {
    pub(super) fn start(spawn: Spawn) -> Self {
        Self(spawn.spawn().unwrap(), Scope::Group)
    }
    fn single(spawn: Spawn) -> Self {
        Self(spawn.spawn().unwrap(), Scope::Single)
    }
    pub(super) fn finish(&mut self) -> ExitStatus {
        let start = monotonic_raw();
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                return status;
            }
            assert!(monotonic_raw() - start < TIMEOUT, "child timed out");
            thread::sleep(Duration::from_millis(5));
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        let timeout = match self.1 {
            Scope::Group => {
                let _ = self.0.signal_group(Signal::Kill);
                TIMEOUT
            }
            Scope::Single => Duration::from_secs(1),
        };
        let _ = self.0.signal(Signal::Kill);
        let start = monotonic_raw();
        while matches!(self.0.try_wait(), Ok(None)) && monotonic_raw() - start < timeout {
            thread::sleep(Duration::from_millis(5));
        }
    }
}
pub(super) struct Temp(pub(super) PathBuf);
impl Temp {
    pub(super) fn compile(&self, source: &str) -> PathBuf {
        let src = self.0.join("probe.c");
        let exe = self.0.join("probe");
        fs::write(&src, source).unwrap();
        let mut cc = Spawn::new(p("/usr/bin/xcrun")).unwrap();
        cc.env("TMPDIR".as_ref(), self.0.as_os_str()).unwrap();
        cc.args([
            "clang",
            "-arch",
            "arm64",
            "-mmacosx-version-min=14.2",
            "-Wall",
            "-Werror",
            "-o",
        ])
        .unwrap()
        .args([&exe, &src])
        .unwrap()
        .stderr(crate::process::Io::Inherit);
        assert_eq!(Guard::start(cc).finish(), ExitStatus::Exited(0));
        exe
    }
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
        "#include <copyfile.h>\n#include <sys/types.h>\n#include <sys/attr.h>\n#include <sys/vnode.h>\n#include <unistd.h>\n#include <sys/socket.h>\n#include <sys/un.h>\n#include <sys/sysctl.h>\n#include <sys/file.h>\n#include <mach/message.h>\n#include <poll.h>\n#include <spawn.h>\n#include <sys/wait.h>\n#include <signal.h>\n#include <stddef.h>\n#include <stdio.h>\n#include <time.h>\n#include <fcntl.h>\n#include <errno.h>\n#include <sys/stat.h>\n#include <libproc.h>\n#include <limits.h>\nint main(void){\nint (*program_fn)(int, void *, uint32_t) = proc_pidpath;\n(void)program_fn;\nint (*named_fn)(const char *, void *, size_t *, void *, size_t) = sysctlbyname;\n(void)named_fn;\nint (*fcopyfile_fn)(int, int, copyfile_state_t, copyfile_flags_t) = fcopyfile;\n(void)fcopyfile_fn;\nint (*bulk_fn)(int, void *, void *, size_t, uint64_t) = getattrlistbulk;\n(void)bulk_fn;\n",
    );
    let checks = [
        ("POSIX_SPAWN_SETPGROUP", POSIX_SPAWN_SETPGROUP as i64),
        ("POSIX_SPAWN_SETSID", POSIX_SPAWN_SETSID as i64),
        ("POSIX_SPAWN_SETSIGDEF", POSIX_SPAWN_SETSIGDEF as i64),
        ("POSIX_SPAWN_SETSIGMASK", POSIX_SPAWN_SETSIGMASK as i64),
        (
            "POSIX_SPAWN_CLOEXEC_DEFAULT",
            POSIX_SPAWN_CLOEXEC_DEFAULT as i64,
        ),
        ("F_DUPFD_CLOEXEC", F_DUPFD_CLOEXEC as i64),
        ("WNOHANG", WNOHANG as i64),
        ("WEXITED", WEXITED as i64),
        ("WNOWAIT", WNOWAIT as i64),
        ("P_PID", P_PID as i64),
        ("sizeof(idtype_t)", size_of::<u32>() as i64),
        ("sizeof(id_t)", size_of::<u32>() as i64),
        ("sizeof(siginfo_t)", size_of::<SigInfo>() as i64),
        ("_Alignof(siginfo_t)", align_of::<SigInfo>() as i64),
        ("offsetof(siginfo_t,si_pid)", SI_PID as i64),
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
        ("SIGTTOU", crate::terminal::SIGTTOU as i64),
        ("SIG_BLOCK", crate::terminal::SIG_BLOCK as i64),
        ("SIG_SETMASK", crate::terminal::SIG_SETMASK as i64),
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
        ("COPYFILE_METADATA", COPYFILE_METADATA as i64),
        ("sizeof(copyfile_flags_t)", size_of::<u32>() as i64),
        (
            "sizeof(copyfile_state_t)",
            size_of::<*mut std::ffi::c_void>() as i64,
        ),
        ("CLOCK_MONOTONIC_RAW", CLOCK_MONOTONIC_RAW as i64),
        ("S_IFMT", S_IFMT as i64),
        ("S_IFREG", S_IFREG as i64),
        ("S_IFDIR", S_IFDIR as i64),
        ("S_IFLNK", S_IFLNK as i64),
        ("ATTR_BIT_MAP_COUNT", ATTR_BIT_MAP_COUNT as i64),
        ("ATTR_CMN_NAME", ATTR_CMN_NAME as i64),
        ("ATTR_CMN_OBJTYPE", ATTR_CMN_OBJTYPE as i64),
        ("ATTR_CMN_ERROR", ATTR_CMN_ERROR as i64),
        ("ATTR_CMN_RETURNED_ATTRS", ATTR_CMN_RETURNED_ATTRS as i64),
        ("VREG", VREG as i64),
        ("VDIR", VDIR as i64),
        ("VLNK", VLNK as i64),
        ("sizeof(fsobj_type_t)", size_of::<u32>() as i64),
        ("sizeof(struct attrlist)", size_of::<AttrList>() as i64),
        ("_Alignof(struct attrlist)", align_of::<AttrList>() as i64),
        (
            "offsetof(struct attrlist,commonattr)",
            std::mem::offset_of!(AttrList, common) as i64,
        ),
        (
            "offsetof(struct attrlist,volattr)",
            std::mem::offset_of!(AttrList, others) as i64,
        ),
        ("sizeof(attribute_set_t)", 20),
        ("offsetof(attribute_set_t,commonattr)", 0),
        ("sizeof(attrreference_t)", 8),
        ("offsetof(attrreference_t,attr_length)", 4),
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
        ("sizeof(audit_token_t)", size_of::<AuditToken>() as i64),
        ("_Alignof(audit_token_t)", align_of::<AuditToken>() as i64),
        ("sizeof(socklen_t)", 4),
        ("sizeof(struct kinfo_proc)", size_of::<Kinfo>() as i64),
        ("_Alignof(struct kinfo_proc)", align_of::<Kinfo>() as i64),
        (
            "offsetof(struct kinfo_proc,kp_proc.p_starttime)",
            START_SEC as i64,
        ),
        (
            "offsetof(struct kinfo_proc,kp_proc.p_starttime.tv_usec)",
            START_USEC as i64,
        ),
        ("offsetof(struct kinfo_proc,kp_proc.p_pid)", PID as i64),
        ("offsetof(struct kinfo_proc,kp_eproc.e_ppid)", PPID as i64),
        (
            "offsetof(struct kinfo_proc,kp_eproc.e_ucred.cr_uid)",
            CRED_UID as i64,
        ),
        ("offsetof(struct kinfo_proc,kp_eproc.e_tdev)", TDEV as i64),
        ("sizeof(((struct kinfo_proc *)0)->kp_eproc.e_tdev)", 4),
        ("NODEV", NODEV as i64),
        ("PROC_PIDPATHINFO_MAXSIZE", PROGRAM_BYTES as i64),
        ("ARG_MAX", ARGUMENT_BYTES as i64),
        ("KERN_PROCARGS2", KERN_PROCARGS2 as i64),
        ("ELOOP", 62),
        ("ENOTDIR", 20),
        ("EEXIST", EEXIST as i64),
        ("EWOULDBLOCK", EWOULDBLOCK as i64),
        ("LOCK_EX", LOCK_EX as i64),
        ("LOCK_SH", LOCK_SH as i64),
        ("LOCK_NB", LOCK_NB as i64),
        ("SOL_LOCAL", SOL_LOCAL as i64),
        ("LOCAL_PEERPID", LOCAL_PEERPID as i64),
        ("LOCAL_PEERTOKEN", LOCAL_PEERTOKEN as i64),
        ("CTL_KERN", CTL_KERN as i64),
        ("KERN_PROC", KERN_PROC as i64),
        ("KERN_PROC_PID", KERN_PROC_PID as i64),
    ];
    for (expr, _) in checks {
        src.push_str(&format!("printf(\"%lld\\n\",(long long)({expr}));\n"))
    }
    src.push_str("return 0;}\n");
    let output = Command::new(temp.compile(&src)).output().unwrap();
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
        &[255, 255, 255, 254, 1].map(|n| "a".repeat(n)).join("/"),
        &vec!["a"; 65].join("/"),
    ] {
        assert!(matches!(d.open_file(p(s)), Err(Error::Invalid(_))), "{s}");
    }
    for s in [
        "a".repeat(256),
        vec!["a"; 64].join("/"),
        vec!["a".repeat(255); 4].join("/"),
    ] {
        assert!(matches!(d.open_file(p(&s)), Err(Error::Os { .. })));
    }
    let long = "가".repeat(255);
    d.create_file(p(&long)).unwrap();
    assert!(d.open_file(p(&long)).is_ok());
    assert!(d.entries().unwrap().iter().any(|e| *e.name == *long));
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
fn entries_keep_every_long_name() {
    let t = Temp::new("long-names");
    let d = t.dir();
    let mut expected: Vec<_> = (0..700)
        .map(|n| match n % 7 {
            0 => format!("{n:03}{}", "각".repeat(250)),
            _ => format!("{n:03} 짧은 이름"),
        })
        .collect();
    for name in &expected {
        d.create_file(p(name)).unwrap();
    }
    expected.sort_unstable();
    let listed = d.entries().unwrap().into_iter();
    let listed: Vec<_> = listed.map(|e| e.name.into_string().unwrap()).collect();
    for name in &expected {
        d.remove_file(p(name)).unwrap();
    }
    assert_eq!(listed, expected);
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

#[test]
fn peer_pair() {
    let (a, b) = UnixStream::pair().unwrap();
    let me = identity(a.as_fd()).unwrap();
    assert_eq!(me.uid, crate::fs::geteuid());
    assert!(me.is_same_user());
    assert_eq!(me.pid, std::process::id() as i32);
    assert_eq!(identity(b.as_fd()).unwrap(), me);
    assert_eq!(me.code().unwrap(), own_code().unwrap());
}

#[test]
fn peer_child() {
    let temp = Temp::new("peer");
    let path = temp.0.join("s");
    let listener = UnixListener::bind(&path).unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut spawn = Spawn::new(p("/usr/bin/nc")).unwrap();
    spawn
        .args(["-w", "1", "-U"])
        .unwrap()
        .arg(path.as_os_str())
        .unwrap();
    let mut child = Guard::single(spawn);
    let pid = child.0.pid();
    let start = Instant::now();
    let stream = loop {
        match listener.accept() {
            Ok((sock, _)) => break sock,
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    && start.elapsed() < Duration::from_secs(4) =>
            {
                if let Some(status) = child.0.try_wait().unwrap() {
                    panic!("connect: {status:?}")
                }
                thread::sleep(Duration::from_millis(5));
            }
            Err(e) => {
                let _ = child.0.signal(Signal::Kill);
                child.finish();
                panic!("{e}")
            }
        }
    };
    let peer = identity(stream.as_fd());
    let code = peer.as_ref().map(|peer| peer.code().unwrap());
    drop(stream);
    child.finish();
    assert_ne!(code.unwrap().hash, own_code().unwrap().hash);
    assert_eq!(peer.unwrap().pid, pid);
}

#[test]
fn private_directory() {
    let temp = Temp::new("private");
    let dir = temp.dir();
    let rel = p("socket");
    ensure_private_dir(&dir, rel).unwrap();
    let original = dir.metadata(rel).unwrap();
    assert_eq!(original.mode, 0o700);
    assert_eq!(original.uid, crate::fs::geteuid());
    ensure_private_dir(&dir, rel).unwrap();
    assert_eq!(dir.metadata(rel).unwrap().ino, original.ino);
    fs::set_permissions(temp.0.join(rel), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(
        ensure_private_dir(&dir, rel),
        Err(Error::Invalid(_))
    ));
    symlink(rel, temp.0.join("link")).unwrap();
    dir.create_file(p("file")).unwrap();
    for (name, expected) in [("link", 62), ("file", 20)] {
        assert!(
            matches!(ensure_private_dir(&dir,p(name)),Err(Error::Os{call:"openat",errno}) if errno==expected)
        );
    }
}

#[test]
fn lock_contention() {
    let test = "tests::lock_contention";
    if env::var("KESTREL_SYS_CHILD").as_deref() != Ok(test) {
        let mut spawn = Spawn::new(&env::current_exe().unwrap()).unwrap();
        spawn.args(["--exact", test]).unwrap();
        spawn
            .env("KESTREL_SYS_CHILD".as_ref(), test.as_ref())
            .unwrap();
        spawn.stderr(crate::process::Io::Inherit);
        assert_eq!(Guard::single(spawn).finish(), ExitStatus::Exited(0));
        return;
    }
    let temp = Temp::new("lock");
    let dir = temp.dir();
    let rel = p("lock");
    let first = LockFile::try_exclusive(&dir, rel).unwrap().unwrap();
    assert!(LockFile::try_exclusive(&dir, rel).unwrap().is_none());
    assert!(LockFile::try_shared(&dir, rel).unwrap().is_none());
    drop(first);
    assert!(LockFile::try_exclusive(&dir, rel).unwrap().is_some());
    let shared = LockFile::try_shared(&dir, rel).unwrap().unwrap();
    assert!(LockFile::try_shared(&dir, rel).unwrap().is_some());
    assert!(LockFile::try_exclusive(&dir, rel).unwrap().is_none());
    drop(shared);
    LockFile::exclusive(&dir, rel).unwrap();
}

#[test]
fn lock_child() {
    let temp = Temp::new("lock-child");
    let exe = temp.compile(
        r#"#include <unistd.h>
#include <sys/stat.h>
int main(void){
struct stat lock, file;
if(stat("lock",&lock)) return 2;
int limit=getdtablesize();
if(limit<=0) return 3;
for(int i=0;i<limit;i++){
if(!fstat(i,&file) && file.st_dev==lock.st_dev && file.st_ino==lock.st_ino) return 1;
}
return 0;
}
"#,
    );
    let _held = LockFile::exclusive(&temp.dir(), p("lock")).unwrap();
    let mut spawn = Spawn::new(&exe).unwrap();
    spawn.cwd(&temp.0).unwrap();
    assert_eq!(Guard::single(spawn).finish(), ExitStatus::Exited(0));
}

#[test]
fn real_lineage() {
    let pid = std::process::id() as i32;
    let tree = ancestors(pid, 256).unwrap();
    assert_eq!(tree.end, End::Root);
    assert_eq!(tree.chain[0].pid, pid);
    assert_eq!(tree.chain.last().unwrap().pid, 1);
    assert_eq!(
        ancestors(i32::MAX, 256).unwrap().end,
        End::Broken(Reason::NotFound)
    );
    for depth in [0, 257] {
        assert!(matches!(
            ancestors_with(pid, depth, |_| panic!()),
            Err(Error::Invalid(_))
        ))
    }
}

#[test]
fn synthetic_lineage() {
    use Reason::*;
    let child = ProcInfo {
        pid: 3,
        ppid: 2,
        uid: 0,
        start: (5, 1),
        terminal: false,
    };
    let parent = ProcInfo {
        pid: 2,
        ppid: 1,
        uid: 0,
        start: (5, 1),
        terminal: false,
    };
    let check = |depth, mut rows: std::vec::IntoIter<ProcInfo>, reason| {
        let tree = ancestors_with(3, depth, |pid| {
            let row = rows.next().ok_or(Error::Invalid("query"))?;
            assert_eq!(row.pid, pid);
            Ok(Some(row))
        })
        .unwrap();
        assert_eq!(tree.end, End::Broken(reason));
        assert_eq!(rows.len(), 0);
    };
    for changed in [
        ProcInfo { ppid: 1, ..child },
        ProcInfo {
            start: (5, 2),
            ..child
        },
    ] {
        check(3, vec![child, parent, changed].into_iter(), Changed);
    }
    check(
        3,
        vec![
            child,
            ProcInfo {
                start: (5, 2),
                ..parent
            },
            child,
        ]
        .into_iter(),
        StartOrder,
    );
    check(
        3,
        vec![child, ProcInfo { ppid: 3, ..parent }, child].into_iter(),
        Cycle,
    );
    check(1, vec![child].into_iter(), TooDeep);
    check(3, vec![child].into_iter(), QueryFailed);
}

#[test]
fn lineage_at_depth_limit() {
    let tree = ancestors_with(256, 256, |pid| {
        Ok(Some(ProcInfo {
            pid,
            ppid: pid - 1,
            uid: 0,
            start: (1, pid),
            terminal: false,
        }))
    })
    .unwrap();
    assert_eq!(tree.end, End::Root);
    assert_eq!(tree.chain.len(), 256);
    assert_eq!(tree.chain.last().unwrap().pid, 1);
    assert_eq!(
        ancestors_with(1, 1, |_| Ok(Some(tree.chain[0])))
            .unwrap()
            .end,
        End::Broken(Reason::Changed)
    );
}

#[test]
fn peer_requires_socket() {
    let (reader, _) = std::io::pipe().unwrap();
    assert!(matches!(
        identity(reader.as_fd()),
        Err(Error::Os {
            call: "getpeereid",
            ..
        })
    ));
}

#[test]
fn peer_after_transfer() {
    let (local, remote) = UnixStream::pair().unwrap();
    let original = identity(local.as_fd()).unwrap();
    let mut spawn = Spawn::new(p("/bin/cat")).unwrap();
    spawn.stdin(crate::process::Io::Fd(remote.into()));
    let mut child = Guard::single(spawn);
    assert_eq!(child.0.try_wait().unwrap(), None);
    assert_ne!(child.0.pid(), original.pid);
    assert_eq!(identity(local.as_fd()).unwrap(), original);
    drop(local);
    assert_eq!(child.finish(), ExitStatus::Exited(0));
}

#[test]
fn open_writable_and_copy_metadata() {
    let temp = Temp::new("writable-meta");
    let dir = temp.dir();
    let src_path = temp.0.join("src");
    let dst_path = temp.0.join("dst");
    fs::write(&src_path, b"hello").unwrap();
    fs::set_permissions(&src_path, fs::Permissions::from_mode(0o640)).unwrap();
    assert!(
        Command::new("/usr/bin/touch")
            .args(["-t", "202001020304.05"])
            .arg(&src_path)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new("/usr/bin/xattr")
            .args(["-w", "user.kestrel.tag", "green"])
            .arg(&src_path)
            .status()
            .unwrap()
            .success()
    );
    let created_before = fs::metadata(&src_path).unwrap().created().unwrap();
    let mut from = dir.open_writable(p("src")).unwrap();
    let mut contents = Vec::new();
    from.read_to_end(&mut contents).unwrap();
    assert_eq!(contents, b"hello");
    let to = dir.create_file(p("dst")).unwrap();
    copy_metadata(&from, &to).unwrap();
    drop(to);
    drop(from);
    let dst_meta = fs::metadata(&dst_path).unwrap();
    assert_eq!(dst_meta.mode() & 0o7777, 0o640);
    assert_eq!(dst_meta.created().unwrap(), created_before);
    let xattr_out = Command::new("/usr/bin/xattr")
        .args(["-p", "user.kestrel.tag"])
        .arg(&dst_path)
        .output()
        .unwrap();
    assert!(xattr_out.status.success());
    assert_eq!(String::from_utf8(xattr_out.stdout).unwrap().trim(), "green");

    assert!(matches!(
        dir.open_writable(p("missing")),
        Err(Error::Os {
            call: "openat",
            errno: 2
        })
    ));
    dir.create_dir(p("sub")).unwrap();
    assert!(dir.open_writable(p("sub")).is_err());
    symlink("src", temp.0.join("link")).unwrap();
    assert!(dir.open_writable(p("link")).is_err());
    fs::set_permissions(&src_path, fs::Permissions::from_mode(0o444)).unwrap();
    assert!(matches!(
        dir.open_writable(p("src")),
        Err(Error::Os {
            call: "openat",
            errno: 13
        })
    ));
    fs::set_permissions(&src_path, fs::Permissions::from_mode(0o640)).unwrap();
}

#[test]
fn a_program_signed_for_the_hardened_runtime_is_told_apart() {
    let test = "tests::a_program_signed_for_the_hardened_runtime_is_told_apart";
    if env::var("KESTREL_SYS_CHILD").as_deref() == Ok(test) {
        let mut stream = UnixStream::connect(env::var_os("KESTREL_SYS_SOCKET").unwrap()).unwrap();
        stream.read_to_end(&mut Vec::new()).unwrap();
        return;
    }
    let temp = Temp::new("hardened");
    let (exe, socket) = (temp.0.join("probe"), temp.0.join("s"));
    fs::copy(env::current_exe().unwrap(), &exe).unwrap();
    let signed = Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-", "--options", "runtime"])
        .arg(&exe)
        .output();
    assert!(signed.unwrap().status.success());
    let listener = UnixListener::bind(&socket).unwrap();
    let mut spawn = Spawn::new(&exe).unwrap();
    spawn.args(["--exact", test]).unwrap();
    for (key, value) in [
        ("KESTREL_SYS_CHILD", test.as_ref()),
        ("KESTREL_SYS_SOCKET", socket.as_os_str()),
    ] {
        spawn.env(key.as_ref(), value).unwrap();
    }
    let mut child = Guard::single(spawn);
    let (stream, _) = listener.accept().unwrap();
    let code = identity(stream.as_fd()).unwrap().code().unwrap();
    drop(stream);
    assert_eq!(child.finish(), ExitStatus::Exited(0));
    let own = own_code().unwrap();
    assert!(code.hardened && !own.hardened);
    assert_ne!(code.hash, own.hash);
}

#[test]
fn a_running_program_tells_its_path_arguments_and_terminal() {
    let mut spawn = Spawn::new(p("/bin/sleep")).unwrap();
    spawn.args(["5"]).unwrap().new_session();
    let child = Guard::start(spawn);
    let pid = child.0.pid();
    assert_eq!(program(pid).unwrap(), p("/bin/sleep"));
    assert_eq!(arguments(pid, 9).unwrap(), ["/bin/sleep", "5"]);
    assert_eq!(arguments(pid, 1).unwrap(), ["/bin/sleep"]);
    let info = proc_info(pid).unwrap().unwrap();
    assert_eq!((info.terminal, info.uid), (false, crate::fs::geteuid()));
    child.0.signal_group(Signal::Kill).unwrap();
    assert_eq!(program(1).unwrap(), p("/sbin/launchd"));
    assert!(matches!(program(i32::MAX), Err(Error::Os { .. })));
    assert!(matches!(arguments(1, 1), Err(Error::Os { .. })));
}

#[test]
fn only_other_programs_can_be_asked_to_end() {
    for pid in [i32::MIN, -1, 0, 1] {
        assert!(matches!(terminate(pid), Err(Error::Invalid(_))));
    }
    let mut spawn = Spawn::new(p("/bin/sleep")).unwrap();
    spawn.args(["5"]).unwrap();
    let mut child = Guard::single(spawn);
    terminate(child.0.pid()).unwrap();
    assert_eq!(child.finish(), ExitStatus::Signaled(15));
}

#[test]
fn macos_tells_how_tight_memory_is() {
    pressure().unwrap();
}
