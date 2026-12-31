use crate::{
    Error,
    page::{Figure, Format},
};
use kestrel_base::atomic;
use kestrel_sys::fs::{Dir, Kind};
use std::ffi::OsStr;
use std::io;
use std::path::{self, Path};

use kestrel_macos::Renderer;
use kestrel_ui::{Builder, Command, Measure, Mode, Role, Size, Theme};
use std::rc::Rc;

const TOO_BIG: &str = "그림이 너무 커서 PNG로 내보낼 수 없습니다. SVG로 내보내세요";

pub(crate) struct Export {
    pub(crate) name: Option<String>,
    picture: Rc<kestrel_diagram::Picture>,
    format: Format,
}

impl Export {
    pub(crate) fn new(title: &str, figure: &Figure, index: Option<usize>, format: Format) -> Self {
        let ext = match format {
            Format::Png => "png",
            Format::Svg => "svg",
        };
        let number = index.map_or_else(String::new, |n| format!(" {n}"));
        let suffix = format!(" {}{number}.{ext}", figure.kind);
        let mut name: String = title
            .chars()
            .take(100 - suffix.chars().count())
            .map(|c| {
                if c.is_control() || matches!(c, '/' | ':') {
                    '-'
                } else {
                    c
                }
            })
            .collect();
        name.push_str(&suffix);
        Self {
            name: Some(name),
            picture: Rc::clone(&figure.picture),
            format,
        }
    }
    pub(crate) fn write(
        &self,
        path: &Path,
        dark: bool,
        measure: &dyn Measure,
    ) -> Result<String, String> {
        let theme = Theme::new(if dark { Mode::Dark } else { Mode::Light });
        write_file(path.as_os_str(), || match self.format {
            Format::Svg => Ok(self.picture.svg(theme).into_bytes()),
            Format::Png => self.png(theme, measure),
        })
        .map_err(|err| match err {
            Error::Output(TOO_BIG) => TOO_BIG.to_owned(),
            Error::Output(_) => "저장할 위치와 쓰기 권한을 확인하세요".to_owned(),
            _ => err.to_string(),
        })?;
        Ok(path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned())
    }

    fn png(&self, theme: Theme, measure: &dyn Measure) -> Result<Vec<u8>, Error> {
        let size = self.picture.size();
        let size = Size::new(size.w().ceil(), size.h().ceil()).map_err(Error::Ui)?;
        Renderer::picture_scale(size).map_err(|_| Error::Output(TOO_BIG))?;
        let area = size.rect();
        let mut out = Builder::for_export(size).map_err(Error::Ui)?;
        out.push(Command::Fill {
            rect: area,
            radius: 0.,
            color: theme.color(Role::Background),
        })
        .map_err(Error::Ui)?;
        self.picture
            .draw(area, area, theme, measure, &mut out)
            .map_err(|err| match err {
                kestrel_ui::Error::Limit(_) => Error::Output(TOO_BIG),
                _ => Error::Ui(err),
            })?;

        let list = out.finish().map_err(Error::Ui)?;
        Renderer::new()
            .and_then(|mut r| r.picture_png(&list))
            .map_err(crate::map_macos_error)
    }
}
pub(crate) fn write_file(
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
            let failed = write_file(folder.join(name).as_os_str(), || {
                Err(Error::Output("injected"))
            });
            assert_eq!(failed, Err(Error::Output("injected")));
        }
        let missing = write_file(folder.join("absent/out.png").as_os_str(), || {
            Err(Error::Output("injected"))
        });
        assert_eq!(missing, Err(Error::Output("open parent")));
        assert_eq!(fs::read(&existing).unwrap(), b"original");
        assert_eq!(fs::read_dir(folder).unwrap().count(), 1);

        let parent = folder.join("parent");
        let moved = folder.join("moved");
        fs::create_dir(&parent).unwrap();
        let target = parent.join("test.png");
        write_file(target.as_os_str(), || {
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
