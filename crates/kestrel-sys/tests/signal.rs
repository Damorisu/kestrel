use kestrel_sys::{
    Error,
    poll::{PollItem, poll},
    process::{Child, ExitStatus, Signal::*, Spawn},
    signal::SignalPipe,
};
use std::{
    path::Path,
    time::{Duration, Instant},
};
const SECOND: Duration = Duration::from_secs(1);
fn send_usr1() -> Result<Child, Error> {
    let mut send = Spawn::new(Path::new("/bin/kill"))?;
    send.args(["-USR1", &std::process::id().to_string()])?;
    send.spawn()
}
fn readable(pipe: &SignalPipe, timeout: Duration) -> bool {
    let mut items = [PollItem::new(pipe.fd(), true, false)];
    poll(&mut items, Some(timeout)) == Ok(1) && items[0].readable()
}
#[test]
fn install_and_wait_timeout() {
    if std::env::var_os("KESTREL_SIGNAL_TEST_CHILD").is_some() {
        let pipe = SignalPipe::install(&[Usr1]).unwrap();
        for _ in 0..2 {
            let mut child = send_usr1().unwrap();
            assert!(matches!(
                child.wait_timeout(pipe, Duration::ZERO),
                Err(Error::Invalid(_))
            ));
            assert_eq!(child.wait(), Ok(ExitStatus::Exited(0)));
            assert!(readable(pipe, SECOND));
            pipe.clear_wake().unwrap();
        }
        assert_eq!(pipe.take_all(), [Usr1]);
        assert!(pipe.pending().is_empty());
        return;
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "install_and_wait_timeout"])
        .env("KESTREL_SIGNAL_TEST_CHILD", "1")
        .status()
        .unwrap();
    assert!(status.success());
    assert!(matches!(
        SignalPipe::install(&[Kill]),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        SignalPipe::install(&[Quit]),
        Err(Error::Invalid(_))
    ));
    let pipe = SignalPipe::install(&[Chld, Usr1, Usr2, Hup, Int, Term]).unwrap();
    assert!(matches!(
        SignalPipe::install(&[Chld]),
        Err(Error::Invalid(_))
    ));
    let mut sender = send_usr1().unwrap();
    assert!(readable(pipe, SECOND));
    assert_eq!(
        sender.wait_timeout(pipe, SECOND),
        Ok(Some(ExitStatus::Exited(0)))
    );
    let deadline = Instant::now() + SECOND;
    while !pipe.pending().contains(&Usr1) || !pipe.pending().contains(&Chld) {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert!(pipe.take(Chld));
    pipe.clear_wake().unwrap();
    assert!(!readable(pipe, Duration::ZERO));
    let mut sleep = Spawn::new(Path::new("/bin/sleep")).unwrap();
    sleep.args(["5"]).unwrap();
    let mut child = sleep.spawn().unwrap();
    let start = Instant::now();
    assert_eq!(
        child.wait_timeout(pipe, Duration::from_millis(100)),
        Ok(None)
    );
    assert!((90..1000).contains(&start.elapsed().as_millis()));
    assert!(readable(pipe, Duration::ZERO));
    pipe.clear_wake().unwrap();
    assert!(pipe.pending().contains(&Usr1));
    assert!(pipe.take(Usr1));
    assert!(!pipe.take(Usr1));
    assert!(pipe.pending().is_empty());
    child.signal(Kill).unwrap();
    let killed = Instant::now();
    assert_eq!(
        child.wait_timeout(pipe, SECOND),
        Ok(Some(ExitStatus::Signaled(9)))
    );
    assert!(killed.elapsed() < Duration::from_millis(900));
    assert!(readable(pipe, SECOND));
    pipe.clear_wake().unwrap();
    assert!(pipe.take_all().contains(&Chld));
    assert!(pipe.pending().is_empty());
    assert!(!readable(pipe, Duration::ZERO));
}
