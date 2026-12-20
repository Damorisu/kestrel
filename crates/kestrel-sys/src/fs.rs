use crate::{Error, Result, abi::*, clear_errno, errno, retry};
use std::{
    ffi::{CStr, CString, OsString, c_char, c_uint, c_void},
    fs::File,
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, IntoRawFd, OwnedFd},
        unix::ffi::{OsStrExt, OsStringExt},
    },
    path::Path,
};

unsafe extern "C" {
    fn openat(fd: i32, name: *const c_char, flags: i32, ...) -> i32;
    fn fstat(fd: i32, out: *mut Stat) -> i32;
    fn fstatat(fd: i32, name: *const c_char, out: *mut Stat, flags: i32) -> i32;
    fn mkdirat(fd: i32, name: *const c_char, mode: u16) -> i32;
    fn unlinkat(fd: i32, name: *const c_char, flags: i32) -> i32;
    fn renameat(a: i32, x: *const c_char, b: i32, y: *const c_char) -> i32;
    fn renameatx_np(a: i32, x: *const c_char, b: i32, y: *const c_char, flags: u32) -> i32;
    fn fdopendir(fd: i32) -> *mut c_void;
    fn readdir(dir: *mut c_void) -> *const u8;
    fn closedir(dir: *mut c_void) -> i32;
    pub(crate) safe fn geteuid() -> u32;
    safe fn fsync(fd: i32) -> i32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Dir,
    Symlink,
    Other,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: OsString,
    pub kind: Kind,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Metadata {
    pub kind: Kind,
    pub len: u64,
    pub mode: u16,
    pub uid: u32,
    pub dev: i32,
    pub ino: u64,
    pub modified: (i64, u32),
}
impl Stat {
    fn mode(&self) -> u16 {
        u16::from_ne_bytes(self.field(MODE))
    }
    fn kind(&self) -> Kind {
        match self.mode() & S_IFMT {
            S_IFREG => Kind::File,
            S_IFDIR => Kind::Dir,
            S_IFLNK => Kind::Symlink,
            _ => Kind::Other,
        }
    }
    fn metadata(&self) -> Result<Metadata> {
        let nanos = i64::from_ne_bytes(self.field(MTIME + NSEC));
        if !(0..1_000_000_000).contains(&nanos) {
            return Err(Error::Invalid("mtime"));
        }
        Ok(Metadata {
            kind: self.kind(),
            len: i64::from_ne_bytes(self.field(SIZE))
                .try_into()
                .map_err(|_| Error::Invalid("size"))?,
            mode: self.mode() & 0o7777,
            uid: u32::from_ne_bytes(self.field(UID)),
            dev: i32::from_ne_bytes(self.field(DEV)),
            ino: u64::from_ne_bytes(self.field(INO)),
            modified: (i64::from_ne_bytes(self.field(MTIME + SEC)), nanos as u32),
        })
    }
}

fn validate(rel: &Path) -> Result<&[u8]> {
    let bytes = rel.as_os_str().as_bytes();
    if bytes.len() > 1023 || bytes.contains(&0) {
        return Err(Error::Invalid("path"));
    }
    for (i, p) in bytes.split(|b| *b == b'/').enumerate() {
        if i >= 64 || p.len() > 255 || matches!(p, b"" | b"." | b"..") {
            return Err(Error::Invalid("component"));
        }
    }
    Ok(bytes)
}
fn name(bytes: &[u8]) -> Result<CString> {
    CString::new(bytes).map_err(|_| Error::Invalid("NUL"))
}
const DIRECTORY: i32 = O_RDONLY | O_DIRECTORY;
fn open_fd(fd: i32, path: &CStr, flags: i32) -> Result<OwnedFd> {
    let raw = retry("openat", || unsafe {
        openat(fd, path.as_ptr(), flags | O_CLOEXEC, 0o600 as c_uint)
    })?;
    Ok(unsafe { OwnedFd::from_raw_fd(raw) })
}

#[derive(Debug)]
pub struct Dir(OwnedFd);
impl AsFd for Dir {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}
impl Dir {
    fn fd(&self) -> i32 {
        self.0.as_raw_fd()
    }
    pub fn try_clone(&self) -> Result<Self> {
        loop {
            match self.0.try_clone() {
                Ok(fd) => return Ok(Self(fd)),
                Err(e) if e.raw_os_error() == Some(EINTR) => continue,
                Err(e) => {
                    return Err(Error::Os {
                        call: "fcntl",
                        errno: e.raw_os_error().unwrap_or(0),
                    });
                }
            }
        }
    }
    pub fn open(path: &Path) -> Result<Self> {
        if !path.is_absolute() {
            return Err(Error::Invalid("absolute path"));
        }
        open_fd(AT_FDCWD, &name(path.as_os_str().as_bytes())?, DIRECTORY).map(Self)
    }
    fn relative(&self, rel: &Path, flags: i32) -> Result<OwnedFd> {
        open_fd(self.fd(), &name(validate(rel)?)?, flags | O_NOFOLLOW_ANY)
    }
    pub fn open_dir(&self, rel: &Path) -> Result<Self> {
        self.relative(rel, DIRECTORY).map(Self)
    }
    fn regular(&self, rel: &Path, flags: i32) -> Result<File> {
        let fd = self.relative(rel, flags | O_NONBLOCK)?;
        let mut stat = Stat::default();
        retry("fstat", || unsafe { fstat(fd.as_raw_fd(), &mut stat) })?;
        if stat.kind() != Kind::File {
            return Err(Error::Invalid("regular file"));
        }
        Ok(fd.into())
    }
    pub fn open_file(&self, rel: &Path) -> Result<File> {
        self.regular(rel, O_RDONLY)
    }
    pub fn open_or_create(&self, rel: &Path) -> Result<File> {
        self.regular(rel, O_RDWR | O_CREAT)
    }
    pub fn create_file(&self, rel: &Path) -> Result<File> {
        self.relative(rel, O_WRONLY | O_CREAT | O_EXCL)
            .map(File::from)
    }

    fn with_parent<T>(&self, rel: &Path, op: impl FnOnce(i32, &CStr) -> Result<T>) -> Result<T> {
        let bytes = validate(rel)?;
        if let Some(i) = bytes.iter().rposition(|b| *b == b'/') {
            let (prefix, last) = bytes.split_at(i);
            let parent = open_fd(self.fd(), &name(prefix)?, DIRECTORY | O_NOFOLLOW_ANY)?;
            op(
                parent.as_raw_fd(),
                &name(last.strip_prefix(b"/").ok_or(Error::Invalid("path"))?)?,
            )
        } else {
            op(self.fd(), &name(bytes)?)
        }
    }
    pub fn create_dir(&self, rel: &Path) -> Result<()> {
        self.with_parent(rel, |fd, n| {
            retry("mkdirat", || unsafe { mkdirat(fd, n.as_ptr(), 0o700) }).map(drop)
        })
    }
    fn remove(&self, rel: &Path, flags: i32) -> Result<()> {
        self.with_parent(rel, |fd, n| {
            retry("unlinkat", || unsafe { unlinkat(fd, n.as_ptr(), flags) }).map(drop)
        })
    }
    pub fn remove_dir(&self, rel: &Path) -> Result<()> {
        self.remove(rel, AT_REMOVEDIR)
    }
    pub fn remove_file(&self, rel: &Path) -> Result<()> {
        self.remove(rel, 0)
    }
    pub fn rename(&self, from: &Path, to_dir: &Dir, to: &Path) -> Result<()> {
        self.move_to(from, to_dir, to, false)
    }
    pub fn rename_new(&self, from: &Path, to_dir: &Dir, to: &Path) -> Result<()> {
        self.move_to(from, to_dir, to, true)
    }
    fn move_to(&self, from: &Path, to_dir: &Dir, to: &Path, exclusive: bool) -> Result<()> {
        validate(to)?;
        self.with_parent(from, |a, x| {
            to_dir.with_parent(to, |b, y| {
                if exclusive {
                    match retry("renameatx_np", || unsafe {
                        renameatx_np(a, x.as_ptr(), b, y.as_ptr(), RENAME_EXCL)
                    }) {
                        Err(Error::Os { errno: ENOTSUP, .. }) => {
                            Err(Error::Unsupported("RENAME_EXCL"))
                        }
                        r => r.map(drop),
                    }
                } else {
                    retry("renameat", || unsafe {
                        renameat(a, x.as_ptr(), b, y.as_ptr())
                    })
                    .map(drop)
                }
            })
        })
    }
    pub fn metadata(&self, rel: &Path) -> Result<Metadata> {
        self.with_parent(rel, |fd, n| stat_at(fd, n)?.metadata())
    }
    pub fn sync(&self) -> Result<()> {
        retry("fsync", || fsync(self.fd())).map(drop)
    }
    pub fn entries(&self) -> Result<Vec<Entry>> {
        self.entries_up_to(100_000)
    }

    fn entries_up_to(&self, max: usize) -> Result<Vec<Entry>> {
        let fd = open_fd(self.fd(), c".", DIRECTORY)?;
        let mut stream = loop {
            let p = unsafe { fdopendir(fd.as_raw_fd()) };
            if !p.is_null() {
                let _ = fd.into_raw_fd();
                break Stream(p);
            }
            let e = errno();
            if e != EINTR {
                return Err(Error::Os {
                    call: "fdopendir",
                    errno: e,
                });
            }
        };
        let mut entries = Vec::new();
        while let Some((n, t)) = stream.next()? {
            if matches!(n.to_bytes(), b"." | b"..") {
                continue;
            }
            if entries.len() >= max {
                return Err(Error::Limit("entries"));
            }
            let kind = match t {
                DT_UNKNOWN => stat_at(self.fd(), n)?.kind(),
                DT_DIR => Kind::Dir,
                DT_REG => Kind::File,
                DT_LNK => Kind::Symlink,
                _ => Kind::Other,
            };
            entries.push(Entry {
                name: OsString::from_vec(n.to_bytes().to_vec()),
                kind,
            });
        }
        entries.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }
}
fn stat_at(fd: i32, n: &CStr) -> Result<Stat> {
    let mut stat = Stat::default();
    retry("fstatat", || unsafe {
        fstatat(fd, n.as_ptr(), &mut stat, AT_SYMLINK_NOFOLLOW)
    })?;
    Ok(stat)
}
struct Stream(*mut c_void);
impl Stream {
    fn next(&mut self) -> Result<Option<(&CStr, u8)>> {
        loop {
            clear_errno();
            let p = unsafe { readdir(self.0) };
            if !p.is_null() {
                let kind = unsafe { *p.wrapping_add(TYPE) };
                let n = unsafe { CStr::from_ptr(p.wrapping_add(NAME).cast()) };
                return Ok(Some((n, kind)));
            }
            match errno() {
                0 => return Ok(None),
                EINTR => continue,
                e => {
                    return Err(Error::Os {
                        call: "readdir",
                        errno: e,
                    });
                }
            }
        }
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        unsafe { closedir(self.0) };
    }
}

pub fn ensure_private_dir(parent: &Dir, rel: &Path) -> Result<Dir> {
    match parent.create_dir(rel) {
        Ok(())
        | Err(Error::Os {
            call: "mkdirat",
            errno: EEXIST,
        }) => {}
        Err(e) => return Err(e),
    }
    let dir = parent.open_dir(rel)?;
    let mut stat = Stat::default();
    retry("fstat", || unsafe { fstat(dir.fd(), &mut stat) })?;
    if stat.kind() != Kind::Dir
        || u32::from_ne_bytes(stat.field(UID)) != geteuid()
        || stat.mode() & 0o077 != 0
    {
        return Err(Error::Invalid("private directory"));
    }
    Ok(dir)
}

#[test]
fn entries_limit() {
    let t = crate::tests::Temp::new("entries-limit");
    let d = t.dir();
    for name in ["a", "b", "c"] {
        d.create_file(Path::new(name)).unwrap();
    }
    assert!(matches!(d.entries_up_to(2), Err(Error::Limit(_))));
    assert_eq!(d.entries_up_to(3).unwrap().len(), 3);
}
