use super::notes::reason;
use super::places::{FIRST, Purpose, row};
use super::{Palette, Shell, regions::Area};
use crate::note::{Notes, shorten};
use kestrel_proto::{Excerpt, MAX_ATTACHED, MAX_EXCERPTS};
use kestrel_ui::{Id, Measure, Result, Row};
use kestrel_vault::Error;

const WHOLE: &str = "노트 전체";
const ALIKE: &str = "비슷한 제목이 여럿이라 붙일 수 없습니다. 제목을 그대로 적으세요";
const TOO_MANY: &str = "노트는 한 번에 16개까지 붙일 수 있습니다";

impl Shell {
    pub(super) fn read_cited(&mut self) {
        let version = self.notes.as_ref().map_or(0, |notes| notes.version);
        let Some(talk) = self.talk() else {
            return;
        };
        let seen = Some((talk.composer.version(), version));
        if talk.read == seen {
            return;
        }
        let text = talk.composer.text();
        let cited = self.notes.as_ref().map(|notes| notes.cited(text));
        if let Some(talk) = self.talk_mut() {
            talk.cited = cited.unwrap_or_default();
            talk.read = seen;
        }
    }

    pub(super) fn ask_cited(&mut self, measure: &dyn Measure) -> Result<()> {
        if let Some(note) = self.note().map(|note| note.id) {
            return self.ask_part(note, measure);
        }
        let rows = self.notes.as_ref().map_or_else(Vec::new, Notes::note_rows);
        let palette = Palette::new(rows, "붙일 노트 찾기")?;
        self.ask(Purpose::Cite, palette, measure)
    }

    pub(super) fn ask_part(&mut self, note: Id, measure: &dyn Measure) -> Result<()> {
        let places = self.notes.as_ref().map(|notes| notes.places(note));
        let places = match places.transpose() {
            Ok(places) => places.unwrap_or_default(),
            Err(error) => {
                self.warn(reason(&error));
                return Ok(());
            }
        };
        if places.is_empty() {
            return self.cite(note, "", measure);
        }
        let mut rows = vec![row(Id(FIRST), WHOLE, true)];
        let mut names = vec![String::new()];
        for ((level, title), id) in places.into_iter().zip(FIRST + 1..) {
            rows.push(Row {
                detail: format!("제목 {level}"),
                ..row(Id(id), shorten(&title), true)
            });
            names.push(title);
        }
        let palette = Palette::new(rows, "붙일 부분 고르기")?;
        self.ask(Purpose::Part(note, names), palette, measure)
    }

    pub(super) fn cite(&mut self, note: Id, place: &str, measure: &dyn Measure) -> Result<()> {
        let link = self.notes.as_ref().and_then(|notes| notes.link_to(note));
        let Some(link) = link else {
            self.warn("이름에 [ ] | #가 든 노트는 붙일 수 없습니다");
            return Ok(());
        };
        if self.talk().is_none() {
            self.new_agent(measure)?;
        }
        if let Some(talk) = self.talk_mut() {
            talk.cite(&match place {
                "" => link,
                place => format!("{link}#{place}"),
            })?;
        }
        self.place_focus(Area::Composer, measure)
    }

    pub(super) fn attached(&mut self) -> Option<Vec<Excerpt>> {
        self.read_cited();
        let cited = self.talk().map(|talk| talk.cited.clone())?;
        if cited.len() > MAX_EXCERPTS {
            self.warn(TOO_MANY);
            return None;
        }
        let mut attached: Vec<Excerpt> = Vec::new();
        for cited in &cited {
            let excerpt = self.notes.as_ref()?.excerpt(cited);
            match excerpt {
                Ok(excerpt) => attached.push(excerpt),
                Err(error) => {
                    let why = match error {
                        Error::Limit("excerpt") => {
                            "64 KiB를 넘는 글은 붙일 수 없습니다. ⌘L로 한 부분만 고르세요"
                        }
                        Error::Invalid("place") => "없는 제목이라 붙일 수 없습니다",
                        Error::Invalid("alike") => ALIKE,
                        Error::Invalid("blank") => "글이 없어 붙일 수 없습니다",
                        error => reason(&error),
                    };
                    self.warn(format!("{why}: {}", shorten(&cited.name)));
                    return None;
                }
            }
        }
        let whole: usize = attached.iter().map(|excerpt| excerpt.text.len()).sum();
        if whole > MAX_ATTACHED {
            self.warn("붙이는 노트가 모두 합해 128 KiB를 넘습니다. ⌘L로 한 부분만 고르세요");
            return None;
        }
        Some(attached)
    }
}
