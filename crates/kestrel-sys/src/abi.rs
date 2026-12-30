#[repr(C, align(8))]
pub(crate) struct Buffer<const N: usize>([u8; N]);
impl<const N: usize> Default for Buffer<N> {
    fn default() -> Self {
        Self([0; N])
    }
}
impl<const N: usize> Buffer<N> {
    pub fn field<const W: usize>(&self, offset: usize) -> [u8; W] {
        let Some(bytes) = self
            .0
            .get(offset..offset + W)
            .and_then(|s| s.try_into().ok())
        else {
            std::process::abort()
        };
        bytes
    }
}
pub type Stat = Buffer<144>;
pub type Tm = Buffer<56>;
pub type Timespec = Buffer<16>;
pub type SigInfo = Buffer<104>;
pub const O_RDONLY: i32 = 0;
pub const O_WRONLY: i32 = 1;
pub const O_RDWR: i32 = 2;
pub const O_NONBLOCK: i32 = 4;
pub const O_CREAT: i32 = 0x200;
pub const O_EXCL: i32 = 0x800;
pub const O_DIRECTORY: i32 = 0x100000;
pub const O_CLOEXEC: i32 = 0x1000000;
pub const O_NOFOLLOW_ANY: i32 = 0x20000000;
pub const AT_FDCWD: i32 = -2;
pub const AT_SYMLINK_NOFOLLOW: i32 = 32;
pub const AT_REMOVEDIR: i32 = 128;
pub const EINTR: i32 = 4;
pub const ENOTSUP: i32 = 45;
pub const RENAME_EXCL: u32 = 4;
pub const COPYFILE_METADATA: u32 = 7;
pub const CLOCK_MONOTONIC_RAW: u32 = 4;
pub const S_IFMT: u16 = 0xf000;
pub const S_IFREG: u16 = 0x8000;
pub const S_IFDIR: u16 = 0x4000;
pub const S_IFLNK: u16 = 0xa000;
pub const ATTR_BIT_MAP_COUNT: u16 = 5;
pub const ATTR_CMN_NAME: u32 = 1;
pub const ATTR_CMN_OBJTYPE: u32 = 8;
pub const ATTR_CMN_ERROR: u32 = 0x2000_0000;
pub const ATTR_CMN_RETURNED_ATTRS: u32 = 0x8000_0000;
pub const VREG: u32 = 1;
pub const VDIR: u32 = 2;
pub const VLNK: u32 = 5;
pub const DEV: usize = 0;
pub const MODE: usize = 4;
pub const INO: usize = 8;
pub const UID: usize = 16;
pub const MTIME: usize = 48;
pub const SIZE: usize = 96;
pub const GMTOFF: usize = 40;
pub const SEC: usize = 0;
pub const NSEC: usize = 8;
pub const SI_PID: usize = 12;
pub type Handle = *mut std::ffi::c_void;
pub const POSIX_SPAWN_SETPGROUP: i16 = 2;
pub const POSIX_SPAWN_SETSIGDEF: i16 = 4;
pub const POSIX_SPAWN_SETSIGMASK: i16 = 8;
pub const POSIX_SPAWN_SETSID: i16 = 1024;
pub const POSIX_SPAWN_CLOEXEC_DEFAULT: i16 = 16384;
pub const F_DUPFD_CLOEXEC: i32 = 67;
pub const WNOHANG: i32 = 1;
pub const WEXITED: i32 = 4;
pub const WNOWAIT: i32 = 32;
pub const P_PID: u32 = 1;
pub const SIGHUP: i32 = 1;
pub const SIGINT: i32 = 2;
pub const SIGQUIT: i32 = 3;
pub const SIGKILL: i32 = 9;
pub const SIGTERM: i32 = 15;
pub const SIGSTOP: i32 = 17;
pub const SIGCHLD: i32 = 20;
pub const SIGUSR1: i32 = 30;
pub const SIGUSR2: i32 = 31;
pub const ECHILD: i32 = 10;
pub const POLLIN: i16 = 1;
pub const POLLOUT: i16 = 4;
pub const POLLERR: i16 = 8;
pub const POLLHUP: i16 = 16;
pub const POLLNVAL: i16 = 32;
pub const SA_RESTART: i32 = 2;
pub const SA_NOCLDSTOP: i32 = 8;
pub const F_SETFL: i32 = 4;
pub const F_SETFD: i32 = 2;
pub const FD_CLOEXEC: i32 = 1;
pub const EAGAIN: i32 = 35;
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PollFd {
    pub fd: i32,
    pub events: i16,
    pub revents: i16,
}
#[repr(C)]
pub struct AttrList {
    pub count: u16,
    pub reserved: u16,
    pub common: u32,
    pub others: [u32; 4],
}
#[repr(C)]
pub struct SigAction {
    pub handler: unsafe extern "C" fn(i32),
    pub mask: u32,
    pub flags: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AuditToken([u32; 8]);
impl AuditToken {
    pub fn bytes(&self) -> Vec<u8> {
        self.0.iter().flat_map(|word| word.to_ne_bytes()).collect()
    }
}
pub type Kinfo = Buffer<648>;
pub const START_SEC: usize = 0;
pub const START_USEC: usize = 8;
pub const PID: usize = 40;
pub const PPID: usize = 560;
pub const CRED_UID: usize = 420;
pub const TDEV: usize = 572;
pub const NODEV: i32 = -1;
pub const SOL_LOCAL: i32 = 0;
pub const LOCAL_PEERPID: i32 = 2;
pub const LOCAL_PEERTOKEN: i32 = 6;
pub const LOCK_SH: i32 = 1;
pub const LOCK_EX: i32 = 2;
pub const LOCK_NB: i32 = 4;
pub const EEXIST: i32 = 17;
pub const EWOULDBLOCK: i32 = 35;
pub const CTL_KERN: i32 = 1;
pub const KERN_PROC: i32 = 14;
pub const KERN_PROC_PID: i32 = 1;
pub const KERN_PROCARGS2: i32 = 49;
pub const PROGRAM_BYTES: usize = 4096;
pub const ARGUMENT_BYTES: usize = 1 << 20;
