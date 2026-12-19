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
#[cfg(test)]
pub type Dirent = Buffer<1048>;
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
pub const CLOCK_MONOTONIC_RAW: u32 = 4;
pub const S_IFMT: u16 = 0xf000;
pub const S_IFREG: u16 = 0x8000;
pub const S_IFDIR: u16 = 0x4000;
pub const S_IFLNK: u16 = 0xa000;
pub const DT_UNKNOWN: u8 = 0;
pub const DT_DIR: u8 = 4;
pub const DT_REG: u8 = 8;
pub const DT_LNK: u8 = 10;
pub const DEV: usize = 0;
pub const MODE: usize = 4;
pub const INO: usize = 8;
pub const UID: usize = 16;
pub const MTIME: usize = 48;
pub const SIZE: usize = 96;
pub const GMTOFF: usize = 40;
pub const SEC: usize = 0;
pub const NSEC: usize = 8;
pub const TYPE: usize = 20;
pub const NAME: usize = 21;
