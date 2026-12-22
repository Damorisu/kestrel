use crate::Error;
use kestrel_base::atomic;
use kestrel_sys::fs::{Dir, Kind};
use std::ffi::OsStr;
use std::io;
use std::path::{self, Path};

pub(crate) fn write_png(
    target: &OsStr,
    encode: impl FnOnce() -> Result<Vec<u8>, Error>,
) -> Result<(), Error> {
    let target = path::absolute(target).map_err(|_| Error::Output("current directory"))?;
    let (Some(parent), Some(name)) = (target.parent(), target.file_name()) else {
        return Err(Error::Output("target name"));
    };
    let name = Path::new(name);
    let parent = Dir::open(parent).map_err(|_| Error::Output("open parent"))?;
    let bytes = encode()?;
    match parent.metadata(name) {
        Ok(meta) if meta.kind == Kind::File => {}
        Ok(_) => return Err(Error::Output("target kind")),
        Err(kestrel_sys::Error::Os { errno, .. })
            if io::Error::from_raw_os_error(errno).kind() == io::ErrorKind::NotFound => {}
        Err(_) => return Err(Error::Output("target metadata")),
    }
    atomic::write(&parent, name, &bytes).map_err(map_write_error)
}

fn map_write_error(err: kestrel_base::Error) -> Error {
    match err {
        kestrel_base::Error::Invalid(_) => Error::Output("write invalid"),
        kestrel_base::Error::Limit(_) => Error::Output("write limit"),
        kestrel_base::Error::Sys(_) => Error::Output("write sys"),
        kestrel_base::Error::Io(_) => Error::Output("write io"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn encoding_failure_preserves_target_and_success_uses_original_parent() {
        struct TempDir(std::path::PathBuf);
        impl Drop for TempDir {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let folder = std::env::temp_dir().join(format!("kestrel-output-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let guard = TempDir(folder);
        let folder = &guard.0;
        let existing = folder.join("keep.png");
        fs::write(&existing, b"original").unwrap();
        for name in ["keep.png", "fresh.png"] {
            let failed = write_png(folder.join(name).as_os_str(), || {
                Err(Error::Output("injected"))
            });
            assert_eq!(failed, Err(Error::Output("injected")));
        }
        let missing = write_png(folder.join("absent/out.png").as_os_str(), || {
            Err(Error::Output("injected"))
        });
        assert_eq!(missing, Err(Error::Output("open parent")));
        assert_eq!(fs::read(&existing).unwrap(), b"original");
        assert_eq!(fs::read_dir(folder).unwrap().count(), 1);

        let parent = folder.join("parent");
        let moved = folder.join("moved");
        fs::create_dir(&parent).unwrap();
        let target = parent.join("test.png");
        write_png(target.as_os_str(), || {
            fs::rename(&parent, &moved).unwrap();
            fs::create_dir(&parent).unwrap();
            fs::create_dir(&target).unwrap();
            Ok(b"encoded".to_vec())
        })
        .unwrap();
        assert!(target.is_dir());
        assert_eq!(fs::read(moved.join("test.png")).unwrap(), b"encoded");
        assert_eq!(fs::read_dir(moved).unwrap().count(), 1);
    }
}
