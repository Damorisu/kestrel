use crate::agent::read_name;
use crate::organized::{read_digest, read_note_path};
use crate::project::is_plain;
use crate::{Read, Refusal, is_path, number, object, read_id, read_number, read_text};
use crate::{read_word, text, word};
use kestrel_base::id::Id;
use kestrel_json::Value;

pub const MAX_PROPOSALS: usize = 500;
pub const MAX_JUDGED: usize = 10_000;
pub const MAX_EVIDENCE: usize = 500;
const MAX_ITEM: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Fail,
    Blocked,
    Unverified,
}

const VERDICTS: [(Verdict, &str); 4] = [
    (Verdict::Pass, "PASS"),
    (Verdict::Fail, "FAIL"),
    (Verdict::Blocked, "BLOCKED"),
    (Verdict::Unverified, "UNVERIFIED"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    pub id: Id,
    pub vault: String,
    pub path: String,
    pub item: String,
    pub verdict: Verdict,
    pub evidence: String,
    pub agent: Id,
    pub title: String,
    pub at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judged {
    pub vault: String,
    pub path: String,
    pub item: String,
    pub digest: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ledger {
    pub proposals: Vec<Proposal>,
    pub judged: Vec<Judged>,
}

impl Verdict {
    pub const ALL: [Self; 4] = [Self::Pass, Self::Fail, Self::Blocked, Self::Unverified];

    pub fn name(&self) -> &'static str {
        word(&VERDICTS, self)
    }

    pub fn named(name: &str) -> Option<Self> {
        let mut known = VERDICTS.into_iter();
        let known = known.find(|(_, known)| known.eq_ignore_ascii_case(name.trim()));
        known.map(|(verdict, _)| verdict)
    }
}

pub fn clean_item(item: &str) -> Option<&str> {
    let item = item.trim();
    let fits = (1..=MAX_ITEM).contains(&item.chars().count());
    (fits && is_plain(item)).then_some(item)
}

pub fn clean_evidence(evidence: &str) -> Option<String> {
    let words: Vec<_> = evidence.split_whitespace().collect();
    let evidence = words.join(" ");
    let fits = evidence.chars().nth(MAX_EVIDENCE).is_none();
    (fits && (evidence.is_empty() || is_plain(&evidence))).then_some(evidence)
}

fn read_vault(value: &Value) -> Read<String> {
    let vault = Some(read_text(value, "vault")?).filter(|vault| is_path(vault));
    vault.map(str::to_owned).ok_or(Refusal::Invalid)
}

fn read_item(value: &Value) -> Read<String> {
    let item = read_text(value, "item")?;
    let clean = clean_item(item).filter(|clean| *clean == item);
    clean.map(str::to_owned).ok_or(Refusal::Invalid)
}

pub(crate) fn read_ids(value: &Value) -> Read<Vec<Id>> {
    let ids = value.get("ids").and_then(Value::as_array);
    let ids = ids.filter(|ids| ids.len() <= MAX_PROPOSALS);
    let ids = ids.ok_or(Refusal::Invalid)?.iter();
    let ids = ids.map(|id| Id::parse(id.as_str()?).ok());
    ids.collect::<Option<_>>().ok_or(Refusal::Invalid)
}

impl Judged {
    pub(crate) fn encode(&self) -> Value {
        object([
            ("vault", text(&self.vault)),
            ("path", text(&self.path)),
            ("item", text(&self.item)),
            ("digest", text(&self.digest)),
        ])
    }

    pub(crate) fn decode(value: &Value) -> Read<Self> {
        Ok(Self {
            vault: read_vault(value)?,
            path: read_note_path(value)?,
            item: read_item(value)?,
            digest: read_digest(value, "digest")?,
        })
    }
}

impl Proposal {
    fn encode(&self) -> Value {
        object([
            ("id", text(self.id.to_string())),
            ("vault", text(&self.vault)),
            ("path", text(&self.path)),
            ("item", text(&self.item)),
            ("verdict", text(self.verdict.name())),
            ("evidence", text(&self.evidence)),
            ("agent", text(self.agent.to_string())),
            ("title", text(&self.title)),
            ("at", number(self.at)),
        ])
    }

    fn decode(value: &Value) -> Read<Self> {
        let evidence = read_text(value, "evidence")?;
        let clean = clean_evidence(evidence).filter(|clean| clean == evidence);
        Ok(Self {
            id: read_id(value, "id")?,
            vault: read_vault(value)?,
            path: read_note_path(value)?,
            item: read_item(value)?,
            verdict: read_word(value, "verdict", &VERDICTS)?,
            evidence: clean.ok_or(Refusal::Invalid)?,
            agent: read_id(value, "agent")?,
            title: read_name(value, "title")?,
            at: read_number(value, "at")?,
        })
    }
}

impl Ledger {
    pub fn encode(&self) -> Value {
        let proposals = self.proposals.iter().map(Proposal::encode).collect();
        let judged = self.judged.iter().map(Judged::encode).collect();
        object([
            ("proposals", Value::Array(proposals)),
            ("judged", Value::Array(judged)),
        ])
    }

    pub fn decode(value: &Value) -> Option<Self> {
        let all = |key: &str, most: usize| {
            let all = value.get(key).and_then(Value::as_array);
            all.filter(|all| all.len() <= most)
        };
        let proposals = all("proposals", MAX_PROPOSALS)?
            .iter()
            .map(Proposal::decode);
        let judged = all("judged", MAX_JUDGED)?.iter().map(Judged::decode);
        Some(Self {
            proposals: proposals.collect::<Read<_>>().ok()?,
            judged: judged.collect::<Read<_>>().ok()?,
        })
    }
}
