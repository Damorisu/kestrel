use super::git::{Branch, WORKTREES};
use crate::state::ROOT;
use kestrel_base::{atomic, id::Id};
use kestrel_json::{Limits, Number, Object, Value, parse_with, to_string_pretty};
use kestrel_proto::{
    MAX_BRANCHES, MAX_FAMILY, MAX_PROJECTS, MAX_SPACES, Project, Refusal, Space, clean_name,
    decode_projects, encode_projects, is_branch, is_path,
};
use kestrel_sys::fs::{Dir, Kind};
use kestrel_text::hangul::to_nfc;
use std::fs::canonicalize;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const FILE: &str = "projects.json";
const PROJECTS: &str = "projects";
const VERSION: i64 = 1;
const MAX_BYTES: usize = 4 << 20;
const MAX_LINES: u64 = 8 << 20;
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

pub(super) fn text<const N: usize>(members: [(&str, Value); N]) -> Option<String> {
    let mut saved = Object::new();
    let version = Value::Number(Number::from_i64(VERSION));
    saved.insert("version".into(), version);
    for (key, value) in members {
        saved.insert(key.into(), value);
    }
    let text = to_string_pretty(&Value::Object(saved)).ok()?;
    (text.len() <= MAX_BYTES).then_some(text)
}

pub(super) fn save<const N: usize>(
    dir: &Dir,
    name: &str,
    members: [(&str, Value); N],
) -> Option<()> {
    atomic::write(dir, Path::new(name), text(members)?.as_bytes()).ok()
}

pub(super) fn append(dir: &Dir, [name, old]: [&str; 2], line: &[u8]) -> Option<()> {
    let path = Path::new(name);
    let mut file = dir.open_or_create(path).ok()?;
    let mut length = file.seek(SeekFrom::End(0)).ok()?;
    if length >= MAX_LINES {
        dir.rename(path, dir, Path::new(old)).ok()?;
        file = dir.create_file(path).ok()?;
        length = 0;
    }
    let mut last = *b"\n";
    if length > 0 {
        file.seek(SeekFrom::End(-1)).ok()?;
        file.read_exact(&mut last).ok()?;
    }
    if last != *b"\n" {
        file.write_all(b"\n").ok()?;
    }
    file.write_all(line).ok()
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

pub(super) fn read(dir: &Dir, name: &str) -> Option<String> {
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

fn name_from(text: &str) -> String {
    let name: String = text.chars().take(MAX_NAME).collect();
    clean_name(&name).unwrap_or("?").to_owned()
}

fn space(name: String, path: String) -> Result<Space, Refusal> {
    let mut space = Space {
        id: Id::new().map_err(|_| Refusal::Unsaved)?,
        name,
        path,
        branch: None,
        missing: false,
        archived: false,
    };
    look(&mut space);
    Ok(space)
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

    pub(super) fn whereabouts(&self, id: Id) -> Option<(&str, &Space)> {
        self.projects().iter().find_map(|project| {
            let space = project.spaces.iter().find(|space| space.id == id)?;
            Some((&*project.name, space))
        })
    }

    pub(super) fn space(&self, id: Id) -> Option<(&Space, &[Space])> {
        self.projects().iter().find_map(|project| {
            let space = project.spaces.iter().find(|space| space.id == id)?;
            Some((space, project.spaces.as_slice()))
        })
    }

    pub(super) fn project_of(&self, space: Id) -> Option<Id> {
        let holds = |project: &&Project| project.spaces.iter().any(|one| one.id == space);
        self.projects().iter().find(holds).map(|project| project.id)
    }

    fn change(&mut self, change: impl FnOnce(&mut Vec<Project>)) -> Result<(), Refusal> {
        let mut next = self.projects.clone().ok_or(Refusal::Unsaved)?;
        change(&mut next);
        save_projects(&self.dir, &next).ok_or(Refusal::Unsaved)?;
        self.projects = Some(next);
        Ok(())
    }

    fn usable(&self, path: &str, within: Option<&str>) -> Option<String> {
        let path = canonicalize(path).ok()?;
        let own = self.own.as_ref()?;
        let kept = within.is_some_and(|within| path.starts_with(own.join(within)));
        let refused = path == Path::new("/") || path.starts_with(own) && !kept;
        let text = path.to_str().filter(|text| !refused && is_path(text))?;
        Dir::open(&path).ok()?;
        Some(text.to_owned())
    }

    fn owner(&self, path: &str) -> Option<(Id, Id)> {
        self.projects().iter().find_map(|project| {
            let space = project.spaces.iter().find(|space| space.path == path)?;
            Some((project.id, space.id))
        })
    }

    pub(super) fn room(&self, within: Option<Id>) -> Result<(), Refusal> {
        let projects = self.projects();
        let spaces: usize = projects.iter().map(|project| project.spaces.len()).sum();
        let family = match within {
            Some(id) => self.project(id)?.spaces.len(),
            None => 0,
        };
        let full = spaces >= MAX_SPACES
            || family >= MAX_FAMILY
            || within.is_none() && projects.len() >= MAX_PROJECTS;
        if full { Err(Refusal::Full) } else { Ok(()) }
    }

    pub(super) fn add(&mut self, path: &str) -> Result<Id, Refusal> {
        let path = self.usable(path, None).ok_or(Refusal::Unusable)?;
        if let Some((project, _)) = self.owner(&path) {
            return Err(Refusal::Taken(project));
        }
        self.room(None)?;
        let id = Id::new().map_err(|_| Refusal::Unsaved)?;
        let project = Project {
            id,
            name: name_from(&to_nfc(path.rsplit('/').next().unwrap_or_default())),
            spaces: vec![space(FIRST_SPACE.to_owned(), path)?],
        };
        self.change(|projects| projects.push(project))?;
        Ok(id)
    }

    pub(super) fn folder(&self, project: Id) -> Result<String, Refusal> {
        let first = self.project(project)?.spaces.first();
        let path = &first.ok_or(Refusal::Missing)?.path;
        Dir::open(Path::new(path)).map_err(|_| Refusal::Unusable)?;
        Ok(path.clone())
    }

    pub(super) fn join(&mut self, project: Id, name: &str, path: &str) -> Result<Id, Refusal> {
        let path = self.usable(path, Some(WORKTREES));
        let path = path.ok_or(Refusal::Unusable)?;
        match self.owner(&path) {
            Some((owner, _)) if owner != project => return Err(Refusal::Taken(owner)),
            Some((_, id)) => {
                self.set_archived(id, false)?;
                return Ok(id);
            }
            None => {}
        }
        self.room(Some(project))?;
        let at = self.at(project)?;
        let space = space(name_from(name), path)?;
        let id = space.id;
        self.change(|projects| {
            if let Some(project) = projects.get_mut(at) {
                project.spaces.push(space);
            }
        })?;
        Ok(id)
    }

    pub(super) fn archive(&mut self, id: Id, archived: bool) -> Result<(), Refusal> {
        let extra = |project: &Project| project.spaces.iter().skip(1).any(|space| space.id == id);
        if !self.projects().iter().any(extra) {
            return Err(Refusal::Missing);
        }
        self.set_archived(id, archived)
    }

    fn set_archived(&mut self, id: Id, archived: bool) -> Result<(), Refusal> {
        self.change(|projects| {
            let mut spaces = projects.iter_mut().flat_map(|project| &mut project.spaces);
            if let Some(space) = spaces.find(|space| space.id == id) {
                space.archived = archived;
            }
        })
    }

    pub(super) fn unopened(
        &self,
        project: Id,
        branches: Vec<Branch>,
    ) -> Result<Vec<String>, Refusal> {
        let spaces = &self.project(project)?.spaces;
        let is_open = |path: &String| {
            let path = canonicalize(path).ok();
            let open =
                |space: &Space| !space.archived && Some(Path::new(&space.path)) == path.as_deref();
            spaces.iter().any(open)
        };
        let unopened = branches.into_iter();
        let unopened = unopened.filter(|branch| !branch.held.as_ref().is_some_and(is_open));
        Ok(unopened
            .take(MAX_BRANCHES)
            .map(|branch| branch.name)
            .collect())
    }

    fn project(&self, id: Id) -> Result<&Project, Refusal> {
        let mut projects = self.projects().iter();
        let project = projects.find(|project| project.id == id);
        project.ok_or(Refusal::Missing)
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
