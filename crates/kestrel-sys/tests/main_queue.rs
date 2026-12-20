use kestrel_sys::{
    Error,
    apple::{Main, dispatch},
};
use std::{
    ffi::{c_char, c_void},
    os::unix::process::ExitStatusExt,
    process::{self, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    thread,
    time::{Duration, Instant},
};

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C-unwind" {
    fn CFRunLoopRun();
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn objc_msgSend();
}

fn exception() {
    type Raw = *mut c_void;
    type Send = unsafe extern "C-unwind" fn();
    type Array = unsafe extern "C-unwind" fn(Raw, Raw) -> Raw;
    type At = unsafe extern "C-unwind" fn(Raw, Raw, usize) -> Raw;
    let cls = unsafe { objc_getClass(c"NSArray".as_ptr()) };
    if cls.is_null() {
        process::exit(4)
    }
    let array = unsafe { sel_registerName(c"array".as_ptr()) };
    let at = unsafe { sel_registerName(c"objectAtIndex:".as_ptr()) };
    let make = unsafe { std::mem::transmute::<Send, Array>(objc_msgSend) };
    let get = unsafe { std::mem::transmute::<Send, At>(objc_msgSend) };
    let empty = unsafe { make(cls, array) };
    if empty.is_null() {
        process::exit(4)
    }
    eprintln!("before_exception");
    unsafe { get(empty, at, 99) };
}

fn queue_once_and_limit() -> Result<(), Error> {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    static DROPS: AtomicUsize = AtomicUsize::new(0);
    struct Capture;
    impl Drop for Capture {
        fn drop(&mut self) {
            DROPS.fetch_add(1, Relaxed);
        }
    }
    for i in 0..1024 {
        let capture = Capture;
        dispatch(move |_| {
            let _capture = capture;
            if Main::get().is_err() || CALLS.fetch_add(1, Relaxed) != i {
                process::exit(5)
            }
            if i == 0
                && dispatch(|_| {
                    if CALLS.load(Relaxed) == 1024 && DROPS.load(Relaxed) == 1024 {
                        process::exit(0)
                    }
                    process::exit(6)
                })
                .is_err()
            {
                process::exit(7)
            }
        })?;
    }
    assert!(matches!(
        dispatch(|_| process::exit(8)),
        Err(Error::Limit(_))
    ));
    Ok(())
}

fn child(mode: String) -> Result<(), Error> {
    Main::get()?;
    if mode == "queue" {
        thread::spawn(queue_once_and_limit)
            .join()
            .map_err(|_| Error::Invalid("worker"))??;
    } else {
        dispatch(move |_| {
            assert_ne!(mode, "panic", "{}", ["synthetic", "body"].join("_"));
            exception();
            eprintln!("continued");
        })?;
        dispatch(|_| eprintln!("continued"))?;
    }
    unsafe { CFRunLoopRun() };
    Err(Error::Invalid("run loop"))
}

fn callback_exit(mode: &str) -> std::io::Result<()> {
    let mut child = Command::new(std::env::current_exe()?)
        .env("KESTREL_QUEUE_CHILD", mode)
        .stderr(Stdio::piped())
        .spawn()?;
    let start = Instant::now();
    while child.try_wait()?.is_none() {
        if start.elapsed() > Duration::from_secs(10) {
            child.kill()?;
            child.wait()?;
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        thread::sleep(Duration::from_millis(10));
    }
    let output = child.wait_with_output()?;
    let log = String::from_utf8_lossy(&output.stderr);
    if mode == "queue" {
        assert!(output.status.success(), "{:?} {log}", output.status)
    } else {
        assert_eq!(output.status.signal(), Some(6), "{mode} {log}");
        assert!(!log.contains("continued"));
        if mode == "panic" {
            assert_eq!(log.trim(), "apple_callback_abort");
            assert!(!log.contains("synthetic_body"))
        } else {
            assert!(log.contains("before_exception"))
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if let Ok(mode) = std::env::var("KESTREL_QUEUE_CHILD") {
        child(mode)?
    } else {
        for mode in ["queue", "panic", "exception"] {
            callback_exit(mode)?;
            println!("{mode} ok");
        }
    }
    Ok(())
}
