use kestrel_base::{atomic, hash::fnv1a64};
use kestrel_sys::fs::{Dir, ensure_private_dir};
use kestrel_vault::{Vault, title_from};
use std::ffi::OsStr;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

pub(crate) const ROOT: &str = ".kestrel";
const VAULT: &str = "vault";
const UNSAVED: &str = "unsaved";
const LAYOUTS: &str = "layouts";
const MAX_PATH_BYTES: u64 = 1024;
const MAX_LAYOUT_BYTES: u64 = 512;

pub(crate) fn private(home: &Path, name: &str) -> Result<Dir, kestrel_sys::Error> {
    let own = ensure_private_dir(&Dir::open(home)?, Path::new(ROOT))?;
    ensure_private_dir(&own, Path::new(name))
}

fn folder(home: &Path) -> Option<Dir> {
    private(home, "app").ok()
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

fn layout_name(vault: &Path) -> PathBuf {
    PathBuf::from(format!("{:016x}", fnv1a64(vault.as_os_str().as_bytes())))
}

pub(crate) fn layout(home: &Path, vault: &Path) -> Option<String> {
    let layouts = Dir::open(&home.join(".kestrel/app").join(LAYOUTS)).ok()?;
    let file = layouts.open_file(&layout_name(vault)).ok()?;
    let mut text = String::new();
    file.take(MAX_LAYOUT_BYTES).read_to_string(&mut text).ok()?;
    Some(text)
}

pub(crate) fn remember_layout(home: &Path, vault: &Path, layout: &str) -> Option<()> {
    let layouts = ensure_private_dir(&folder(home)?, Path::new(LAYOUTS)).ok()?;
    atomic::write(&layouts, &layout_name(vault), layout.as_bytes()).ok()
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
