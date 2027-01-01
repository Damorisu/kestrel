use super::store::{load, save};
use crate::note::ledger::read;
use kestrel_base::id::Id;
use kestrel_proto::{Judged, Ledger, MAX_JUDGED, MAX_PROPOSALS, Proposal, Refusal};
use kestrel_sys::fs::Dir;
use kestrel_vault::Vault;
use std::path::Path;

const FILE: &str = "ledgers.json";
const ALL: &str = "ledger";

pub(super) struct Book {
    state: Dir,
    all: Option<Ledger>,
    pub(super) serial: u64,
}

pub(super) fn is_there(judged: &Judged) -> Result<(), Refusal> {
    let vault = Vault::open(Path::new(&judged.vault)).map_err(|_| Refusal::Unusable)?;
    let text = vault.read(&judged.path).map_err(|_| Refusal::Missing)?;
    let mut items = read(&text).ok_or(Refusal::Invalid)?.into_iter();
    let same = items.any(|one| one.name == judged.item && one.digest() == judged.digest);
    same.then_some(()).ok_or(Refusal::Invalid)
}

impl Book {
    pub(super) fn open(state: Dir) -> Self {
        let all = load(&state, FILE).and_then(|saved| match saved {
            None => Some(Ledger::default()),
            Some(saved) => Ledger::decode(saved.get(ALL)?),
        });
        Self {
            state,
            all,
            serial: 0,
        }
    }

    fn change(&mut self, change: impl FnOnce(&mut Ledger)) -> Result<(), Refusal> {
        let mut next = self.all.clone().ok_or(Refusal::Unsaved)?;
        change(&mut next);
        save(&self.state, FILE, [(ALL, next.encode())]).ok_or(Refusal::Unsaved)?;
        self.all = Some(next);
        self.serial += 1;
        Ok(())
    }

    pub(super) fn of(&self, vault: &str) -> Ledger {
        let all = self.all.iter();
        let proposals = all.clone().flat_map(|all| &all.proposals);
        let judged = all.flat_map(|all| &all.judged);
        Ledger {
            proposals: proposals
                .filter(|one| one.vault == vault)
                .cloned()
                .collect(),
            judged: judged.filter(|one| one.vault == vault).cloned().collect(),
        }
    }

    pub(super) fn propose(&mut self, new: Proposal) -> Result<Vec<Proposal>, Refusal> {
        let item = |one: &Proposal| {
            (&*one.vault, &*one.path, &*one.item) == (&*new.vault, &*new.path, &*new.item)
        };
        let all = self.all.iter().flat_map(|all| &all.proposals);
        let others = all.filter(|one| item(one) && one.agent != new.agent);
        let others = others.cloned().collect();
        self.change(|all| {
            let own = |one: &Proposal| item(one) && one.agent == new.agent;
            all.proposals.retain(|one| !own(one));
            let extra = (all.proposals.len() + 1).saturating_sub(MAX_PROPOSALS);
            all.proposals.drain(..extra);
            all.proposals.push(new.clone());
        })?;
        Ok(others)
    }

    pub(super) fn judge(&mut self, new: Judged) -> Result<(), Refusal> {
        self.change(|all| {
            let item = (&*new.vault, &*new.path, &*new.item);
            all.proposals
                .retain(|one| (&*one.vault, &*one.path, &*one.item) != item);
            all.judged
                .retain(|one| (&*one.vault, &*one.path, &*one.item) != item);
            let extra = (all.judged.len() + 1).saturating_sub(MAX_JUDGED);
            all.judged.drain(..extra);
            all.judged.push(new.clone());
        })
    }

    pub(super) fn dismiss(&mut self, ids: &[Id]) -> Result<(), Refusal> {
        self.change(|all| all.proposals.retain(|one| !ids.contains(&one.id)))
    }
}
