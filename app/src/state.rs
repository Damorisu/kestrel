use kestrel_base::atomic;
use kestrel_sys::fs::{Dir, ensure_private_dir};
use kestrel_vault::{Vault, title_from};
use std::ffi::OsStr;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

const VAULT: &str = "vault";
const UNSAVED: &str = "unsaved";
const MAX_PATH_BYTES: u64 = 1024;

fn folder(home: &Path) -> Option<Dir> {
    let home = Dir::open(home).ok()?;
    let own = ensure_private_dir(&home, Path::new(".kestrel")).ok()?;
    ensure_private_dir(&own, Path::new("app")).ok()
}

pub(crate) fn last_vault(home: &Path) -> Option<PathBuf> {
    let own = Dir::open(&home.join(".kestrel/app")).ok()?;
    let file = own.open_file(Path::new(VAULT)).ok()?;
    let mut path = Vec::new();
    file.take(MAX_PATH_BYTES).read_to_end(&mut path).ok()?;
    let path = PathBuf::from(OsStr::from_bytes(&path));
    path.is_absolute().then_some(path)
}

pub(crate) fn remember_vault(home: &Path, vault: &Path) -> Option<()> {
    let bytes = vault.as_os_str().as_bytes();
    atomic::write(&folder(home)?, Path::new(VAULT), bytes).ok()
}

pub(crate) fn keep_unsaved(home: &Path, title: &str, text: &str) -> Option<()> {
    ensure_private_dir(&folder(home)?, Path::new(UNSAVED)).ok()?;
    let kept = Vault::open(&home.join(".kestrel/app").join(UNSAVED)).ok()?;
    let path = kept.create("", &title_from(title, "")).ok()?;
    kept.save(&path, "", text).ok()
}

pub(crate) fn has_unsaved(home: &Path) -> bool {
    let kept = Vault::open(&home.join(".kestrel/app").join(UNSAVED));
    kept.and_then(|kept| kept.scan())
        .is_ok_and(|notes| !notes.is_empty())
}
