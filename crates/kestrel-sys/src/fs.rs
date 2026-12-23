use crate::{Error, Result, abi::*, retry};
use std::{
    ffi::{CStr, CString, OsString, c_char, c_uint, c_void},
    fs::File,
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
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
    fn fcopyfile(from: i32, to: i32, state: *mut c_void, flags: u32) -> i32;
    fn getattrlistbulk(
        fd: i32,
        want: *const AttrList,
        out: *mut c_void,
        len: usize,
        options: u64,
    ) -> i32;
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
        if i >= 64 || matches!(p, b"" | b"." | b"..") {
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
    pub fn open_writable(&self, rel: &Path) -> Result<File> {
        self.regular(rel, O_RDWR)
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
        let mut size = FIRST_LISTING;
        while size <= LAST_LISTING {
            if let Some(mut entries) = self.entries_through(&mut vec![0; size], max)? {
                entries.sort_unstable_by(|a, b| a.name.cmp(&b.name));
                return Ok(entries);
            }
            size *= 8;
        }
        Err(Error::Limit("entries"))
    }

    fn entries_through(&self, buffer: &mut [u8], max: usize) -> Result<Option<Vec<Entry>>> {
        let want = AttrList {
            count: ATTR_BIT_MAP_COUNT,
            reserved: 0,
            common: ATTR_CMN_RETURNED_ATTRS | ATTR_CMN_NAME | ATTR_CMN_ERROR | ATTR_CMN_OBJTYPE,
            others: [0; 4],
        };
        let fd = open_fd(self.fd(), c".", DIRECTORY)?;
        let mut entries = Vec::new();
        let mut ran_out_of_room = false;
        loop {
            let count = retry("getattrlistbulk", || unsafe {
                getattrlistbulk(
                    fd.as_raw_fd(),
                    &want,
                    buffer.as_mut_ptr().cast(),
                    buffer.len(),
                    0,
                )
            })?;
            if count == 0 {
                return Ok((!ran_out_of_room).then_some(entries));
            }
            let mut rest: &[u8] = buffer;
            for _ in 0..count {
                if entries.len() >= max {
                    return Err(Error::Limit("entries"));
                }
                let (entry, after) = split_entry(rest).ok_or(Error::Invalid("directory entry"))?;
                entries.push(entry);
                rest = after;
            }
            ran_out_of_room = rest.len() < LARGEST_ENTRY;
        }
    }
}

const FIRST_LISTING: usize = 1 << 15;
const LAST_LISTING: usize = 1 << 27;
const LARGEST_ENTRY: usize = 1 << 11;

fn split_entry(bytes: &[u8]) -> Option<(Entry, &[u8])> {
    let word = |bytes: &[u8], at: usize| Some(u32::from_ne_bytes(*bytes.get(at..)?.first_chunk()?));
    let (record, rest) = bytes.split_at_checked(word(bytes, 0)? as usize)?;
    let returned = word(record, 4)?;
    let has_error = returned & ATTR_CMN_ERROR != 0;
    let at = if has_error { 28 } else { 24 };
    let start = at + word(record, at)? as usize;
    let len = word(record, at + 4)? as usize;
    let name = record.get(start..start + len)?.strip_suffix(b"\0")?;
    let kind = match word(record, at + 8).filter(|_| returned & ATTR_CMN_OBJTYPE != 0) {
        Some(VREG) => Kind::File,
        Some(VDIR) => Kind::Dir,
        Some(VLNK) => Kind::Symlink,
        _ => Kind::Other,
    };
    let name = OsString::from_vec(name.to_vec());
    Some((Entry { name, kind }, rest))
}

fn stat_at(fd: i32, n: &CStr) -> Result<Stat> {
    let mut stat = Stat::default();
    retry("fstatat", || unsafe {
        fstatat(fd, n.as_ptr(), &mut stat, AT_SYMLINK_NOFOLLOW)
    })?;
    Ok(stat)
}
pub fn copy_metadata(from: &File, to: &File) -> Result<()> {
    retry("fcopyfile", || unsafe {
        fcopyfile(
            from.as_raw_fd(),
            to.as_raw_fd(),
            std::ptr::null_mut(),
            COPYFILE_METADATA,
        )
    })
    .map(drop)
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
