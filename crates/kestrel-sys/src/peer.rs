pub use crate::apple::{Code, own_code};
use crate::{Error, Result, abi::*, apple::code_of, fs::geteuid, retry};
use std::{
    ffi::c_void,
    os::fd::{AsRawFd, BorrowedFd},
};

#[link(name = "bsm")]
unsafe extern "C" {
    safe fn audit_token_to_pid(token: AuditToken) -> i32;
    safe fn audit_token_to_pidversion(token: AuditToken) -> i32;
    safe fn audit_token_to_euid(token: AuditToken) -> u32;
    fn getpeereid(fd: i32, uid: *mut u32, gid: *mut u32) -> i32;
    fn getsockopt(fd: i32, level: i32, opt: i32, value: *mut c_void, len: *mut u32) -> i32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Peer {
    pub uid: u32,
    pub gid: u32,
    pub pid: i32,
    pub pid_version: i32,
    token: AuditToken,
}

impl Peer {
    pub fn is_same_user(&self) -> bool {
        self.uid == geteuid()
    }
    pub fn code(&self) -> Result<Code> {
        code_of(&self.token)
    }
}

pub fn identity(sock: BorrowedFd<'_>) -> Result<Peer> {
    let fd = sock.as_raw_fd();
    let (mut uid, mut gid) = (0, 0);
    retry("getpeereid", || unsafe {
        getpeereid(fd, &mut uid, &mut gid)
    })?;
    let mut pid = 0i32;
    let mut len = 0;
    retry("getsockopt", || {
        len = size_of::<i32>() as u32;
        unsafe {
            getsockopt(
                fd,
                SOL_LOCAL,
                LOCAL_PEERPID,
                (&raw mut pid).cast(),
                &mut len,
            )
        }
    })?;
    check_length(len, 4, "peer pid length")?;
    let mut token = AuditToken::default();
    retry("getsockopt", || {
        len = size_of::<AuditToken>() as u32;
        unsafe {
            getsockopt(
                fd,
                SOL_LOCAL,
                LOCAL_PEERTOKEN,
                (&raw mut token).cast(),
                &mut len,
            )
        }
    })?;
    check_length(len, 32, "peer token")?;
    check_token(token, pid, uid)?;
    Ok(Peer {
        uid,
        gid,
        pid,
        pid_version: audit_token_to_pidversion(token),
        token,
    })
}

fn check_length(len: u32, expected: u32, error: &'static str) -> Result<()> {
    if len != expected {
        return Err(Error::Invalid(error));
    }
    Ok(())
}

fn check_token(token: AuditToken, pid: i32, uid: u32) -> Result<()> {
    if audit_token_to_pid(token) != pid || audit_token_to_euid(token) != uid {
        return Err(Error::Invalid("peer token"));
    }
    Ok(())
}

#[test]
fn peer_mismatch() {
    for size in [4, 32] {
        for len in [0, size - 1, size + 1] {
            assert!(matches!(
                check_length(len, size, "length"),
                Err(Error::Invalid(_))
            ));
        }
    }
    let token = AuditToken::default();
    let pid = audit_token_to_pid(token);
    let uid = audit_token_to_euid(token);
    for (p, u) in [(pid ^ 1, uid), (pid, uid ^ 1)] {
        assert!(matches!(check_token(token, p, u), Err(Error::Invalid(_))));
    }
}
