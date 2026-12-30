use super::Spawn;
use crate::{Error, Result, abi::*, retry};
use std::{
    ffi::{CStr, CString, c_char},
    os::fd::{FromRawFd, OwnedFd},
    ptr,
};
unsafe extern "C" {
    fn posix_spawnattr_init(a: *mut Handle) -> i32;
    fn posix_spawnattr_setflags(a: *mut Handle, flags: i16) -> i32;
    fn posix_spawnattr_setpgroup(a: *mut Handle, group: i32) -> i32;
    fn posix_spawnattr_setsigmask(a: *mut Handle, set: *const u32) -> i32;
    fn posix_spawnattr_setsigdefault(a: *mut Handle, set: *const u32) -> i32;
    fn posix_spawnattr_destroy(a: *mut Handle) -> i32;
    fn posix_spawn_file_actions_init(a: *mut Handle) -> i32;
    fn posix_spawn_file_actions_addchdir_np(a: *mut Handle, path: *const c_char) -> i32;
    fn posix_spawn_file_actions_addopen(
        a: *mut Handle,
        fd: i32,
        path: *const c_char,
        flags: i32,
        mode: u16,
    ) -> i32;
    fn posix_spawn_file_actions_addinherit_np(a: *mut Handle, fd: i32) -> i32;
    fn posix_spawn_file_actions_adddup2(a: *mut Handle, fd: i32, target: i32) -> i32;
    fn posix_spawn_file_actions_destroy(a: *mut Handle) -> i32;
    fn posix_spawn(
        pid: *mut i32,
        path: *const c_char,
        actions: *const Handle,
        attr: *const Handle,
        argv: *const *const c_char,
        envp: *const *const c_char,
    ) -> i32;
    pub(super) fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
    fn waitid(kind: u32, id: u32, ended: *mut SigInfo, options: i32) -> i32;
    pub(super) safe fn kill(pid: i32, signal: i32) -> i32;
    pub(super) safe fn killpg(group: i32, signal: i32) -> i32;
}
fn check(call: &'static str, mut op: impl FnMut() -> i32) -> Result<()> {
    loop {
        match op() {
            0 => return Ok(()),
            EINTR => continue,
            errno => return Err(Error::Os { call, errno }),
        }
    }
}
struct Attributes(Handle);
impl Attributes {
    fn configured(session: bool) -> Result<Self> {
        let mut handle = ptr::null_mut();
        check("posix_spawnattr_init", || unsafe {
            posix_spawnattr_init(&mut handle)
        })?;
        let mut attr = Self(handle);
        let group = if session {
            POSIX_SPAWN_SETSID
        } else {
            POSIX_SPAWN_SETPGROUP
        };
        let flags =
            POSIX_SPAWN_CLOEXEC_DEFAULT | group | POSIX_SPAWN_SETSIGMASK | POSIX_SPAWN_SETSIGDEF;
        let defaults = 0x7fff_ffffu32 & !(1 << (SIGKILL - 1)) & !(1 << (SIGSTOP - 1));
        check("posix_spawnattr_setflags", || unsafe {
            posix_spawnattr_setflags(&mut attr.0, flags)
        })?;
        check("posix_spawnattr_setpgroup", || unsafe {
            posix_spawnattr_setpgroup(&mut attr.0, 0)
        })?;
        check("posix_spawnattr_setsigmask", || unsafe {
            posix_spawnattr_setsigmask(&mut attr.0, &0)
        })?;
        check("posix_spawnattr_setsigdefault", || unsafe {
            posix_spawnattr_setsigdefault(&mut attr.0, &defaults)
        })?;
        Ok(attr)
    }
}
impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe { posix_spawnattr_destroy(&mut self.0) };
    }
}
pub(super) struct Actions(Handle);
impl Actions {
    pub(super) fn new(cwd: Option<&CStr>) -> Result<Self> {
        let mut handle = ptr::null_mut();
        check("posix_spawn_file_actions_init", || unsafe {
            posix_spawn_file_actions_init(&mut handle)
        })?;
        let mut actions = Self(handle);
        if let Some(path) = cwd {
            check("posix_spawn_file_actions_addchdir_np", || unsafe {
                posix_spawn_file_actions_addchdir_np(&mut actions.0, path.as_ptr())
            })?;
        }
        Ok(actions)
    }
    pub(super) fn null(&mut self, target: i32) -> Result<()> {
        let flags = if target == 0 { O_RDONLY } else { O_WRONLY };
        check("posix_spawn_file_actions_addopen", || unsafe {
            posix_spawn_file_actions_addopen(&mut self.0, target, c"/dev/null".as_ptr(), flags, 0)
        })
    }
    pub(super) fn inherit(&mut self, target: i32) -> Result<()> {
        check("posix_spawn_file_actions_addinherit_np", || unsafe {
            posix_spawn_file_actions_addinherit_np(&mut self.0, target)
        })
    }
    pub(super) fn dup(&mut self, source: i32, target: i32) -> Result<()> {
        check("posix_spawn_file_actions_adddup2", || unsafe {
            posix_spawn_file_actions_adddup2(&mut self.0, source, target)
        })
    }
    pub(super) fn launch(&self, spawn: &Spawn) -> Result<i32> {
        let attr = Attributes::configured(spawn.session)?;
        let argv = pointers(std::iter::once(&spawn.program).chain(&spawn.args));
        let envp = pointers(spawn.env.values());
        let mut pid = 0;
        check("posix_spawn", || unsafe {
            posix_spawn(
                &mut pid,
                spawn.program.as_ptr(),
                &self.0,
                &attr.0,
                argv.as_ptr(),
                envp.as_ptr(),
            )
        })?;
        Ok(pid)
    }
}
impl Drop for Actions {
    fn drop(&mut self) {
        unsafe { posix_spawn_file_actions_destroy(&mut self.0) };
    }
}
fn pointers<'a>(strings: impl Iterator<Item = &'a CString>) -> Vec<*const c_char> {
    strings.map(|s| s.as_ptr()).chain([ptr::null()]).collect()
}
pub(super) fn duplicate(fd: i32) -> Result<OwnedFd> {
    let copy = retry("fcntl", || unsafe { fcntl(fd, F_DUPFD_CLOEXEC, 64i32) })?;
    Ok(unsafe { OwnedFd::from_raw_fd(copy) })
}
pub(super) fn wait(pid: i32, options: i32) -> Result<Option<i32>> {
    let mut status = 0;
    let ready = retry("waitpid", || unsafe { waitpid(pid, &mut status, options) })?;
    Ok((ready != 0).then_some(status))
}
pub(super) fn has_ended(pid: i32) -> Result<bool> {
    let mut ended = SigInfo::default();
    let options = WNOHANG | WEXITED | WNOWAIT;
    retry("waitid", || unsafe {
        waitid(P_PID, pid.cast_unsigned(), &mut ended, options)
    })?;
    Ok(i32::from_ne_bytes(ended.field(SI_PID)) == pid)
}

#[test]
fn interrupted_spawn_call() {
    let mut attempts = [EINTR, 0].into_iter();
    check("probe", || attempts.next().unwrap_or(-1)).unwrap();
    assert_eq!(attempts.next(), None);
}
