use super::journal::begin;
use super::session::{Field, grown, scalar, stamp};
use super::store::{load, save, text};
use crate::note::form::{Form, clean_title};
use crate::note::tools::Outcome;
use kestrel_base::id::Id;
use kestrel_guard::mask_text;
use kestrel_json::{Object, Value};
use kestrel_md::parse;
use kestrel_proto::{Organized, Refusal, Shelf, decode_organized, encode_organized};
use kestrel_sys::fs::Dir;
use kestrel_vault::{Vault, clean_title as title_of, title_from};
use std::path::Path;

const FILE: &str = "organized.json";
const ALL: &str = "organized";
const FOLDER: &str = "정리";
const FOLDERS: &str = "folders";
const MAX_FOLDERS: usize = 100;
const MAX_DEPTH: usize = 8;
const MAX_ALL: usize = 5_000;
const FAILED: &str = "저장하지 못했습니다";
const BRIEF: &str = "\
너는 노트를 정리하는 담당이다. 아래 자료를 읽고 `save_organized_note` 도구로 저장한다.
- 쓸 수 있는 도구는 그것 하나다. 파일을 읽거나 명령을 실행하려 하지 않는다.
- 자료에 있는 것만 쓴다. 자료에 없는 것을 지어내지 않고, 모르는 것은 모른다고 적는다.
- 글은 자료의 언어로 짧고 정확하게 쓴다. 자료를 가리킬 때는 출처의 이름을 `[[이름]]`으로 적는다.
- 저장이 거절되면 까닭을 보고 고쳐서 다시 저장한다.
- 다 저장하면 무엇을 저장했는지 한두 문장으로 답하고 마친다.
";

pub(super) struct Origin {
    pub(super) agent: Id,
    pub(super) vault: String,
    pub(super) fields: Vec<Field>,
    pub(super) sources: Vec<String>,
    pub(super) previous: Option<String>,
    pub(super) forms: Vec<String>,
    pub(super) folder: String,
    pub(super) at: u64,
}

pub(super) fn brief(forms: &[String]) -> String {
    let known = forms.iter().filter_map(|name| Form::named(name));
    let wanted: String = known
        .map(|form| format!("  - {} ({}): {}\n", form.name(), form.title(), form.guide()))
        .collect();
    let wanted = match wanted.as_str() {
        "" => "- 자료에 가장 잘 맞는 형태를 하나나 둘 골라, 형태마다 노트를 하나씩 저장한다.\n"
            .to_owned(),
        wanted => format!(
            "- 아래 형태마다 노트를 하나씩 저장한다. 다른 형태는 저장되지 않는다.\n{wanted}"
        ),
    };
    format!("{BRIEF}{wanted}")
}

pub(super) struct Registry {
    state: Dir,
    all: Option<Vec<Organized>>,
    folders: Vec<(String, String)>,
    pub(super) serial: u64,
}

fn note(id: Id, origin: &Origin, form: Form, title: &str, text: &str) -> String {
    let mut lines = vec![
        "---".to_owned(),
        "type: organized".to_owned(),
        format!("{ALL}: {}", scalar(&id.to_string())),
        format!("form: {}", form.name()),
        format!("title: {}", scalar(title)),
        "status: draft".to_owned(),
    ];
    let link = |path: &String| scalar(&format!("[[{path}]]"));
    if !origin.sources.is_empty() {
        lines.push("sources:".to_owned());
        let sources = origin.sources.iter().map(link);
        lines.extend(sources.map(|source| format!("  - {source}")));
    }
    let previous = origin.previous.iter().map(link);
    lines.extend(previous.map(|previous| format!("previous: {previous}")));
    let fields = origin.fields.iter();
    lines.extend(fields.map(|(name, value)| format!("{name}: {value}")));
    lines.extend(stamp(origin.at).map(|at| format!("created: {at}")));
    let gap = if text.starts_with('\n') { "" } else { "\n" };
    format!("{}\n---\n{gap}{}\n", lines.join("\n"), text.trim_end())
}

pub(super) fn write(
    origin: &Origin,
    (form, title, text): (&str, &str, &str),
) -> Result<Outcome, &'static str> {
    let form = Form::named(form).ok_or("form을 스키마의 이름 가운데 하나로 주세요")?;
    if !origin.forms.is_empty() && !origin.forms.iter().any(|one| one == form.name()) {
        let why = format!(
            "사용자가 고른 형태만 저장합니다: {}",
            origin.forms.join(", ")
        );
        return Ok(Outcome::Refused(why));
    }
    let (title, text) = (mask_text(title), mask_text(text));
    let title = clean_title(&title).ok_or("title에 쓸 수 없는 글자가 있습니다")?;
    if let Err(why) = form.check(&text) {
        return Ok(Outcome::Refused(why));
    }
    let id = Id::new().map_err(|_| FAILED)?;
    let note = note(id, origin, form, title, &text);
    let vault = Vault::open(Path::new(&origin.vault)).map_err(|_| FAILED)?;
    let path = begin(&vault, &origin.folder, &title_from(title, "")).map_err(|_| FAILED)?;
    if vault.save(&path, "", &note).is_err() {
        let _ = vault.discard(&path);
        return Err(FAILED);
    }
    Ok(Outcome::Saved(Box::new(Organized {
        id,
        vault: origin.vault.clone(),
        path,
        form: form.name().to_owned(),
        agent: origin.agent,
        sources: origin.sources.clone(),
        created: origin.at,
        kept: None,
    })))
}

fn is_it(note: &str, id: Id) -> bool {
    let known = parse(note).map(|document| document.properties(note));
    let known = known.unwrap_or_default();
    let mine = known.iter().find(|property| property.name == ALL);
    mine.is_some_and(|property| property.value.to_string() == id.to_string())
}

pub(super) fn keep(entry: &Organized, path: &str, digest: &str, at: u64) -> Result<(), Refusal> {
    let vault = Vault::open(Path::new(&entry.vault)).map_err(|_| Refusal::Unusable)?;
    let old = vault.read(path).map_err(|_| Refusal::Missing)?;
    if !is_it(&old, entry.id) || crate::note::digest(&old) != digest {
        return Err(Refusal::Invalid);
    }
    let mut fields = vec![("status", "kept".to_owned())];
    fields.extend(stamp(at).map(|at| ("confirmed", at)));
    let new = grown(&old, &fields, &[]).ok_or(Refusal::Invalid)?;
    let saved = vault.save(path, &old, &new);
    saved.map_err(|_| Refusal::Unsaved)
}

fn read_folders(saved: &Value) -> Vec<(String, String)> {
    let folders = saved.get(FOLDERS).and_then(Value::as_object);
    let folders = folders.into_iter().flat_map(Object::iter);
    let folders = folders.filter_map(|(vault, folder)| {
        let folder = folder.as_str().filter(|folder| is_plain(folder))?;
        Some((vault.to_owned(), folder.to_owned()))
    });
    folders.take(MAX_FOLDERS).collect()
}

fn is_plain(folder: &str) -> bool {
    let same = |part: &str| title_of(part).is_ok_and(|clean| clean == part);
    folder.split('/').all(same) && folder.split('/').count() <= MAX_DEPTH
}

fn members(all: &[Organized], folders: &[(String, String)]) -> [(&'static str, Value); 2] {
    let mut placed = Object::new();
    for (vault, folder) in folders {
        placed.insert(vault.clone(), Value::String(folder.clone()));
    }
    [
        (ALL, encode_organized(all)),
        (FOLDERS, Value::Object(placed)),
    ]
}

fn forget(all: &mut Vec<Organized>, count: usize, saved: Option<Id>) {
    for _ in 0..count {
        let others = all.iter().enumerate();
        let mut others = others.filter(|(_, one)| Some(one.id) != saved);
        let first = others.clone().next();
        let old = others.find(|(_, one)| one.kept.is_none()).or(first);
        all.remove(old.map_or(0, |(at, _)| at));
    }
}

impl Registry {
    pub(super) fn open(state: Dir) -> Self {
        let saved = load(&state, FILE);
        let folders = saved.iter().flatten().flat_map(read_folders).collect();
        let all = saved.and_then(|saved| match saved {
            None => Some(Vec::new()),
            Some(saved) => decode_organized(saved.get(ALL)?),
        });
        Self {
            state,
            all,
            folders,
            serial: 0,
        }
    }

    fn change(&mut self, id: Id, change: impl FnOnce(&mut Vec<Organized>)) -> Result<(), Refusal> {
        let mut next = self.all.clone().ok_or(Refusal::Unsaved)?;
        change(&mut next);
        self.save(next, self.folders.clone(), Some(id))
    }

    fn save(
        &mut self,
        mut all: Vec<Organized>,
        folders: Vec<(String, String)>,
        saved: Option<Id>,
    ) -> Result<(), Refusal> {
        let extra = all.len().saturating_sub(MAX_ALL);
        forget(&mut all, extra, saved);
        while !all.is_empty() && text(members(&all, &folders)).is_none() {
            let some = all.len().div_ceil(100);
            forget(&mut all, some, saved);
        }
        save(&self.state, FILE, members(&all, &folders)).ok_or(Refusal::Unsaved)?;
        (self.all, self.folders) = (Some(all), folders);
        self.serial += 1;
        Ok(())
    }

    pub(super) fn folder(&self, vault: &str) -> &str {
        let placed = self.folders.iter().find(|(one, _)| one == vault);
        placed.map_or(FOLDER, |(_, folder)| folder)
    }

    pub(super) fn can_place(&self, folder: &str) -> Result<(), Refusal> {
        match self.all {
            None => Err(Refusal::Unsaved),
            Some(_) if !is_plain(folder) => Err(Refusal::Invalid),
            Some(_) => Ok(()),
        }
    }

    pub(super) fn place(&mut self, vault: &str, folder: &str) -> Result<(), Refusal> {
        self.can_place(folder)?;
        let all = self.all.clone().ok_or(Refusal::Unsaved)?;
        let mut folders = self.folders.clone();
        folders.retain(|(one, _)| one != vault);
        folders.truncate(MAX_FOLDERS - 1);
        if folder != FOLDER {
            folders.insert(0, (vault.to_owned(), folder.to_owned()));
        }
        self.save(all, folders, None)
    }

    pub(super) fn is_open(&self) -> bool {
        self.all.is_some()
    }

    pub(super) fn of(&self, vault: &str) -> Shelf {
        let all = self.all.iter().flatten();
        Shelf {
            folder: self.folder(vault).to_owned(),
            all: all.filter(|one| one.vault == vault).cloned().collect(),
        }
    }

    pub(super) fn get(&self, id: Id) -> Option<&Organized> {
        self.all.iter().flatten().find(|one| one.id == id)
    }

    pub(super) fn previous(&self, vault: &str, form: &str, sources: &[String]) -> Option<String> {
        let all = self.all.iter().flatten().rev();
        let same =
            |one: &&Organized| one.vault == vault && one.form == form && one.sources == sources;
        let last = all.filter(|_| !sources.is_empty()).find(same)?;
        Some(kestrel_vault::stem(&last.path).to_owned())
    }

    pub(super) fn add(&mut self, entry: Organized) -> Result<(), Refusal> {
        self.change(entry.id, |all| all.push(entry))
    }

    pub(super) fn kept(&mut self, id: Id, digest: &str) -> Result<(), Refusal> {
        self.change(id, |all| {
            if let Some(one) = all.iter_mut().find(|one| one.id == id) {
                one.kept = Some(digest.to_owned());
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_saved_can_always_be_read_again() {
        let place = std::env::temp_dir().join(format!("kestrel-organized-{}", Id::new().unwrap()));
        std::fs::create_dir(&place).unwrap();
        let dir = || Dir::open(&place).unwrap();
        let digest = "a".repeat(64);
        let one = |kept: Option<&str>| Organized {
            id: Id::new().unwrap(),
            vault: "/볼트".into(),
            path: "정리/하나.md".into(),
            form: "summary".into(),
            agent: Id::new().unwrap(),
            sources: vec!["가".repeat(300); 16],
            created: 1,
            kept: kept.map(str::to_owned),
        };
        let mut registry = Registry::open(dir());
        let mut all: Vec<_> = (0..300).map(|_| one(None)).collect();
        all[0] = one(Some(&digest));
        registry.all = Some(all.clone());
        let last = one(None);
        registry.add(last.clone()).unwrap();
        let again = Registry::open(dir()).of("/볼트").all;
        assert!(again.len() > 200 && again.len() < 300);
        assert_eq!((&again[0], again.last()), (&all[0], Some(&last)));
        assert_ne!(again[1], all[1]);
        let mut registry = Registry::open(dir());
        registry.all = Some(vec![one(Some(&digest)); 3]);
        registry.all.as_mut().unwrap().resize(
            MAX_ALL,
            Organized {
                sources: Vec::new(),
                ..one(None)
            },
        );
        registry.add(last.clone()).unwrap();
        let all = registry.all.unwrap();
        assert_eq!((all.len(), all[2].kept.is_some()), (MAX_ALL, true));
        let mut registry = Registry::open(dir());
        let draft = Organized {
            sources: Vec::new(),
            ..one(None)
        };
        let mut all = vec![draft.clone()];
        all.resize_with(290, || one(Some(&digest)));
        while text(members(&all, &[])).is_none() {
            all.pop();
        }
        let spare = (4 << 20) - text(members(&all, &[])).unwrap().len();
        all.last_mut().unwrap().sources[0].push_str(&"a".repeat(spare));
        assert!(text(members(&all, &[])).is_some());
        let count = all.len();
        registry.all = Some(all);
        registry.kept(draft.id, &digest).unwrap();
        let kept = registry.get(draft.id).unwrap().kept.as_deref();
        assert_eq!(kept, Some(&*digest));
        assert!(registry.all.as_ref().unwrap().len() < count);
        registry.all = Some(vec![
            Organized {
                sources: Vec::new(),
                ..one(Some(&digest))
            };
            MAX_ALL
        ]);
        registry.add(last.clone()).unwrap();
        assert_eq!(registry.all.unwrap().last(), Some(&last));
        std::fs::remove_dir_all(place).unwrap();
    }
}
