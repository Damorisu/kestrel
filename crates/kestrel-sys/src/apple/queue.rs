use super::{Raw, pool};
use crate::{Error, Result};
use std::{
    cell::Cell,
    io::Write,
    panic::{self, AssertUnwindSafe},
    process, ptr,
    sync::{
        Once,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    time::Duration,
};

const MAX_DELAY: Duration = Duration::from_secs(3600);

unsafe extern "C" {
    fn pthread_main_np() -> i32;
    static _dispatch_main_q: u8;
    fn dispatch_async_f(queue: Raw, context: Raw, work: extern "C" fn(Raw));
    fn dispatch_time(when: u64, delta: i64) -> u64;
    fn dispatch_after_f(when: u64, queue: Raw, context: Raw, work: extern "C" fn(Raw));
}

pub struct Main(std::marker::PhantomData<Raw>);
impl Main {
    pub fn get() -> Result<Self> {
        if unsafe { pthread_main_np() } == 1 {
            Ok(Self(std::marker::PhantomData))
        } else {
            Err(Error::Invalid("main thread"))
        }
    }
}

thread_local! {static ACTIVE:Cell<bool>=const{Cell::new(false)};}
pub(super) fn callback<R>(f: impl FnOnce() -> R) -> R {
    match panic::catch_unwind(AssertUnwindSafe(|| {
        static INSTALL: Once = Once::new();
        INSTALL.call_once(|| {
            let previous = panic::take_hook();
            panic::set_hook(Box::new(move |info| {
                if !ACTIVE.get() {
                    previous(info)
                }
            }));
        });
        let nested = ACTIVE.replace(true);
        let result = pool(|_| f());
        ACTIVE.set(nested);
        result
    })) {
        Ok(result) => result,
        Err(_) => {
            let _ = std::io::stderr().write_all(b"apple_callback_abort\n");
            process::abort()
        }
    }
}

static WAITING: AtomicUsize = AtomicUsize::new(0);
fn reserve<F: FnOnce(&Main) + 'static>(f: F) -> Result<(Raw, Raw)> {
    WAITING
        .fetch_update(Relaxed, Relaxed, |n| (n < 1024).then_some(n + 1))
        .map_err(|_| Error::Limit("main queue"))?;
    let queue = ptr::addr_of!(_dispatch_main_q).cast_mut().cast();
    Ok((queue, Box::into_raw(Box::new(f)).cast()))
}

pub fn dispatch<F: FnOnce(&Main) + Send + 'static>(f: F) -> Result<()> {
    let (queue, context) = reserve(f)?;
    unsafe { dispatch_async_f(queue, context, run::<F>) };
    Ok(())
}

pub fn later<F: FnOnce(&Main) + 'static>(_: &Main, delay: Duration, f: F) -> Result<()> {
    if delay > MAX_DELAY {
        return Err(Error::Invalid("delay"));
    }
    let (queue, context) = reserve(f)?;
    let when = unsafe { dispatch_time(0, delay.as_nanos() as i64) };
    unsafe { dispatch_after_f(when, queue, context, run::<F>) };
    Ok(())
}

extern "C" fn run<F: FnOnce(&Main) + 'static>(context: Raw) {
    callback(|| {
        let Ok(main) = Main::get() else {
            process::abort()
        };
        let work = unsafe { Box::from_raw(context.cast::<F>()) };
        WAITING.fetch_sub(1, Relaxed);
        work(&main)
    })
}
