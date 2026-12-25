use crate::state::ROOT;
use kestrel_base::{atomic, id::Id};
use kestrel_json::{Limits, Number, Object, Value, parse_with, to_string_pretty};
use kestrel_proto::{
    MAX_PROJECTS, MAX_SPACES, Project, Refusal, Space, clean_name, decode_projects,
    encode_projects, is_branch, is_path,
};
use kestrel_sys::fs::{Dir, Kind};
use kestrel_text::hangul::to_nfc;
use std::fs::canonicalize;
use std::io::Read;
use std::path::{Path, PathBuf};

const FILE: &str = "projects.json";
const PROJECTS: &str = "projects";
const VERSION: i64 = 1;
const MAX_BYTES: usize = 4 << 20;
const MAX_HEAD: u64 = 4 << 10;
const MAX_NAME: usize = 100;
const FIRST_SPACE: &str = "기본";

pub(super) struct Store {
    dir: Dir,
    own: Option<PathBuf>,
    projects: Option<Vec<Project>>,
}

pub(super) fn load(dir: &Dir, name: &str) -> Option<Option<Value>> {
    let listed = dir.entries().ok()?;
    if !listed.iter().any(|entry| entry.name == name) {
        return Some(None);
    }
    let mut bytes = Vec::new();
    let file = dir.open_file(Path::new(name)).ok()?;
    let room = MAX_BYTES as u64 + 1;
    file.take(room).read_to_end(&mut bytes).ok()?;
    let limits = Limits {
        max_bytes: MAX_BYTES,
        ..Limits::default()
    };
    let saved = parse_with(&bytes, &limits).ok()?;
    let version = saved.get("version")?;
    if *version != Value::Number(Number::from_i64(VERSION)) {
        return None;
    }
    Some(Some(saved))
}

pub(super) fn save<const N: usize>(
    dir: &Dir,
    name: &str,
    members: [(&str, Value); N],
) -> Option<()> {
    let mut saved = Object::new();
    let version = Value::Number(Number::from_i64(VERSION));
    saved.insert("version".into(), version);
    for (key, value) in members {
        saved.insert(key.into(), value);
    }
    let text = to_string_pretty(&Value::Object(saved)).ok()?;
    atomic::write(dir, Path::new(name), text.as_bytes()).ok()
}

fn load_projects(dir: &Dir) -> Option<Vec<Project>> {
    match load(dir, FILE)? {
        None => Some(Vec::new()),
        Some(saved) => decode_projects(saved.get(PROJECTS)?),
    }
}

fn save_projects(dir: &Dir, projects: &[Project]) -> Option<()> {
    let mut projects = projects.to_vec();
    for space in projects.iter_mut().flat_map(|project| &mut project.spaces) {
        (space.branch, space.missing) = (None, false);
    }
    save(dir, FILE, [(PROJECTS, encode_projects(&projects))])
}

fn read(dir: &Dir, name: &str) -> Option<String> {
    let mut text = String::new();
    let file = dir.open_file(Path::new(name)).ok()?;
    file.take(MAX_HEAD).read_to_string(&mut text).ok()?;
    Some(text)
}

fn branch(folder: &Path, dir: &Dir) -> Option<String> {
    let git = Path::new(".git");
    let git = match dir.metadata(git).ok()?.kind {
        Kind::File => {
            let link = read(dir, ".git")?;
            let to = link.strip_prefix("gitdir:")?.trim();
            Dir::open(&folder.join(to)).ok()?
        }
        _ => dir.open_dir(git).ok()?,
    };
    let head = read(&git, "HEAD")?;
    let head = head.trim_end();
    let name = match head.strip_prefix("ref: refs/heads/") {
        Some(name) => name,
        None if matches!(head.len(), 40 | 64) && head.bytes().all(|b| b.is_ascii_hexdigit()) => {
            head.get(..7)?
        }
        None => return None,
    };
    is_branch(name).then(|| name.to_owned())
}

fn look(space: &mut Space) {
    let folder = Path::new(&space.path);
    let dir = Dir::open(folder);
    space.missing = dir.is_err();
    space.branch = dir.ok().and_then(|dir| branch(folder, &dir));
}

impl Store {
    pub(super) fn open(home: &Path, dir: Dir) -> Self {
        let projects = load_projects(&dir);
        let own = canonicalize(home.join(ROOT)).ok();
        let mut store = Self { dir, own, projects };
        store.look();
        store
    }

    pub(super) fn projects(&self) -> &[Project] {
        self.projects.as_deref().unwrap_or_default()
    }

    pub(super) fn look(&mut self) {
        let projects = self.projects.iter_mut().flatten();
        projects.flat_map(|one| &mut one.spaces).for_each(look);
    }

    pub(super) fn space(&self, id: Id) -> Option<(&Space, &[Space])> {
        self.projects().iter().find_map(|project| {
            let space = project.spaces.iter().find(|space| space.id == id)?;
            Some((space, project.spaces.as_slice()))
        })
    }

    fn change(&mut self, change: impl FnOnce(&mut Vec<Project>)) -> Result<(), Refusal> {
        let mut next = self.projects.clone().ok_or(Refusal::Unsaved)?;
        change(&mut next);
        save_projects(&self.dir, &next).ok_or(Refusal::Unsaved)?;
        self.projects = Some(next);
        Ok(())
    }

    fn usable(&self, path: &str) -> Option<String> {
        let path = canonicalize(path).ok()?;
        let own = self.own.as_ref()?;
        let refused = path == Path::new("/") || path.starts_with(own);
        let text = path.to_str().filter(|text| !refused && is_path(text))?;
        Dir::open(&path).ok()?;
        Some(text.to_owned())
    }

    pub(super) fn add(&mut self, path: &str) -> Result<Id, Refusal> {
        let path = self.usable(path).ok_or(Refusal::Unusable)?;
        let mut spaces = 0;
        for project in self.projects() {
            if project.spaces.iter().any(|space| space.path == path) {
                return Err(Refusal::Taken(project.id));
            }
            spaces += project.spaces.len();
        }
        if self.projects().len() >= MAX_PROJECTS || spaces >= MAX_SPACES {
            return Err(Refusal::Full);
        }
        let folder = to_nfc(path.rsplit('/').next().unwrap_or_default());
        let name: String = folder.chars().take(MAX_NAME).collect();
        let new_id = || Id::new().map_err(|_| Refusal::Unsaved);
        let id = new_id()?;
        let mut space = Space {
            id: new_id()?,
            name: FIRST_SPACE.to_owned(),
            path,
            branch: None,
            missing: false,
        };
        look(&mut space);
        let project = Project {
            id,
            name: clean_name(&name).unwrap_or("?").to_owned(),
            spaces: vec![space],
        };
        self.change(|projects| projects.push(project))?;
        Ok(id)
    }

    fn at(&self, id: Id) -> Result<usize, Refusal> {
        let mut projects = self.projects().iter();
        let at = projects.position(|project| project.id == id);
        at.ok_or(Refusal::Missing)
    }

    pub(super) fn rename(&mut self, id: Id, name: String) -> Result<(), Refusal> {
        let at = self.at(id)?;
        self.change(|projects| {
            if let Some(project) = projects.get_mut(at) {
                project.name = name;
            }
        })
    }

    pub(super) fn remove(&mut self, id: Id) -> Result<(), Refusal> {
        let at = self.at(id)?;
        self.change(|projects| drop(projects.remove(at)))
    }
}
