use super::Event;
use super::session::{Field, grown, owner};
use super::store::{load, save};
use kestrel_base::id::Id;
use kestrel_json::Value;
use kestrel_proto::{Refusal, is_path};
use kestrel_sys::fs::Dir;
use kestrel_vault::{Error, Kind, Result as Read, Vault, title_from};
use std::path::Path;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::thread;

const FILE: &str = "journal.json";
const VAULT: &str = "vault";
const FOLDER: &str = "에이전트";
const QUEUE: usize = 256;
const TRIES: usize = 4;

pub(super) struct Job {
    pub(super) agent: Id,
    pub(super) vault: String,
    pub(super) path: Option<String>,
    pub(super) title: String,
    pub(super) fields: Vec<Field>,
    pub(super) sections: Vec<String>,
    pub(super) upto: u64,
}

pub(super) struct Entry {
    pub(super) vault: String,
    pub(super) path: Option<String>,
    pub(super) upto: u64,
}

pub(super) struct Journal {
    state: Dir,
    vault: Option<String>,
    jobs: Option<SyncSender<Job>>,
    tell: SyncSender<Event>,
}

fn moved(vault: &Vault, agent: &str) -> Read<Option<String>> {
    let entries = vault.scan()?;
    let mut notes = entries.iter().filter(|entry| entry.kind == Kind::Note);
    let is_it = |path: &str| {
        let text = vault.read(path).unwrap_or_default();
        text.contains(agent) && owner(&text).as_deref() == Some(agent)
    };
    let found = notes.find(|entry| is_it(&entry.path));
    Ok(found.map(|entry| entry.path.clone()))
}

pub(super) fn begin(vault: &Vault, folder: &str, title: &str) -> Read<String> {
    match vault.create_in(folder, title) {
        Err(Error::Taken) => vault.create(folder, title),
        made => made,
    }
}

fn write(job: &Job) -> Read<Option<String>> {
    let vault = Vault::open(Path::new(&job.vault))?;
    let agent = job.agent.to_string();
    let mut path = match &job.path {
        Some(path) => path.clone(),
        None => begin(&vault, FOLDER, &title_from(&job.title, ""))?,
    };
    for _ in 0..TRIES {
        let old = match vault.read(&path) {
            Err(Error::Missing) => {
                let Some(found) = moved(&vault, &agent)? else {
                    return Ok(None);
                };
                path = found;
                continue;
            }
            old => old?,
        };
        if job.path.is_some() && owner(&old).as_deref() != Some(&*agent) {
            return Ok(None);
        }
        let Some(new) = grown(&old, &job.fields, &job.sections) else {
            return Ok(None);
        };
        match vault.save(&path, &old, &new) {
            Err(Error::Changed | Error::Missing) => {}
            saved => return saved.map(|()| Some(path)),
        }
    }
    Err(Error::Changed)
}

impl Journal {
    pub(super) fn open(state: Dir, tell: SyncSender<Event>) -> Self {
        let saved = load(&state, FILE).flatten();
        let vault = saved.as_ref().and_then(|saved| saved.get(VAULT));
        let vault = vault.and_then(Value::as_str).filter(|path| is_path(path));
        Self {
            vault: vault.map(str::to_owned),
            state,
            jobs: None,
            tell,
        }
    }

    pub(super) fn vault(&self) -> Option<&String> {
        self.vault.as_ref()
    }

    pub(super) fn keep_in(&mut self, vault: Option<String>) -> Result<(), Refusal> {
        if let Some(path) = &vault {
            Vault::open(Path::new(path)).map_err(|_| Refusal::Unusable)?;
        }
        let told = vault.clone().map_or(Value::Null, Value::String);
        save(&self.state, FILE, [(VAULT, told)]).ok_or(Refusal::Unsaved)?;
        self.vault = vault;
        Ok(())
    }

    pub(super) fn send(&mut self, job: Job) -> bool {
        if self.jobs.is_none() {
            let (send, jobs) = sync_channel::<Job>(QUEUE);
            let tell = self.tell.clone();
            let builder = thread::Builder::new().name("journal".to_owned());
            let started = builder.spawn(move || {
                for job in jobs {
                    let kept = write(&job).map(|path| Entry {
                        vault: job.vault,
                        path,
                        upto: job.upto,
                    });
                    if tell.send(Event::Journaled(job.agent, kept.ok())).is_err() {
                        return;
                    }
                }
            });
            self.jobs = started.is_ok().then_some(send);
        }
        let jobs = self.jobs.as_ref();
        jobs.is_some_and(|jobs| jobs.try_send(job).is_ok())
    }
}
