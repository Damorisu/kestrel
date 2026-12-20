use crate::{Error, Result, abi::*, retry};
use std::{collections::HashSet, ffi::c_void, ptr};

unsafe extern "C" {
    fn sysctl(
        name: *mut i32,
        count: u32,
        out: *mut Kinfo,
        len: *mut usize,
        new: *mut c_void,
        new_len: usize,
    ) -> i32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcInfo {
    pub pid: i32,
    pub ppid: i32,
    pub start: (i64, i32),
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
                &mut out,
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
    }))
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
