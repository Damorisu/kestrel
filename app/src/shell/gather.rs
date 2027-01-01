use super::asks::UNSURE;
use super::places::{FIRST, NEW, Purpose, row};
use super::{Palette, Shell};
use crate::note::{Gathered, Standing, digest, shorten};
use kestrel_proto::Call;
use kestrel_ui::{Id, Measure, Result, Row};

impl Shell {
    pub(super) fn gathered(&self) -> Option<Gathered> {
        let notes = self.notes.as_ref()?;
        notes.gathered(&self.note()?.path, self.projects.organized())
    }

    pub(super) fn confirming(&self) -> Option<Call> {
        let one = self.gathered()?;
        let note = self.note().filter(|note| !note.is_unsaved())?;
        let open = !matches!(one.standing, Standing::Kept | Standing::Unknown);
        Some(Call::Confirm {
            id: one.id.filter(|_| open)?,
            path: note.path.clone(),
            digest: digest(note.editor.text()),
        })
    }

    pub(super) fn ask_confirm(&mut self, measure: &dyn Measure) -> Result<()> {
        let title = self.note().map(|note| shorten(&note.title));
        let Some((title, call)) = title.zip(self.confirming()) else {
            return Ok(());
        };
        let rows = vec![
            row(Id(FIRST), "그대로 두기", true),
            Row {
                detail: "지금 보는 글 그대로".to_owned(),
                ..row(NEW, format!("‘{title}’ 확정하기"), true)
            },
        ];
        let palette = Palette::new(rows, "확정한 뒤 글이 바뀌면 바뀌었다고 표시합니다")?;
        self.ask(Purpose::Confirm(call), palette, measure)
    }

    pub(super) fn confirm(&mut self, call: Call) {
        if self.is_pressed() {
            self.projects.ask(call);
        } else {
            self.warn(UNSURE);
        }
    }
}
