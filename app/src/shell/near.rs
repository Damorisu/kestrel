use super::Shell;
use crate::note::{Room, shorten};
use kestrel_ui::{Id, Measure, Result, Row};

const SHOWN: usize = 3;

impl Shell {
    fn near(&self) -> Option<(String, Vec<Row>)> {
        let notes = self.notes.as_ref()?;
        if let Some(agent) = self.agent_in_view() {
            let found = notes.of_agent(&agent.id.to_string());
            return Some((shorten(&agent.title), found));
        }
        let (project, space) = (self.projects.current()?, self.here()?);
        let found = notes.of_room(&Room {
            project: &project.name,
            space: &space.name,
            branch: space.branch.as_deref(),
        });
        Some((self.projects.place(space.id), found))
    }

    pub(super) fn has_near(&self) -> bool {
        let subject = self.agent_in_view().is_some() || self.here().is_some();
        self.notes.is_some() && subject
    }

    pub(super) fn show_near(&mut self, measure: &dyn Measure) -> Result<()> {
        match self.near() {
            Some((what, rows)) => self.show_notes(|_| rows.clone(), &what, measure),
            None => Ok(()),
        }
    }

    pub(super) fn read_near(&mut self) {
        let version = self.notes.as_ref().map(|notes| notes.version);
        let node = self.open_flow().and_then(|view| view.node());
        let project = self.projects.current();
        let open = project.map(|project| project.spaces.iter().filter(|one| !one.archived));
        let only = open.and_then(|mut open| open.next().filter(|_| open.next().is_none()));
        let only = only.and_then(|space| self.projects.id(space.id));
        let seen: Option<(Id, u64)> = node.or(only).zip(version);
        if self.open_flow().is_none_or(|view| view.near_at == seen) {
            return;
        }
        let rows = seen.and_then(|_| self.near()).map(|(_, rows)| rows);
        let rows = rows.unwrap_or_default();
        let more = rows.len().saturating_sub(SHOWN);
        let named = rows.iter().take(SHOWN);
        let named = named.map(|row| format!("노트 {}", row.title));
        let more = (more > 0).then(|| format!("외 노트 {more}개"));
        let lines = named.chain(more).collect();
        if let Some(view) = &mut self.flow {
            (view.near, view.near_at) = (lines, seen);
        }
    }
}
