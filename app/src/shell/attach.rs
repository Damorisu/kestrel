use super::{
    Shell,
    notes::{Failure, Outcome, reason},
    regions::Area,
};
use crate::note::{Notes, shorten};
use kestrel_macos::{Client, Result};
use kestrel_text::hangul::to_nfc;
use kestrel_ui::{Event, Id, Measure, Point, PointerButton, PointerEvent, PointerKind, Role};
use kestrel_vault::{Error, MAX_ATTACHMENT, linked};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

pub(super) const SOON: Duration = Duration::from_millis(100);
const LARGE: &str = "200 MB를 넘는 파일은 첨부할 수 없습니다";
const UNLINKED: &str = "파일은 복사했지만 링크를 적지 못했습니다";
const _: () = assert!(MAX_ATTACHMENT == 200_000_000);

pub(super) struct Copying {
    pub(super) note: Id,
    pub(super) files: Vec<PathBuf>,
    pub(super) done: usize,
    pub(super) links: Vec<String>,
    pub(super) failed: Option<String>,
    pub(super) told: Receiver<std::result::Result<String, Error>>,
}

fn why(error: &Error) -> &'static str {
    match error {
        Error::Limit("attachment") => LARGE,
        Error::Invalid("attachment") => "폴더나 링크는 첨부할 수 없습니다",
        Error::Missing => "첨부할 파일을 찾을 수 없습니다",
        Error::File(_) | Error::Changed => "첨부할 파일을 읽거나 쓰지 못했습니다",
        error => reason(error),
    }
}

fn name(file: &Path) -> String {
    let name = file.file_name().unwrap_or(file.as_os_str());
    shorten(&name.to_string_lossy())
}

impl Copying {
    fn take(&mut self, placed: std::result::Result<String, Error>) {
        match placed {
            Ok(path) => self.links.push(linked(&path)),
            Err(error) => self.fail(&error),
        }
        self.done += 1;
    }

    fn fail(&mut self, error: &Error) {
        let file = self
            .files
            .get(self.done)
            .map_or_else(String::new, |f| name(f));
        self.failed
            .get_or_insert_with(|| format!("{}: {file}", why(error)));
    }

    fn progress(&self) -> String {
        format!("첨부하는 중… {}/{}", self.done, self.files.len())
    }

    fn result(mut self) -> (Role, String) {
        if self.done < self.files.len() {
            self.fail(&Error::Changed);
        }
        match (self.failed, self.files.as_slice()) {
            (Some(failed), _) => (Role::Danger, failed),
            (None, [file]) => (Role::Focus, format!("첨부했습니다: {}", name(file))),
            (None, files) => (
                Role::Focus,
                format!("파일 {}개를 첨부했습니다", files.len()),
            ),
        }
    }
}

impl Shell {
    pub(super) fn can_attach(&self) -> bool {
        let takes = self.notes.as_ref().is_some_and(Notes::takes_files);
        let busy = self.is_moving() || self.copying.is_some();
        takes && self.note().is_some() && !busy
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
        files: Vec<PathBuf>,
        at: Option<Point>,
        measure: &dyn Measure,
    ) -> Result<()> {
        let note = self.note().filter(|_| self.can_attach());
        let Some((note, reading)) = note.map(|note| (note.id, note.reading)) else {
            return Ok(());
        };
        self.show_palette(false, measure)?;
        if !reading {
            self.aim(at, measure)?;
        }
        let sources = files.iter().map(|file| (file.clone(), self.inside(file)));
        let sources = sources.collect();
        let told = self.notes.as_ref().map(|notes| notes.attach(sources));
        match told.transpose() {
            Ok(told) => {
                self.copying = told.map(|told| Copying {
                    note,
                    files,
                    done: 0,
                    links: Vec::new(),
                    failed: None,
                    told,
                });
            }
            Err(error) => self.warn(why(&error)),
        }
        self.finish_copy(SOON)?;
        Ok(())
    }

    pub(super) fn finish_copy(&mut self, wait: Duration) -> kestrel_ui::Result<bool> {
        let Some(mut copying) = self.copying.take() else {
            return Ok(false);
        };
        let (until, before) = (Instant::now() + wait, copying.done);
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match copying.told.recv_timeout(left) {
                Ok(placed) => copying.take(placed),
                Err(RecvTimeoutError::Timeout) => {
                    let changed = copying.done != before || self.notice.is_none();
                    self.notice = Some((Role::Focus, copying.progress()));
                    self.copying = Some(copying);
                    return Ok(changed);
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        let wrote = self.write_links(copying.note, &copying.links);
        self.rescan()?;
        match wrote {
            Ok(()) => self.notice = Some(copying.result()),
            Err(Failure::Note(error)) => {
                let why = match error {
                    Error::Missing => "노트가 닫혔습니다",
                    error => reason(&error),
                };
                self.warn(format!("{UNLINKED} · {why}"));
            }
            Err(Failure::Ui(error)) => return Err(error),
        }
        Ok(true)
    }

    fn aim(&mut self, at: Option<Point>, measure: &dyn Measure) -> Result<()> {
        self.place_focus(Area::Page, measure)?;
        if let Some(at) = at.filter(|at| self.is_on_page(*at)) {
            for kind in [PointerKind::Down, PointerKind::Up] {
                let event = PointerEvent::new(kind, at, Some(PointerButton::Left), 1)?;
                self.event(Event::Pointer(event), measure)?;
            }
        }
        Ok(())
    }

    fn write_links(&mut self, id: Id, links: &[String]) -> Outcome<()> {
        if links.is_empty() {
            return Ok(());
        }
        let notes = self.notes.as_mut();
        let note = notes.and_then(|notes| notes.get_mut(Some(id)));
        let note = note.ok_or(Error::Missing)?;
        let links = links.join("\n");
        if !note.reading {
            let chosen = note.editor.selection();
            let end = chosen.start + links.len();
            note.show(chosen.end)?;
            note.rewrite(chosen, &links)?;
            return Ok(note.show(end)?);
        }
        let old = note.editor.text();
        let gap = match old {
            "" => "",
            old if old.ends_with("\n\n") => "",
            old if old.ends_with('\n') => "\n",
            _ => "\n\n",
        };
        let (end, text) = (old.len(), format!("{gap}{links}\n"));
        note.rewrite(end..end, &text)?;
        Ok(note.show(end)?)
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
