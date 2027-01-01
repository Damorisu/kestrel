use super::asks::UNSURE;
use super::places::{FIRST, Purpose, row};
use super::{Palette, Shell};
use crate::note::shorten;
use kestrel_proto::Call;
use kestrel_ui::{Id, Measure, Result};

fn name(vault: &str) -> String {
    let name = vault.rsplit('/').find(|part| !part.is_empty());
    shorten(name.unwrap_or(vault))
}

impl Shell {
    pub(super) fn open_vault_path(&self) -> Option<&str> {
        self.vault.as_ref()?.to_str()
    }

    pub(super) fn session_note(&self) -> Option<Id> {
        let note = self.chosen_agent()?.note.as_ref()?;
        let here = Some(&*note.vault) == self.open_vault_path();
        self.notes.as_ref().filter(|_| here)?.placed(&note.path)
    }

    pub(super) fn open_session_note(&mut self, measure: &dyn Measure) -> Result<()> {
        self.session_note()
            .map_or(Ok(()), |note| self.visit(note, None, measure))
    }

    pub(super) fn ask_journal(&mut self, measure: &dyn Measure) -> Result<()> {
        let Some(open) = self.open_vault_path().map(str::to_owned) else {
            return Ok(());
        };
        let now = self.projects.journal().cloned();
        let mut vaults = vec![None, Some(open)];
        if now.is_some() && !vaults.contains(&now) {
            vaults.push(now.clone());
        }
        let rows = vaults.iter().zip(FIRST..).map(|(vault, id)| {
            let title = match vault {
                None => "남기지 않음".to_owned(),
                Some(vault) => format!("‘{}’ 볼트의 ‘에이전트’ 폴더에 남기기", name(vault)),
            };
            let mut row = row(Id(id), title, true);
            if *vault == now {
                "지금 고른 것".clone_into(&mut row.detail);
            }
            row
        });
        let palette = Palette::new(rows.collect(), "에이전트가 한 일을 노트로 남기기")?;
        self.ask(Purpose::Journal(vaults), palette, measure)
    }

    pub(super) fn keep_journal(&mut self, vault: Option<String>) {
        if self.is_pressed() {
            self.projects.ask(Call::Journal { vault });
        } else {
            self.warn(UNSURE);
        }
    }
}
