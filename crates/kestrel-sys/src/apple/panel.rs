use super::{
    CfString, Id, Main,
    app::{flag, get, required, set},
    cf::{CfRef, CfStringTag},
    input::{boolean, integer},
    message::*,
    pool,
};
use crate::{Error, Result};
use std::path::PathBuf;

pub(super) const MODAL_OK: isize = 1;
const MAX_PATH_BYTES: usize = 1023;

fn validate_folder(text: &str) -> Result<PathBuf> {
    if !text.starts_with('/') || text.as_bytes().contains(&0) {
        return Err(Error::Invalid("folder"));
    }
    Ok(PathBuf::from(text))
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

pub fn save_file(_: &Main, name: &str) -> Result<Option<PathBuf>> {
    choose("저장", Some(CfString::new(name)?))
}

fn choose(prompt: &str, name: Option<CfString>) -> Result<Option<PathBuf>> {
    let prompt = CfString::new(prompt)?;
    pool(|_| {
        let panel = if let Some(name) = name {
            let panel = required(get(class(c"NSSavePanel")?, c"savePanel"))?;
            set(panel, c"setNameFieldStringValue:", name.as_ptr().as_ptr());
            panel
        } else {
            let panel = required(get(class(c"NSOpenPanel")?, c"openPanel"))?;
            flag(panel, c"setCanChooseFiles:", false);
            flag(panel, c"setCanChooseDirectories:", true);
            flag(panel, c"setAllowsMultipleSelection:", false);
            panel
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
    use crate::apple::app::object_arg;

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
