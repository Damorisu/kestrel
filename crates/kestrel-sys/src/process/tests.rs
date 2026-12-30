use super::*;
use crate::tests::{Guard, TIMEOUT, Temp};
use ExitStatus::{Exited, Signaled};
use std::{
    fs::File,
    io::{Read, Write},
    os::{fd::FromRawFd, unix::net::UnixStream},
};

impl Guard {
    fn output(mut self) -> String {
        assert_eq!(self.finish(), Exited(0));
        let mut out = String::new();
        let reader = self.0.stdout.take().unwrap();
        let rc = unsafe { native::fcntl(reader.as_raw_fd(), 4, O_NONBLOCK) };
        assert_eq!(rc, 0);
        reader.take(4096).read_to_string(&mut out).unwrap();
        out
    }
}
fn program(path: &str) -> Spawn {
    Spawn::new(Path::new(path)).unwrap()
}
fn null() -> OwnedFd {
    File::open("/dev/null").unwrap().into()
}

#[test]
fn exit_status() {
    for (raw, status) in [
        (0, Exited(0)),
        (0xff00, Exited(255)),
        (9, Signaled(9)),
        (139, Signaled(11)),
    ] {
        assert_eq!(ExitStatus::decode(raw), Some(status));
    }
    assert_eq!(ExitStatus::decode(0x117f), None);
    assert_eq!(ExitStatus::decode(0x137f), None);
}
#[test]
fn explicit_environment() {
    for expected in ["", "A=1\n"] {
        let mut s = program("/usr/bin/env");
        if !expected.is_empty() {
            s.env("A".as_ref(), "1".as_ref()).unwrap();
        }
        s.stdout(Io::Pipe);
        assert_eq!(Guard::start(s).output(), expected);
    }
}
#[test]
fn pipe_defaults() {
    let mut s = program("/usr/bin/yes");
    s.stdout(Io::Pipe);
    let mut child = Guard::start(s);
    drop(child.0.stdout.take());
    assert_eq!(child.finish(), Signaled(13));
}
#[test]
fn invalid_inputs() {
    for name in ["", "true", "/bin/\0true"] {
        assert!(matches!(
            Spawn::new(Path::new(name)),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            program("/bin/echo").cwd(Path::new(name)),
            Err(Error::Invalid(_))
        ));
    }
    let mut s = program("/bin/echo");
    assert!(matches!(s.arg("a\0".as_ref()), Err(Error::Invalid(_))));
    assert!(matches!(s.args(["a", "\0"]), Err(Error::Invalid(_))));
    assert!(s.args.is_empty());
    s.env("A".as_ref(), "".as_ref()).unwrap();
    for (k, v) in [("", ""), ("A", "2"), ("A=", ""), ("B\0", ""), ("B", "\0")] {
        assert!(matches!(
            s.env(k.as_ref(), v.as_ref()),
            Err(Error::Invalid(_))
        ));
    }
    s.keep_fd(null(), 3).unwrap().keep_fd(null(), 63).unwrap();
    for target in [-1, 2, 3, 63, 64] {
        assert!(matches!(s.keep_fd(null(), target), Err(Error::Invalid(_))));
    }
    let mut missing = program("/dev/null/kestrel");
    missing.stdout(Io::Pipe);
    assert!(matches!(
        missing.spawn(),
        Err(Error::Os {
            call: "posix_spawn",
            ..
        })
    ));
    assert!(matches!(
        program("/kestrel-no-such-program").spawn(),
        Err(Error::Os {
            call: "posix_spawn",
            errno: 2
        })
    ));
}
#[test]
fn limits() {
    let mut s = program("/bin/echo");
    s.args(std::iter::repeat_n("", 4096)).unwrap();
    assert!(matches!(s.arg("".as_ref()), Err(Error::Limit(_))));
    for n in 0..256 {
        s.env(n.to_string().as_ref(), "".as_ref()).unwrap();
    }
    assert!(matches!(
        s.env("X".as_ref(), "".as_ref()),
        Err(Error::Limit(_))
    ));
    let mut s = program("/bin/echo");
    s.arg("a".repeat(512 * 1024 - 3).as_ref()).unwrap();
    s.env("A".as_ref(), "1".as_ref()).unwrap();
    assert!(matches!(s.arg("a".as_ref()), Err(Error::Limit(_))));
    assert!(matches!(
        s.env("B".as_ref(), "".as_ref()),
        Err(Error::Limit(_))
    ));
}
#[test]
fn signal_running_child() {
    let mut s = program("/bin/sleep");
    s.arg("10".as_ref()).unwrap();
    let mut child = Guard::start(s);
    assert!(child.0.pid() > 0);
    assert_eq!(child.0.try_wait().unwrap(), None);
    child.0.signal(Signal::Kill).unwrap();
    assert_eq!(child.finish(), Signaled(9));
}
#[test]
fn reaped_signals() {
    let mut child = Guard::start(program("/usr/bin/true"));
    assert_eq!(child.finish(), Exited(0));
    assert_eq!(child.0.wait().unwrap(), Exited(0));
    assert!(matches!(
        child.0.signal(Signal::Term),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        child.0.signal_group(Signal::Term),
        Err(Error::Invalid(_))
    ));
}
#[test]
fn streams_and_cwd() {
    let mut s = program("/bin/cat");
    s.stdin(Io::Pipe).stdout(Io::Pipe).stderr(Io::Inherit);
    let mut child = Guard::start(s);
    child.0.stdin.take().unwrap().write_all(b"ok").unwrap();
    assert_eq!(child.output(), "ok");
    let mut s = program("/bin/pwd");
    s.cwd(Path::new("/")).unwrap().stdout(Io::Pipe);
    assert_eq!(Guard::start(s).output(), "/\n");
}
fn probe(label: &str, body: &str) -> (Temp, Spawn) {
    let temp = Temp::new(label);
    let exe = temp.compile(&format!(
        "#include <unistd.h>\n#include <fcntl.h>\n#include <signal.h>\nint main(int argc,char **argv){{{body}}}\n"
    ));
    (temp, Spawn::new(&exe).unwrap())
}
#[test]
fn own_group() {
    let (_temp, s) = probe("pgid", "return getpid()!=getpgrp();");
    assert_eq!(Guard::start(s).finish(), Exited(0));
}

#[test]
fn terminate_group() {
    let (_temp, mut s) = probe(
        "group",
        r#"
 alarm(10);
 pid_t p=fork();
 if(p<0)return 2;
 if(!p){
   alarm(10);
   if(write(3,"x",1)!=1)return 3;
 }else close(3);
 for(;;)pause();
 "#,
    );
    let (mut peer, fd) = UnixStream::pair().unwrap();
    peer.set_read_timeout(Some(TIMEOUT)).unwrap();
    s.keep_fd(fd.into(), 3).unwrap();
    let mut child = Guard::start(s);
    let mut byte = [0];
    peer.read_exact(&mut byte).unwrap();
    assert_eq!(byte, [b'x']);
    assert_eq!(child.0.try_wait().unwrap(), None);
    child.0.signal_group(Signal::Term).unwrap();
    assert_eq!(peer.read(&mut byte).unwrap(), 0);
    assert_eq!(child.finish(), Signaled(15));
}

#[test]
fn what_a_child_leaves_behind_can_still_be_ended() {
    let (_temp, mut s) = probe(
        "left",
        r#"
 pid_t p=fork();
 if(p<0)return 2;
 if(!p){
   alarm(10);
   signal(SIGTERM,SIG_IGN);
   if(write(3,"x",1)!=1)return 3;
   for(;;)pause();
 }
 char byte;
 return read(4,&byte,1)==1?7:4;
 "#,
    );
    let pairs = [(); 2].map(|()| UnixStream::pair().unwrap());
    let [(mut peer, told), (mut hand, go)] = pairs;
    peer.set_read_timeout(Some(TIMEOUT)).unwrap();
    s.keep_fd(told.into(), 3).unwrap();
    s.keep_fd(go.into(), 4).unwrap();
    let mut child = Guard::start(s);
    let mut byte = [0];
    peer.read_exact(&mut byte).unwrap();
    assert!(!child.0.has_ended().unwrap() && child.0.has_company());
    hand.write_all(b"x").unwrap();
    let since = std::time::Instant::now();
    while !child.0.has_ended().unwrap() {
        assert!(since.elapsed() < TIMEOUT);
        std::thread::yield_now();
    }
    child.0.signal_group(Signal::Term).unwrap();
    assert!(child.0.has_company());
    child.0.signal_group(Signal::Kill).unwrap();
    assert_eq!(peer.read(&mut byte).unwrap(), 0);
    while child.0.has_company() {
        assert!(since.elapsed() < TIMEOUT);
        std::thread::yield_now();
    }
    assert!(child.0.has_ended().unwrap());
    assert_eq!(child.finish(), Exited(7));
    assert!(child.0.has_ended().unwrap() && !child.0.has_company());
}

#[test]
fn only_requested_fds() {
    let (_temp, mut s) = probe(
        "inherit",
        r#"
 for(int i=0;i<getdtablesize();i++){
   if((fcntl(i,F_GETFD)>=0)!=(i<3||i==63))return 1;
 }
 return 0;
 "#,
    );
    let source = null();
    let raw = unsafe { native::fcntl(source.as_raw_fd(), 0, 64i32) };
    assert!(raw >= 64);
    let _open = unsafe { OwnedFd::from_raw_fd(raw) };
    s.keep_fd(source, 63).unwrap().stdin(Io::Fd(null()));
    assert_eq!(Guard::start(s).finish(), Exited(0));
}

#[test]
fn swap_fds() {
    if std::env::var_os("SWAP_PROBE").is_some() {
        let a = null();
        let b = File::open("/dev/zero").unwrap();
        assert_eq!((a.as_raw_fd(), b.as_raw_fd()), (3, 4));
        let (_temp, mut s) = probe(
            "swap",
            r#"
 char c=1;
 return read(5,&c,1)!=0 || read(3,&c,1)!=1 || c!=0 || read(4,&c,1)!=0;
 "#,
        );

        let same = null();
        let target = same.as_raw_fd();
        assert_eq!(target, 5);
        s.keep_fd(same, target).unwrap();
        s.keep_fd(a, 4).unwrap().keep_fd(b.into(), 3).unwrap();
        assert_eq!(Guard::start(s).finish(), Exited(0));
        return;
    }
    let mut s = Spawn::new(&std::env::current_exe().unwrap()).unwrap();
    s.env("SWAP_PROBE".as_ref(), "1".as_ref()).unwrap();
    s.args(["--exact", "process::tests::swap_fds", "--nocapture"])
        .unwrap()
        .stderr(Io::Inherit);
    assert_eq!(Guard::start(s).finish(), Exited(0));
}

#[test]
fn descriptors_close_in_parent() {
    for target in [2, 63] {
        let (mut peer, fd) = UnixStream::pair().unwrap();
        peer.set_read_timeout(Some(TIMEOUT)).unwrap();
        let mut s = program("/usr/bin/true");
        if target == 2 {
            s.stderr(Io::Fd(fd.into()));
        } else {
            s.keep_fd(fd.into(), target).unwrap();
        }
        let mut child = Guard::start(s);
        assert_eq!(child.0.wait().unwrap(), Exited(0));
        assert_eq!(peer.read(&mut [0]).unwrap(), 0);
    }
}

#[test]
fn caller_reaps_after_drop() {
    let mut s = program("/bin/cat");
    s.stdin(Io::Pipe);
    let mut child = s.spawn().unwrap();
    let pid = child.pid();
    let writer = child.stdin.take();
    drop(child);
    drop(writer);
    assert_eq!(native::wait(pid, 0).unwrap(), Some(0));
}

#[test]
fn argv_and_null() {
    let (_temp, mut s) = probe(
        "argv",
        r#"
 char c;
 if(argc!=2 || __builtin_strcmp(argv[0],argv[1]))return 1;
 if(read(0,&c,1)!=0)return 2;
 return write(1,"a",1)!=1 || write(2,"b",1)!=1;
 "#,
    );
    let path = s.program.clone();
    s.arg(OsStr::from_bytes(path.as_bytes())).unwrap();
    assert_eq!(Guard::start(s).finish(), Exited(0));
}

#[test]
fn stderr_pipe() {
    let mut s = program("/bin/cat");
    s.arg("/dev/null/missing".as_ref()).unwrap();
    s.stderr(Io::Pipe);
    let mut child = Guard::start(s);
    assert_ne!(child.finish(), Exited(0));
    let mut byte = [0];
    child
        .0
        .stderr
        .take()
        .unwrap()
        .read_exact(&mut byte)
        .unwrap();
}
