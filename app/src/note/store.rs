use kestrel_vault::{
    Entry, Error, Kind, Links, Move, Moved, Result, Stamp, Vault, fold, join, listing, stem,
};

type Texts = Vec<(String, String)>;

pub(super) enum Store {
    Folder(Vault),
    Demo { notes: Texts, trash: Texts },
}

const DEMO: [(&str, &str); 11] = [
    ("노트/입력 사건 순서.md", include_str!("demo/order.md")),
    ("노트/조합 글자 표시.md", include_str!("demo/marked.md")),
    ("노트/검토 목록.md", include_str!("demo/review.md")),
    ("자료/용어.md", include_str!("demo/terms.md")),
    ("자료/표기 모음.md", include_str!("demo/marks.md")),
    ("정리/입력기 견주기.md", include_str!("demo/comparison.md")),
    (
        "정리/중복 입력 막는 자리.md",
        include_str!("demo/decision.md"),
    ),
    ("템플릿/데일리.md", include_str!("demo/daily.md")),
    ("템플릿/회의.md", include_str!("demo/meeting.md")),
    ("다이어그램.md", include_str!("demo/diagrams.md")),
    ("시작.md", include_str!("demo/start.md")),
];

fn listed(notes: &Texts) -> Vec<Entry> {
    listing(notes.iter().map(|(path, _)| path.as_str()))
}

fn free(notes: &Texts, path: &str, tries: usize) -> Result<String> {
    let entries = listed(notes);
    let (title, end) = path.split_at(stem(path).len());
    let name = |n: usize| match n {
        1 => path.to_owned(),
        _ => format!("{title} {n}{end}"),
    };
    let taken = |path: &String| entries.iter().any(|e| fold(&e.path) == fold(path));
    let path = (1..=tries).map(name).find(|path| !taken(path));
    path.ok_or(Error::Taken)
}

fn shift(from: &mut Texts, to: &mut Texts, step: &Move) {
    for (path, text) in std::mem::take(from) {
        match step.place(&path) {
            Some(path) => to.push((path, text)),
            None => from.push((path, text)),
        }
    }
}

fn relocate(notes: &mut Texts, from: &str, to: &str) -> Result<Moved> {
    let entries = listed(notes);
    let step = Move::new(&entries, from, to)?;
    let mut others = entries.iter().filter(|entry| entry.path != from);
    if others.any(|entry| fold(&entry.path) == fold(&step.to)) {
        return Err(Error::Taken);
    }
    let links = Links::new(&entries, &step, &|_| true);
    let mut moved = Moved {
        path: step.to.clone(),
        notes: 0,
        links: 0,
        unread: 0,
    };
    let mut after = Texts::new();
    for (path, text) in &*notes {
        let change = links.change(path, text)?;
        moved.notes += usize::from(change.is_some());
        moved.links += change.as_ref().map_or(0, |change| change.links);
        let text = change.map_or_else(|| text.clone(), |change| change.after);
        after.push((step.place(path).unwrap_or_else(|| path.clone()), text));
    }
    *notes = after;
    Ok(moved)
}

impl Store {
    pub(super) fn demo() -> Self {
        Self::Demo {
            notes: DEMO
                .map(|(path, text)| (path.to_owned(), text.to_owned()))
                .into(),
            trash: Texts::new(),
        }
    }

    pub(super) fn name(&self) -> &str {
        match self {
            Self::Folder(vault) => vault.name(),
            Self::Demo { .. } => "연습장",
        }
    }

    pub(super) fn scan(&self) -> Result<Vec<Entry>> {
        match self {
            Self::Folder(vault) => vault.scan(),
            Self::Demo { notes, .. } => Ok(listed(notes)),
        }
    }

    pub(super) fn read(&self, path: &str) -> Result<String> {
        match self {
            Self::Folder(vault) => vault.read(path),
            Self::Demo { notes, .. } => {
                let mut notes = notes.iter();
                let found = notes.find(|(name, _)| name == path);
                found.map(|(_, text)| text.clone()).ok_or(Error::Missing)
            }
        }
    }

    pub(super) fn stamp(&self, path: &str) -> Result<Option<Stamp>> {
        match self {
            Self::Folder(vault) => vault.stamp(path).map(Some),
            Self::Demo { .. } => Ok(None),
        }
    }

    pub(super) fn save(&mut self, path: &str, seen: &str, text: &str) -> Result<()> {
        match self {
            Self::Folder(vault) => vault.save(path, seen, text),
            Self::Demo { notes, .. } => {
                let mut notes = notes.iter_mut();
                let (_, old) = notes.find(|(name, _)| name == path).ok_or(Error::Missing)?;
                text.clone_into(old);
                Ok(())
            }
        }
    }

    pub(super) fn create(&mut self, folder: &str, title: &str) -> Result<String> {
        match self {
            Self::Folder(vault) => vault.create(folder, title),
            Self::Demo { notes, .. } => add(notes, folder, title, notes.len() + 1),
        }
    }

    pub(super) fn create_only(&mut self, folder: &str, title: &str) -> Result<String> {
        match self {
            Self::Folder(vault) => vault.create_only(folder, title),
            Self::Demo { notes, .. } => add(notes, folder, title, 1),
        }
    }

    pub(super) fn create_in(&mut self, folder: &str, title: &str) -> Result<String> {
        match self {
            Self::Folder(vault) => vault.create_in(folder, title),
            Self::Demo { notes, .. } => add(notes, folder, title, 1),
        }
    }

    pub(super) fn relocate(&mut self, from: &str, to: &str) -> Result<Moved> {
        match self {
            Self::Folder(vault) => vault.relocate(from, to),
            Self::Demo { notes, .. } => relocate(notes, from, to),
        }
    }

    pub(super) fn discard(&mut self, path: &str) -> Result<()> {
        match self {
            Self::Folder(vault) => vault.discard(path).map(drop),
            Self::Demo { notes, trash } => {
                let to = free(trash, path, trash.len() + 1)?;
                let from = path.to_owned();
                shift(notes, trash, &Move { from, to });
                Ok(())
            }
        }
    }

    pub(super) fn discarded(&self) -> Result<Vec<Entry>> {
        match self {
            Self::Folder(vault) => vault.discarded(),
            Self::Demo { notes, trash } => {
                let known = listed(notes);
                let mut entries = listed(trash);
                entries.retain(|entry| entry.kind == Kind::Note || !known.contains(entry));
                Ok(entries)
            }
        }
    }

    pub(super) fn restore(&mut self, path: &str) -> Result<String> {
        match self {
            Self::Folder(vault) => vault.restore(path),
            Self::Demo { notes, trash } => {
                let to = free(notes, path, notes.len() + 1)?;
                let from = path.to_owned();
                shift(
                    trash,
                    notes,
                    &Move {
                        from,
                        to: to.clone(),
                    },
                );
                Ok(to)
            }
        }
    }
}

fn add(notes: &mut Texts, folder: &str, title: &str, tries: usize) -> Result<String> {
    let path = free(notes, &join(folder, &format!("{title}.md")), tries)?;
    notes.push((path.clone(), String::new()));
    Ok(path)
}
