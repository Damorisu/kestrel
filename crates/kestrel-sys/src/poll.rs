use crate::{Error, Result, abi::*, errno, time::monotonic_raw};
use std::{
    os::fd::{AsRawFd, BorrowedFd},
    time::Duration,
};

unsafe extern "C" {
    #[link_name = "poll"]
    fn native_poll(items: *mut PollFd, count: u32, ms: i32) -> i32;
}
#[derive(Clone, Copy)]
pub struct PollItem<'a> {
    fd: BorrowedFd<'a>,
    events: i16,
    result: i16,
}
impl<'a> PollItem<'a> {
    pub fn new(fd: BorrowedFd<'a>, read: bool, write: bool) -> Self {
        Self {
            fd,
            events: (i16::from(read) * POLLIN) | (i16::from(write) * POLLOUT),
            result: 0,
        }
    }
    pub fn readable(&self) -> bool {
        self.result & POLLIN != 0
    }
    pub fn writable(&self) -> bool {
        self.result & POLLOUT != 0
    }
    pub fn hangup(&self) -> bool {
        self.result & POLLHUP != 0
    }
    pub fn error(&self) -> bool {
        self.result & POLLERR != 0
    }
}
fn millis(time: Duration) -> Result<i32> {
    i32::try_from(time.as_nanos().div_ceil(1_000_000)).map_err(|_| Error::Limit("poll timeout"))
}
pub fn poll(items: &mut [PollItem<'_>], timeout: Option<Duration>) -> Result<usize> {
    if items.len() > 4096 {
        return Err(Error::Limit("poll items"));
    }
    let mut ms = timeout.map(millis).transpose()?.unwrap_or(-1);
    let mut fds: Vec<_> = items
        .iter()
        .map(|item| PollFd {
            fd: item.fd.as_raw_fd(),
            events: item.events,
            revents: 0,
        })
        .collect();
    let start = monotonic_raw();
    loop {
        let count = unsafe { native_poll(fds.as_mut_ptr(), fds.len() as u32, ms) };
        if count >= 0 {
            apply_events(items, &fds)?;
            return Ok(count as usize);
        }
        let e = errno();
        if e != EINTR {
            return Err(Error::Os {
                call: "poll",
                errno: e,
            });
        }
        if let Some(t) = timeout {
            ms = millis(t.saturating_sub(monotonic_raw().saturating_sub(start)))?;
        }
    }
}

fn apply_events(items: &mut [PollItem<'_>], fds: &[PollFd]) -> Result<()> {
    if fds.iter().any(|fd| fd.revents & POLLNVAL != 0) {
        return Err(Error::Invalid("poll fd"));
    }
    for (item, fd) in items.iter_mut().zip(fds) {
        item.result = fd.revents;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write, pipe},
        os::fd::AsFd,
    };
    #[test]
    fn pipe_events() {
        let (mut r, mut w) = pipe().unwrap();
        let mut items = [PollItem::new(r.as_fd(), true, false)];
        let t = monotonic_raw();
        assert_eq!(poll(&mut items, Some(Duration::from_millis(50))), Ok(0));
        assert!((45..500).contains(&(monotonic_raw() - t).as_millis()));
        assert!(!items[0].readable());
        let mut writer = [PollItem::new(w.as_fd(), false, true)];
        assert_eq!(poll(&mut writer, Some(Duration::ZERO)), Ok(1));
        assert!(writer[0].writable());
        w.write_all(b"x").unwrap();
        assert_eq!(poll(&mut items, Some(Duration::ZERO)), Ok(1));
        assert!(items[0].readable());
        assert!(!items[0].error());
        r.read_exact(&mut [0]).unwrap();
        drop(w);
        let mut items = [PollItem::new(r.as_fd(), true, false)];
        assert_eq!(poll(&mut items, Some(Duration::from_secs(1))), Ok(1));
        assert!(items[0].hangup());
    }
    #[test]
    fn poll_result_flags() {
        let (r, _w) = pipe().unwrap();
        let mut items = [PollItem::new(r.as_fd(), true, false)];
        let mut fds = [PollFd {
            fd: r.as_raw_fd(),
            events: POLLIN,
            revents: POLLERR,
        }];
        apply_events(&mut items, &fds).unwrap();
        assert!(items[0].error());
        fds[0].revents = POLLNVAL | POLLIN;
        assert!(matches!(
            apply_events(&mut items, &fds),
            Err(Error::Invalid(_))
        ));
    }
    #[test]
    fn poll_limits() {
        let (r, _w) = pipe().unwrap();
        let item = PollItem::new(r.as_fd(), true, false);
        assert!(matches!(
            poll(&mut vec![item; 4097], Some(Duration::ZERO)),
            Err(Error::Limit(_))
        ));
        let max = Duration::from_millis(i32::MAX as u64);
        assert_eq!(millis(max), Ok(i32::MAX));
        assert_eq!(millis(Duration::from_nanos(1)), Ok(1));
        assert!(matches!(
            poll(&mut [], Some(max + Duration::from_nanos(1))),
            Err(Error::Limit(_))
        ));
    }
}
