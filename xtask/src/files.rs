use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

#[cfg(not(target_os = "macos"))]
compile_error!("xtask opens files with macOS open(2) flags");

const SKIPPED_NAMES: &[&str] = &[".git", "target", ".runs", ".shots", ".DS_Store"];
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const HEAD_BYTES: u64 = 256;
const MACOS_O_NONBLOCK: i32 = 0x0000_0004;
const MACOS_O_NOFOLLOW_ANY: i32 = 0x2000_0000;

#[derive(Debug, PartialEq, Eq)]
pub enum Text {
    Read(String),
    NotUtf8,
    Unwanted,
}

pub fn list(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        for entry in fs::read_dir(root.join(&relative))? {
            let entry = entry?;
            let name = entry.file_name();
            if SKIPPED_NAMES.iter().any(|skipped| name == *skipped) {
                continue;
            }
            let kind = entry.file_type()?;
            if kind.is_dir() {
                pending.push(relative.join(&name));
            } else if kind.is_file() {
                found.push(relative.join(&name));
            }
        }
    }
    found.sort();
    Ok(found)
}

pub fn read(root: &Path, relative: &Path, wanted: impl FnOnce(&[u8]) -> bool) -> io::Result<Text> {
    read_within(root, relative, MAX_FILE_BYTES, wanted)
}

fn read_within(
    root: &Path,
    relative: &Path,
    limit: u64,
    wanted: impl FnOnce(&[u8]) -> bool,
) -> io::Result<Text> {
    let mut file = open_inside(root, relative)?;
    let mut bytes = Vec::new();
    (&mut file)
        .take(HEAD_BYTES.min(limit + 1))
        .read_to_end(&mut bytes)?;
    if !wanted(&bytes) {
        return Ok(Text::Unwanted);
    }
    let remaining = (limit + 1).saturating_sub(bytes.len() as u64);
    file.take(remaining).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other(format!("larger than {limit} bytes")));
    }
    Ok(String::from_utf8(bytes).map_or(Text::NotUtf8, Text::Read))
}

fn open_inside(root: &Path, relative: &Path) -> io::Result<File> {
    let path = root.join(relative);
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(MACOS_O_NOFOLLOW_ANY | MACOS_O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::{Text, list, read, read_within};
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("xtask-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root.canonicalize().unwrap()
    }

    #[test]
    fn walks_sorted_and_skips_tool_folders_and_links() {
        let root = scratch("files");
        for dir in ["b", "a/c", ".git", "target", ".runs", "a/target"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        for file in [
            "b/z.rs",
            "a/c/y.rs",
            "a/x.toml",
            ".git/config",
            "target/t.rs",
            "a/target/u.rs",
        ] {
            fs::write(root.join(file), "").unwrap();
        }
        fs::write(root.join(".DS_Store"), "").unwrap();
        symlink(root.join("b"), root.join("linked")).unwrap();
        let found = list(&root).unwrap();
        let expected: Vec<PathBuf> = ["a/c/y.rs", "a/x.toml", "b/z.rs"]
            .iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(found, expected);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reads_are_capped_and_classified() {
        let root = scratch("read");
        fs::write(root.join("big.rs"), "0123456789").unwrap();
        fs::write(root.join("bin.rs"), [0xff, 0xfe]).unwrap();
        let all = |_: &[u8]| true;
        assert!(read_within(&root, Path::new("big.rs"), 9, all).is_err());
        assert_eq!(
            read_within(&root, Path::new("big.rs"), 10, all).unwrap(),
            Text::Read("0123456789".to_string())
        );
        assert_eq!(
            read(&root, Path::new("bin.rs"), all).unwrap(),
            Text::NotUtf8
        );
        assert_eq!(
            read(&root, Path::new("big.rs"), |head| head.starts_with(b"#!")).unwrap(),
            Text::Unwanted
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn links_anywhere_in_the_path_are_refused() {
        let root = scratch("links");
        let outside = scratch("outside");
        fs::write(outside.join("secret.rs"), "// outside\n").unwrap();
        fs::create_dir_all(root.join("dir")).unwrap();
        symlink(outside.join("secret.rs"), root.join("dir/file.rs")).unwrap();
        symlink(&outside, root.join("linked")).unwrap();
        let all = |_: &[u8]| true;
        assert!(read(&root, Path::new("dir/file.rs"), all).is_err());
        assert!(read(&root, Path::new("linked/secret.rs"), all).is_err());
        fs::remove_dir_all(&root).unwrap();
        fs::remove_dir_all(&outside).unwrap();
    }
}
