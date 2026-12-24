use crate::state::{ROOT, private};
use kestrel_base::time::DateTime;
use std::fmt::Arguments;
use std::fs::{File, OpenOptions, rename};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const MAX_BYTES: u64 = 1 << 20;

pub(super) struct Log {
    path: PathBuf,
    file: File,
    bytes: u64,
}

pub(crate) fn file(home: &Path) -> Option<File> {
    private(home, "logs").ok()?;
    append(&path(home)).ok()
}

pub(crate) fn path(home: &Path) -> PathBuf {
    home.join(ROOT).join("logs").join("daemon.log")
}

fn append(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.append(true).create(true).mode(0o600).open(path)
}

impl Log {
    pub(super) fn open(home: &Path) -> Option<Self> {
        let file = file(home)?;
        let bytes = file.metadata().ok()?.len();
        let path = path(home);
        Some(Self { path, file, bytes })
    }

    pub(super) fn note(&mut self, text: Arguments<'_>) {
        let at = DateTime::now_utc().and_then(|at| at.to_rfc3339());
        let line = format!("{} {text}\n", at.unwrap_or_default());
        if self.bytes >= MAX_BYTES {
            let _ = self.turn();
        }
        if self.file.write_all(line.as_bytes()).is_ok() {
            self.bytes += line.len() as u64;
        }
    }

    fn turn(&mut self) -> io::Result<()> {
        rename(&self.path, self.path.with_extension("old.log"))?;
        self.file = append(&self.path)?;
        self.bytes = 0;
        Ok(())
    }
}
