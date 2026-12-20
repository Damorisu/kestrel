use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

#[cfg(not(target_os = "macos"))]
compile_error!("xtask opens files with macOS open(2) flags");

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const HEAD_BYTES: u64 = 256;
const MACOS_O_NONBLOCK: i32 = 0x0000_0004;
pub(crate) const MACOS_O_NOFOLLOW_ANY: i32 = 0x2000_0000;

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Entry {
    pub path: PathBuf,
    pub link: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Text {
    Read(String),
    NotUtf8,
    Unwanted,
}

const ASCII_FOLDS: [(char, &str); 11] = [
    ('ß', "ss"),
    ('ẞ', "ss"),
    ('ſ', "s"),
    ('K', "k"),
    ('ﬀ', "ff"),
    ('ﬁ', "fi"),
    ('ﬂ', "fl"),
    ('ﬃ', "ffi"),
    ('ﬄ', "ffl"),
    ('ﬅ', "st"),
    ('ﬆ', "st"),
];

pub fn folded(name: &str) -> String {
    let mut result = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_ascii() {
            result.push(ch.to_ascii_lowercase());
        } else if let Some((_, replacement)) = ASCII_FOLDS.iter().find(|(source, _)| *source == ch)
        {
            result.push_str(replacement);
        } else {
            result.push(ch);
        }
    }
    result
}

pub fn tool_folder(name: &str) -> bool {
    matches!(name, "target" | ".runs" | ".shots")
}

fn skipped(name: &str, root_dir: bool) -> bool {
    folded(name) == ".git" || (root_dir && tool_folder(name))
}

pub fn list(root: &Path) -> io::Result<Vec<Entry>> {
    let mut found = Vec::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        for entry in fs::read_dir(root.join(&relative))? {
            let entry = entry?;
            let name = entry.file_name();
            let kind = entry.file_type()?;
            let root_dir = kind.is_dir() && relative.as_os_str().is_empty();
            if name.to_str().is_some_and(|name| skipped(name, root_dir))
                || (kind.is_file() && name == ".DS_Store")
            {
                continue;
            }
            if kind.is_dir() {
                pending.push(relative.join(&name));
            } else if kind.is_file() || kind.is_symlink() {
                found.push(Entry {
                    path: relative.join(&name),
                    link: kind.is_symlink(),
                });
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
    let bytes = read_rest(file, bytes, limit)?;
    Ok(String::from_utf8(bytes).map_or(Text::NotUtf8, Text::Read))
}

pub fn bytes(root: &Path, relative: &Path) -> io::Result<Vec<u8>> {
    read_rest(open_inside(root, relative)?, Vec::new(), MAX_FILE_BYTES)
}

fn read_rest(file: File, mut bytes: Vec<u8>, limit: u64) -> io::Result<Vec<u8>> {
    let remaining = (limit + 1).saturating_sub(bytes.len() as u64);
    file.take(remaining).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other(format!("larger than {limit} bytes")));
    }
    Ok(bytes)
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
    use super::{Text, folded, list, read, read_within, skipped};

    #[test]
    fn full_case_folds_to_ascii() {
        assert_eq!(
            folded("A-ß-ẞ-ſ-K-ﬀ-ﬁ-ﬂ-ﬃ-ﬄ-ﬅ-ﬆ-Z"),
            "a-ss-ss-s-k-ff-fi-fl-ffi-ffl-st-st-z"
        );
        assert!(!skipped(".ſhots", true));
    }

    #[test]
    fn distinct_names_stay_distinct() {
        for name in [".g\u{200d}it", ".g\u{ad}it", ".gİt"] {
            assert_eq!(folded(name), name);
            assert!(!skipped(name, true));
        }
    }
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
    fn walks_sorted_skips_tool_folders_and_marks_links() {
        let root = scratch("files");
        for dir in [
            "b", "a/c", ".git", "a/.GiT", "target", ".runs", ".shots", "a/target", "a/.runs",
            "a/.shots",
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        for file in [
            "b/z.rs",
            "a/c/y.rs",
            "a/x.toml",
            ".git/config",
            "a/.GiT/config",
            ".runs/r",
            ".shots/s",
            "a/.runs/r",
            "a/.shots/s",
            "target/t.rs",
            "a/target/u.rs",
        ] {
            fs::write(root.join(file), "").unwrap();
        }
        fs::write(root.join(".DS_Store"), "").unwrap();
        symlink(root.join("b"), root.join("linked")).unwrap();
        let found: Vec<(String, bool)> = list(&root)
            .unwrap()
            .into_iter()
            .map(|entry| (entry.path.display().to_string(), entry.link))
            .collect();
        let expected = [
            ("a/.runs/r", false),
            ("a/.shots/s", false),
            ("a/c/y.rs", false),
            ("a/target/u.rs", false),
            ("a/x.toml", false),
            ("b/z.rs", false),
            ("linked", true),
        ]
        .map(|(path, link)| (path.to_string(), link));
        assert_eq!(found, expected);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn skips_git_files_and_links_but_keeps_similar_names() {
        let root = scratch("git-entries");
        for dir in ["nested", "mixed", "linked"] {
            fs::create_dir(root.join(dir)).unwrap();
        }
        let kept = [".git2", ".gitignore", "my.git", "target"];
        for file in [".git", "nested/.git", "mixed/.GiT"]
            .into_iter()
            .chain(kept)
        {
            fs::write(root.join(file), "").unwrap();
        }
        symlink("missing", root.join("linked/.git")).unwrap();
        let paths: Vec<_> = list(&root)
            .unwrap()
            .into_iter()
            .map(|entry| entry.path)
            .collect();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(paths, kept.map(PathBuf::from));
    }

    #[test]
    fn walks_folded_root_tool_names() {
        let root = scratch("folded-tools");
        for dir in ["Target", ".RUNS", ".ſhots"] {
            fs::create_dir(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("file"), "").unwrap();
        }
        assert_eq!(list(&root).unwrap().len(), 3);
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
