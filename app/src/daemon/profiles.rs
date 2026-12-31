use super::agent::locate;
use super::store::{load, save};
use kestrel_guard::{mask_command, mask_text};
use kestrel_proto::{MAX_PROFILES, Profile, Refusal, Setup, decode_profiles, encode_profiles};
use kestrel_sys::fs::Dir;
use std::path::{Path, PathBuf};

const FILE: &str = "config.json";
const PROFILES: &str = "profiles";

pub(super) struct Profiles {
    home: PathBuf,
    dir: Dir,
    all: Option<Vec<Profile>>,
}

fn read(dir: &Dir) -> Option<Vec<Profile>> {
    match load(dir, FILE)? {
        None => Some(Vec::new()),
        Some(saved) => decode_profiles(saved.get(PROFILES)?),
    }
}

pub(super) fn is_sound(setup: &Setup) -> bool {
    let command = setup.command.as_deref().unwrap_or_default();
    let model = setup.model.as_deref().unwrap_or_default();
    mask_command(command) == command && mask_text(model) == model
}

impl Profiles {
    pub(super) fn open(home: &Path, dir: Dir) -> Self {
        let home = home.to_owned();
        let all = read(&dir);
        Self { home, dir, all }
    }

    pub(super) fn all(&self) -> &[Profile] {
        self.all.as_deref().unwrap_or_default()
    }

    fn change(&mut self, change: impl FnOnce(&mut Vec<Profile>)) -> Result<(), Refusal> {
        let mut next = self.all.clone().ok_or(Refusal::Unsaved)?;
        change(&mut next);
        let saved = save(&self.dir, FILE, [(PROFILES, encode_profiles(&next))]);
        saved.ok_or(Refusal::Unsaved)?;
        self.all = Some(next);
        Ok(())
    }

    fn at(&self, name: &str) -> Option<usize> {
        self.all().iter().position(|one| one.name == name)
    }

    pub(super) fn keep(&mut self, profile: Profile) -> Result<(), Refusal> {
        let shows = [&profile.name, &profile.note].map(|text| mask_text(text) == *text);
        if !is_sound(&profile.setup) || shows.contains(&false) {
            return Err(Refusal::Invalid);
        }
        if profile.setup.is_plain() {
            locate(&self.home, &profile.setup)?;
        }
        let at = self.at(&profile.name);
        if at.is_none() && self.all().len() >= MAX_PROFILES {
            return Err(Refusal::Full);
        }
        self.change(|all| match at.and_then(|at| all.get_mut(at)) {
            Some(old) => *old = profile,
            None => all.push(profile),
        })
    }

    pub(super) fn forget(&mut self, name: &str) -> Result<(), Refusal> {
        self.at(name).ok_or(Refusal::Missing)?;
        self.change(|all| all.retain(|one| one.name != name))
    }
}
