use super::places::{FIRST, NEW, Purpose, row};
use super::{Palette, Shell};
use crate::note::shorten;
use kestrel_base::id::Id as Key;
use kestrel_proto::{Call, Refusal, Source, clean_branch, clean_repository, is_path};
use kestrel_ui::{Id, Measure, Result, Role, Row};
use std::path::PathBuf;

const BRANCH_HINT: &str = "새 브랜치 이름, #PR 번호, 있는 브랜치 찾기";
const REPOSITORY_HINT: &str = "GitHub 저장소 (owner/repo나 주소)";
const ARCHIVED_HINT: &str = "되살릴 작업 공간 찾기";

pub(super) fn source(written: &str) -> Option<Source> {
    match written.strip_prefix('#') {
        Some(pull) => {
            let pull = pull.parse().ok().filter(|pull| *pull > 0);
            pull.map(Source::Pull)
        }
        None => clean_branch(written).map(|name| Source::New(name.to_owned())),
    }
}

pub(super) fn typed_branch(written: &str, known: Option<&[String]>, base: &str) -> Option<Row> {
    if written.is_empty() {
        let told = match known {
            None => "브랜치를 불러오는 중…",
            Some([]) => "새 브랜치 이름이나 #PR 번호를 적으세요",
            Some(_) => return None,
        };
        return Some(row(NEW, told, false));
    }
    Some(match source(written) {
        Some(Source::New(name)) if known.is_some_and(|known| known.contains(&name)) => return None,
        Some(Source::New(name)) => Row {
            detail: format!("{}에서", shorten(base)),
            ..row(
                NEW,
                format!("‘{}’ 새 브랜치로 만들기", shorten(&name)),
                true,
            )
        },
        Some(Source::Pull(pull)) => row(NEW, format!("PR #{pull} 받아서 만들기"), true),
        _ => row(NEW, "쓸 수 없는 브랜치 이름입니다", false),
    })
}

pub(super) fn typed_repository(written: &str, folder: &str) -> Row {
    match clean_repository(written) {
        Some(_) => Row {
            detail: shorten(folder),
            ..row(NEW, format!("‘{}’ 복제", shorten(written)), true)
        },
        None if written.is_empty() => row(NEW, "복제할 저장소를 적으세요", false),
        None => row(NEW, "GitHub 저장소의 주소가 아닙니다", false),
    }
}

impl Shell {
    pub(super) fn ask_branch(&mut self, measure: &dyn Measure) -> Result<()> {
        let Some(project) = self.projects.current().map(|project| project.id) else {
            return Ok(());
        };
        self.projects.ask(Call::Branches { project });
        let palette = Palette::new(Vec::new(), BRANCH_HINT)?;
        self.ask(Purpose::Branch(project, None), palette, measure)
    }

    pub(super) fn hear_branches(
        &mut self,
        project: Key,
        result: std::result::Result<Vec<String>, Refusal>,
    ) -> Result<()> {
        let waits =
            |one: &&mut Palette| matches!(one.purpose, Purpose::Branch(id, None) if id == project);
        let Some(palette) = self.palette.as_mut().filter(waits) else {
            return Ok(());
        };
        let (names, refused) = match result {
            Ok(names) => (names, None),
            Err(refusal) => (Vec::new(), Some(refusal)),
        };
        let rows = names.iter().zip(FIRST..).map(|(name, id)| Row {
            detail: "있는 브랜치".to_owned(),
            ..row(Id(id), shorten(name), true)
        });
        palette.all = rows.collect();
        palette.purpose = Purpose::Branch(project, Some(names));
        if let Some(refusal) = refused {
            self.warn(super::projects::reason(refusal));
        }
        self.search_palette()
    }

    pub(super) fn make_space(&mut self, project: Key, source: Source) {
        self.projects.start(Call::Make { project, source });
        self.notice = Some((Role::Focus, "작업 공간을 만드는 중…".to_owned()));
    }

    pub(super) fn ask_repository(&mut self, folder: PathBuf, measure: &dyn Measure) -> Result<()> {
        match folder.into_os_string().into_string() {
            Ok(folder) if is_path(&folder) => {
                let palette = Palette::new(Vec::new(), REPOSITORY_HINT)?;
                self.ask(Purpose::Clone(folder), palette, measure)
            }
            _ => {
                self.warn("그 폴더에는 복제할 수 없습니다");
                Ok(())
            }
        }
    }

    pub(super) fn clone_repository(&mut self, repository: String, path: String) {
        self.projects.start(Call::Clone { repository, path });
        self.notice = Some((Role::Focus, "저장소를 복제하는 중…".to_owned()));
    }

    pub(super) fn archive_space(&mut self) {
        if let Some(id) = self.extra_space() {
            self.projects.ask(Call::Archive { id, archived: true });
        }
    }

    pub(super) fn extra_space(&self) -> Option<Key> {
        let first = self.projects.current()?.spaces.first()?.id;
        let here = self.here().map(|space| space.id);
        here.filter(|here| *here != first)
    }

    pub(super) fn ask_archived(&mut self, measure: &dyn Measure) -> Result<()> {
        let rows = self.projects.archived();
        let palette = Palette::new(rows, ARCHIVED_HINT)?;
        self.ask(Purpose::Archived, palette, measure)
    }

    pub(super) fn restore_space(&mut self, id: Id) {
        if let Some(id) = self.projects.key(id) {
            let archived = false;
            self.projects.ask(Call::Archive { id, archived });
        }
    }
}
