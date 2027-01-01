use super::{
    Shell,
    notes::{Failure, reason},
    regions::Area,
};
use crate::note::{Notes, shorten};
use kestrel_macos::{Client, Result};
use kestrel_text::hangul::to_nfc;
use kestrel_ui::{Edit, Event, Measure, Point, PointerButton, PointerEvent, PointerKind, Role};
use kestrel_vault::{Error, MAX_ATTACHMENT, linked};
use std::path::{Path, PathBuf};

const LARGE: &str = "200 MB를 넘는 파일은 첨부할 수 없습니다";
const _: () = assert!(MAX_ATTACHMENT == 200_000_000);

fn why(error: &Error) -> &'static str {
    match error {
        Error::Limit("attachment") => LARGE,
        Error::Invalid("attachment") => "폴더나 링크는 첨부할 수 없습니다",
        Error::Missing => "첨부할 파일을 찾을 수 없습니다",
        Error::File(_) => "첨부할 파일을 읽거나 쓰지 못했습니다",
        error => reason(error),
    }
}

fn name(file: &Path) -> String {
    let name = file.file_name().unwrap_or(file.as_os_str());
    shorten(&name.to_string_lossy())
}

impl Shell {
    pub(super) fn can_attach(&self) -> bool {
        let takes = self.notes.as_ref().is_some_and(Notes::takes_files);
        takes && self.note().is_some() && !self.is_moving()
    }

    fn inside(&self, file: &Path) -> Option<String> {
        let same = |path: &Path| path.to_str().map(|path| to_nfc(path).into_owned());
        let (file, vault) = (same(file)?, same(self.vault.as_ref()?)?);
        let path = Path::new(&file).strip_prefix(vault).ok()?.to_str()?;
        let linkable = !path.contains(['[', ']', '|', '#', '^', '%']);
        let held = linkable && self.notes.as_ref()?.holds(path);
        held.then(|| path.to_owned())
    }

    pub(super) fn attach(
        &mut self,
        files: &[PathBuf],
        at: Option<Point>,
        measure: &dyn Measure,
    ) -> Result<()> {
        if !self.can_attach() {
            return Ok(());
        }
        self.show_palette(false, measure)?;
        let (mut links, mut failed) = (Vec::new(), None);
        for file in files {
            let Some(notes) = self.notes.as_ref() else {
                return Ok(());
            };
            let placed = self.inside(file).map_or_else(|| notes.attach(file), Ok);
            match placed {
                Ok(path) => links.push(linked(&path)),
                Err(error) => {
                    failed.get_or_insert_with(|| format!("{}: {}", why(&error), name(file)));
                }
            }
        }
        if !links.is_empty() {
            self.write_links(&links.join("\n"), at, measure)?;
            self.rescan()?;
        }
        match (failed, files) {
            (Some(failed), _) => self.warn(failed),
            (None, [file]) => {
                self.notice = Some((Role::Focus, format!("첨부했습니다: {}", name(file))));
            }
            (None, _) => {
                let told = format!("파일 {}개를 첨부했습니다", files.len());
                self.notice = Some((Role::Focus, told));
            }
        }
        Ok(())
    }

    fn write_links(&mut self, text: &str, at: Option<Point>, measure: &dyn Measure) -> Result<()> {
        if self.note().is_some_and(|note| note.reading) {
            let Some(note) = self.note_mut() else {
                return Ok(());
            };
            let old = note.editor.text();
            let gap = match old {
                "" => "",
                old if old.ends_with("\n\n") => "",
                old if old.ends_with('\n') => "\n",
                _ => "\n\n",
            };
            let (end, text) = (old.len(), format!("{gap}{text}\n"));
            let put = note.rewrite(end..end, &text);
            note.show(end)?;
            return Ok(self.tell(put.map_err(Failure::Note))?);
        }
        self.place_focus(Area::Page, measure)?;
        if let Some(at) = at.filter(|at| self.is_on_page(*at)) {
            for kind in [PointerKind::Down, PointerKind::Up] {
                let event = PointerEvent::new(kind, at, Some(PointerButton::Left), 1)?;
                self.event(Event::Pointer(event), measure)?;
            }
        }
        let text = text.to_owned();
        let insert = Edit::Insert {
            text,
            replace: None,
        };
        self.event(Event::Edit(insert), measure)?;
        Ok(())
    }

    fn is_on_page(&self, at: Point) -> bool {
        let size = self.size.get();
        let regions = size.and_then(|size| self.regions(&self.panes, size).ok());
        regions.is_some_and(|regions| regions.get(Area::Page).contains(at))
    }

    pub(super) fn reveal_linked(&mut self, target: &str, wiki: bool) -> bool {
        let from = self.note().map_or("", |note| &note.path);
        let notes = self.notes.as_ref().filter(|notes| notes.takes_files());
        let found = notes.and_then(|notes| notes.locate(from, target, wiki));
        let Some((found, vault)) = found.zip(self.vault.as_ref()) else {
            return false;
        };
        self.revealed = Some(vault.join(found));
        true
    }
}
