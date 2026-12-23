use kestrel_vault::{Entry, Error, Kind, Result, Stamp, Vault};
use std::path::Path;

pub(super) enum Store {
    Folder(Vault),
    Demo(Vec<(String, String)>),
}

const DEMO: [(&str, &str); 6] = [
    ("노트/입력 사건 순서.md", include_str!("demo/order.md")),
    ("노트/조합 글자 표시.md", include_str!("demo/marked.md")),
    ("노트/검토 목록.md", include_str!("demo/review.md")),
    ("자료/용어.md", include_str!("demo/terms.md")),
    ("자료/표기 모음.md", include_str!("demo/marks.md")),
    ("시작.md", include_str!("demo/start.md")),
];

fn title(path: &str) -> &str {
    let name = path.rsplit_once('/').map_or(path, |(_, name)| name);
    name.strip_suffix(".md").unwrap_or(name)
}

impl Store {
    pub(super) fn folder(path: &Path) -> Result<Self> {
        Vault::open(path).map(Self::Folder)
    }

    pub(super) fn demo() -> Self {
        Self::Demo(
            DEMO.map(|(path, text)| (path.to_owned(), text.to_owned()))
                .into(),
        )
    }

    pub(super) const fn is_folder(&self) -> bool {
        matches!(self, Self::Folder(_))
    }

    pub(super) fn name(&self) -> &str {
        match self {
            Self::Folder(vault) => vault.name(),
            Self::Demo(_) => "연습장",
        }
    }

    pub(super) fn scan(&self) -> Result<Vec<Entry>> {
        let notes = match self {
            Self::Folder(vault) => return vault.scan(),
            Self::Demo(notes) => notes,
        };
        let mut entries = Vec::new();
        let mut inside = "";
        for (path, _) in notes {
            let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
            if folder != inside && !folder.is_empty() {
                entries.push(Entry {
                    path: folder.to_owned(),
                    title: folder.to_owned(),
                    depth: 0,
                    kind: Kind::Folder,
                });
            }
            inside = folder;
            entries.push(Entry {
                path: path.clone(),
                title: title(path).to_owned(),
                depth: usize::from(!folder.is_empty()),
                kind: Kind::Note,
            });
        }
        Ok(entries)
    }

    pub(super) fn read(&self, path: &str) -> Result<String> {
        match self {
            Self::Folder(vault) => vault.read(path),
            Self::Demo(notes) => {
                let mut notes = notes.iter();
                let found = notes.find(|(name, _)| name == path);
                found.map(|(_, text)| text.clone()).ok_or(Error::Missing)
            }
        }
    }

    pub(super) fn stamp(&self, path: &str) -> Result<Option<Stamp>> {
        match self {
            Self::Folder(vault) => vault.stamp(path).map(Some),
            Self::Demo(_) => Ok(None),
        }
    }

    pub(super) fn save(&mut self, path: &str, seen: &str, text: &str) -> Result<()> {
        match self {
            Self::Folder(vault) => vault.save(path, seen, text),
            Self::Demo(notes) => {
                let mut notes = notes.iter_mut();
                let (_, old) = notes.find(|(name, _)| name == path).ok_or(Error::Missing)?;
                text.clone_into(old);
                Ok(())
            }
        }
    }

    pub(super) fn create(&mut self, folder: &str, title: &str) -> Result<String> {
        let notes = match self {
            Self::Folder(vault) => return vault.create(folder, title),
            Self::Demo(notes) => notes,
        };
        let name = |n: usize| match (folder, n) {
            ("", 1) => format!("{title}.md"),
            ("", n) => format!("{title} {n}.md"),
            (_, 1) => format!("{folder}/{title}.md"),
            (_, n) => format!("{folder}/{title} {n}.md"),
        };
        let taken = |path: &String| notes.iter().any(|(name, _)| name == path);
        let path = (1..=notes.len() + 1).map(name).find(|path| !taken(path));
        let path = path.ok_or(Error::Limit("note names"))?;
        let inside = |(name, _): &(String, String)| {
            name.rsplit_once('/').map_or("", |(folder, _)| folder) == folder
        };
        let at = notes
            .iter()
            .rposition(inside)
            .map_or(notes.len(), |at| at + 1);
        notes.insert(at, (path.clone(), String::new()));
        Ok(path)
    }
}
