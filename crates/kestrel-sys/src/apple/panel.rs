use super::{
    CfString, Id, Main, Raw,
    app::{flag, get, object_arg, required, set},
    cf::{CfRef, CfStringTag},
    input::{boolean, integer, unsigned},
    message::*,
    pool,
};
use crate::{Error, Result};
use std::{
    mem::transmute,
    path::{Path, PathBuf},
};

pub(super) const MODAL_OK: isize = 1;
const MAX_PATH_BYTES: usize = 1023;
const MAX_FILES: usize = 50;

fn validate_folder(text: &str) -> Result<PathBuf> {
    if !text.starts_with('/') || text.as_bytes().contains(&0) {
        return Err(Error::Invalid("folder"));
    }
    Ok(PathBuf::from(text))
}

pub(super) fn object_at(array: Id, index: usize) -> Raw {
    type Send = unsafe extern "C-unwind" fn(Id, Id, usize) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(array, selector(c"objectAtIndex:"), index) }
}

pub(super) fn paths(urls: Id) -> Result<Vec<PathBuf>> {
    let count = unsigned(urls, c"count");
    if count > MAX_FILES {
        return Err(Error::Limit("files"));
    }
    let path = |index| {
        let url = required(object_at(urls, index))?;
        url_path(Id::new(get(url, c"filePathURL")).unwrap_or(url))
    };
    (0..count).map(path).collect()
}

fn url_path(url: Id) -> Result<PathBuf> {
    if !boolean(url, c"isFileURL") {
        return Err(Error::Invalid("folder"));
    }
    let raw = get(url, c"path");
    if raw.is_null() {
        return Err(Error::Invalid("folder"));
    }
    let text = unsafe { CfRef::<CfStringTag>::from_get(raw, "path") }?;
    let text = match text.to_utf8(MAX_PATH_BYTES) {
        Ok(text) => text,
        Err(Error::Limit(_) | Error::Invalid(_)) => return Err(Error::Invalid("folder")),
        Err(error) => return Err(error),
    };
    validate_folder(&text)
}

pub fn choose_folder(_: &Main, prompt: &str) -> Result<Option<PathBuf>> {
    choose(prompt, None)
}

pub fn choose_files(_: &Main, prompt: &str) -> Result<Vec<PathBuf>> {
    let prompt = CfString::new(prompt)?;
    pool(|_| {
        let panel = open_panel(true)?;
        set(panel, c"setPrompt:", prompt.as_ptr().as_ptr());
        if integer(panel, c"runModal") != MODAL_OK {
            return Ok(Vec::new());
        }
        paths(required(get(panel, c"URLs"))?)
    })
}

pub fn reveal(_: &Main, path: &Path) -> Result<()> {
    let path = CfString::new(path.to_str().ok_or(Error::Invalid("path"))?)?;
    pool(|_| {
        let url = class(c"NSURL")?;
        let url = required(object_arg(url, c"fileURLWithPath:", path.as_ptr()))?;
        let urls = required(object_arg(class(c"NSArray")?, c"arrayWithObject:", url))?;
        let workspace = required(get(class(c"NSWorkspace")?, c"sharedWorkspace"))?;
        set(
            workspace,
            c"activateFileViewerSelectingURLs:",
            urls.as_ptr(),
        );
        Ok(())
    })
}

pub fn save_file(_: &Main, prompt: &str, name: &str) -> Result<Option<PathBuf>> {
    choose(prompt, Some(CfString::new(name)?))
}

fn open_panel(files: bool) -> Result<Id> {
    let panel = required(get(class(c"NSOpenPanel")?, c"openPanel"))?;
    flag(panel, c"setCanChooseFiles:", files);
    flag(panel, c"setCanChooseDirectories:", !files);
    flag(panel, c"setAllowsMultipleSelection:", files);
    Ok(panel)
}

fn choose(prompt: &str, name: Option<CfString>) -> Result<Option<PathBuf>> {
    let prompt = CfString::new(prompt)?;
    pool(|_| {
        let panel = if let Some(name) = name {
            let panel = required(get(class(c"NSSavePanel")?, c"savePanel"))?;
            set(panel, c"setNameFieldStringValue:", name.as_ptr().as_ptr());
            panel
        } else {
            open_panel(false)?
        };
        flag(panel, c"setCanCreateDirectories:", true);
        set(panel, c"setPrompt:", prompt.as_ptr().as_ptr());
        if integer(panel, c"runModal") != MODAL_OK {
            return Ok(None);
        }
        let url = Id::new(get(panel, c"URL")).ok_or(Error::Invalid("folder"))?;
        url_path(url).map(Some)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_absolute_paths_without_nul() {
        for good in ["/", "/tmp/볼트"] {
            assert_eq!(validate_folder(good), Ok(PathBuf::from(good)));
        }
        for bad in ["", "rel/path", "./vault", "vault", "/tmp/a\0b"] {
            assert_eq!(
                validate_folder(bad),
                Err(Error::Invalid("folder")),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn only_file_addresses_of_bounded_length_become_folders() {
        pool(|_| {
            let url = |make, text: &str| {
                let text = CfString::new(text).unwrap();
                let class = class(c"NSURL").unwrap();
                required(object_arg(class, make, text.as_ptr())).unwrap()
            };
            let refused = || Err(Error::Invalid("folder"));
            let web = url(c"URLWithString:", "https://example.com/vault");
            assert_eq!(url_path(web), refused());
            for (bytes, fits) in [
                (18, true),
                (MAX_PATH_BYTES, true),
                (MAX_PATH_BYTES + 1, false),
            ] {
                let path = format!("/{}", "a".repeat(bytes - 1));
                let expected = if fits {
                    Ok(PathBuf::from(&path))
                } else {
                    refused()
                };
                let made = url(c"fileURLWithPath:", &path);
                assert_eq!(url_path(made), expected, "{bytes}");
            }
        })
    }
}
