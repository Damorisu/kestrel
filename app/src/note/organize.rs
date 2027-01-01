use super::{Notes, form::Form};
use kestrel_base::{hex, id::Id, sha256};
use kestrel_proto::Organized;
use kestrel_search::Query;
use kestrel_ui::Row;
use kestrel_vault::{body, fold};

const ID: &str = "organized";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    Unknown,
    Draft,
    Altered,
    Edited,
    Kept,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Gathered {
    pub(crate) id: Option<Id>,
    pub(crate) form: &'static str,
    pub(crate) standing: Standing,
    created: u64,
}

impl Standing {
    pub(crate) const fn title(self) -> &'static str {
        match self {
            Self::Unknown => "확인 전",
            Self::Draft => "초안",
            Self::Altered => "파일에서 바뀜",
            Self::Edited => "확정 뒤 바뀜",
            Self::Kept => "확정함",
        }
    }
}

pub(crate) fn digest(text: &str) -> String {
    hex::encode(&sha256::digest(body(text).as_bytes()))
}

pub(crate) fn demo() -> Vec<Organized> {
    let decision = include_str!("demo/decision.md");
    let all = [
        (
            "01KD7Y3V2M8Q4R6S0T1V2W3X4A",
            "decision",
            Some(digest(decision)),
        ),
        ("01KD7Y3V2M8Q4R6S0T1V2W3X4B", "comparison", None),
    ];
    let all = all
        .into_iter()
        .zip(1..)
        .filter_map(|((id, form, kept), created)| {
            let id = Id::parse(id).ok()?;
            Some(Organized {
                id,
                vault: String::new(),
                path: String::new(),
                form: form.to_owned(),
                agent: id,
                sources: Vec::new(),
                created,
                kept,
            })
        });
    all.collect()
}

impl Notes {
    pub(crate) fn gathered(&self, path: &str, known: Option<&[Organized]>) -> Option<Gathered> {
        let digest = hex::encode(&self.index.meta(path)?.digest?);
        let id = self.known(path, ID);
        let mut all = known.unwrap_or_default().iter();
        let entry = all.find(|one| id.as_ref() == Some(&fold(&one.id.to_string())));
        let is_kept = self.known(path, "status").as_deref() == Some("kept");
        let standing = match entry.map(|one| one.kept.as_ref()) {
            _ if known.is_none() => Standing::Unknown,
            Some(None) if !is_kept => Standing::Draft,
            Some(Some(kept)) if *kept != digest => Standing::Edited,
            Some(Some(_)) if is_kept => Standing::Kept,
            _ => Standing::Altered,
        };
        let form = match entry {
            Some(entry) => Some(entry.form.clone()),
            None => self.known(path, "form"),
        };
        let form = form.and_then(|name| Form::named(&name));
        Some(Gathered {
            id: entry.map(|entry| entry.id),
            form: form.map_or("모르는 형태", Form::title),
            standing,
            created: entry.map_or(0, |entry| entry.created),
        })
    }

    pub(crate) fn all_gathered(
        &self,
        text: &str,
        known: Option<&[Organized]>,
    ) -> Vec<(Row, Gathered)> {
        let query = Query::parse(text);
        let within = self.within(query.filters());
        let entries = self.index.with("type", ID).into_iter();
        let entries = entries.filter(|entry| {
            let paths = within.as_ref();
            paths.is_none_or(|paths| paths.contains(&entry.path))
        });
        let mut all: Vec<_> = entries
            .filter_map(|entry| {
                let one = self.gathered(&entry.path, known)?;
                let words = [&entry.title, one.form, one.standing.title()].join("\n");
                let row = self.place_row(&entry.path).filter(|_| query.fits(&words))?;
                Some((row, one))
            })
            .collect();
        all.sort_by_key(|(_, one)| std::cmp::Reverse(one.created));
        all
    }
}
