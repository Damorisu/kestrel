use crate::{Error, Result, abi::*, errno, retry};
use std::{
    collections::HashSet,
    ffi::{OsStr, OsString, c_void},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
    ptr,
};

unsafe extern "C" {
    fn sysctl(
        name: *mut i32,
        count: u32,
        out: *mut c_void,
        len: *mut usize,
        new: *mut c_void,
        new_len: usize,
    ) -> i32;
    fn proc_pidpath(pid: i32, buffer: *mut c_void, size: u32) -> i32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcInfo {
    pub pid: i32,
    pub ppid: i32,
    pub uid: u32,
    pub start: (i64, i32),
    pub terminal: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    NotFound,
    QueryFailed,
    Cycle,
    TooDeep,
    Changed,
    StartOrder,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Root,
    Broken(Reason),
}
#[derive(Debug, PartialEq, Eq)]
pub struct Lineage {
    pub chain: Vec<ProcInfo>,
    pub end: End,
}

pub fn proc_info(pid: i32) -> Result<Option<ProcInfo>> {
    let mut name = [CTL_KERN, KERN_PROC, KERN_PROC_PID, pid];
    let mut out = Kinfo::default();
    let mut len = 0;
    retry("sysctl", || {
        len = size_of::<Kinfo>();
        unsafe {
            sysctl(
                name.as_mut_ptr(),
                name.len() as u32,
                (&raw mut out).cast(),
                &mut len,
                ptr::null_mut(),
                0,
            )
        }
    })?;
    decode(&out, len)
}

fn decode(out: &Kinfo, len: usize) -> Result<Option<ProcInfo>> {
    if len == 0 {
        return Ok(None);
    }
    if len != size_of::<Kinfo>() {
        return Err(Error::Invalid("kinfo_proc length"));
    }
    Ok(Some(ProcInfo {
        pid: i32::from_ne_bytes(out.field(PID)),
        ppid: i32::from_ne_bytes(out.field(PPID)),
        start: (
            i64::from_ne_bytes(out.field(START_SEC)),
            i32::from_ne_bytes(out.field(START_USEC)),
        ),
        uid: u32::from_ne_bytes(out.field(CRED_UID)),
        terminal: i32::from_ne_bytes(out.field(TDEV)) != NODEV,
    }))
}

pub fn program(pid: i32) -> Result<PathBuf> {
    let mut path = [0_u8; PROGRAM_BYTES];
    let room = path.len() as u32;
    let length = unsafe { proc_pidpath(pid, path.as_mut_ptr().cast(), room) };
    let written = usize::try_from(length).ok().filter(|length| *length > 0);
    let Some(length) = written else {
        return Err(Error::Os {
            call: "proc_pidpath",
            errno: errno(),
        });
    };
    let path = path.get(..length).ok_or(Error::Invalid("program length"))?;
    Ok(PathBuf::from(OsStr::from_bytes(path)))
}

pub fn arguments(pid: i32, count: usize) -> Result<Vec<OsString>> {
    let mut name = [CTL_KERN, KERN_PROCARGS2, pid];
    let mut out = vec![0_u8; ARGUMENT_BYTES];
    let mut length = 0;
    retry("sysctl", || {
        length = out.len();
        unsafe {
            sysctl(
                name.as_mut_ptr(),
                name.len() as u32,
                out.as_mut_ptr().cast(),
                &mut length,
                ptr::null_mut(),
                0,
            )
        }
    })?;
    let filled = out.get(..length).ok_or(Error::Invalid("argument length"))?;
    split_arguments(filled, count)
}

fn split_arguments(bytes: &[u8], count: usize) -> Result<Vec<OsString>> {
    let split = || {
        let (total, rest) = bytes.split_first_chunk()?;
        let total = usize::try_from(i32::from_ne_bytes(*total)).ok()?;
        let end = rest.iter().position(|byte| *byte == 0)?;
        let padded = rest.get(end..)?;
        let start = padded.iter().position(|byte| *byte != 0);
        let mut words = padded.get(start?..)?.split(|byte| *byte == 0);
        let wanted = total.min(count);
        let found: Vec<_> = words.by_ref().take(wanted).collect();
        words.next()?;
        Some(
            found
                .into_iter()
                .map(|word| OsStr::from_bytes(word).to_owned()),
        )
    };
    let found = split().ok_or(Error::Invalid("arguments"))?;
    Ok(found.collect())
}

pub fn ancestors(pid: i32, max_depth: usize) -> Result<Lineage> {
    ancestors_with(pid, max_depth, proc_info)
}

pub fn ancestors_with(
    pid: i32,
    max_depth: usize,
    mut query: impl FnMut(i32) -> Result<Option<ProcInfo>>,
) -> Result<Lineage> {
    if !(1..=256).contains(&max_depth) {
        return Err(Error::Invalid("max_depth"));
    }
    let mut chain = Vec::new();
    let mut lookup = |id| match query(id) {
        Ok(Some(info)) if info.pid == id => Ok(info),
        Ok(Some(_)) => Err(Reason::Changed),
        Ok(None) => Err(Reason::NotFound),
        Err(_) => Err(Reason::QueryFailed),
    };
    let mut walk = || {
        let mut seen = HashSet::new();
        let mut child = lookup(pid)?;
        loop {
            chain.push(child);
            if child.pid == 1 {
                return Ok(End::Root);
            }
            seen.insert(child.pid);
            if seen.contains(&child.ppid) {
                return Err(Reason::Cycle);
            }
            if chain.len() == max_depth {
                return Err(Reason::TooDeep);
            }
            let parent = lookup(child.ppid)?;
            if lookup(child.pid)? != child {
                return Err(Reason::Changed);
            }
            if parent.start > child.start {
                return Err(Reason::StartOrder);
            }
            child = parent;
        }
    };
    let end = walk().unwrap_or_else(End::Broken);
    Ok(Lineage { chain, end })
}

#[test]
fn kinfo_length() {
    let out = Kinfo::default();
    for len in [1, size_of::<Kinfo>() - 1, size_of::<Kinfo>() + 1] {
        assert!(matches!(decode(&out, len), Err(Error::Invalid(_))));
    }
}

#[test]
fn arguments_are_cut_out_of_the_kernel_buffer() {
    let buffer = |total: i32, rest: &[u8]| [&total.to_ne_bytes(), rest].concat();
    let whole = buffer(2, b"/bin/x\0\0\0x\0\xea\xb0\x80\0KEY=1\0");
    for (count, expected) in [
        (9, vec!["x", "\u{ac00}"]),
        (2, vec!["x", "\u{ac00}"]),
        (1, vec!["x"]),
        (0, vec![]),
    ] {
        assert_eq!(split_arguments(&whole, count).unwrap(), expected);
    }
    let gap = buffer(3, b"/x\0a\0\0b\0");
    assert_eq!(split_arguments(&gap, 9).unwrap(), ["a", "", "b"]);
    for broken in [
        vec![],
        vec![1, 0, 0],
        buffer(-1, b"/x\0a\0"),
        buffer(1, b"/x"),
        buffer(1, b"/x\0\0\0"),
        buffer(1, b"/x\0a"),
        buffer(3, b"/x\0a\0b\0"),
    ] {
        assert!(matches!(
            split_arguments(&broken, 9),
            Err(Error::Invalid(_))
        ));
    }
}
