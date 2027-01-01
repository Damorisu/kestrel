use super::asks::UNSURE;
use super::flow::width;
use super::places::{FIRST, Purpose, row};
use super::{Palette, Shell};
use crate::note::ledger::{Item, read};
use crate::note::shorten;
use kestrel_proto::{Call, Judged, Ledger, Proposal, Verdict, clean_evidence};
use kestrel_ui::{Id, Measure, Result, Role, Row};

const HINT: &str = "증거 한 줄 (비우면 제안에 적힌 증거)";
const ITEMS: &str = "판정할 항목";
const STANDARD: &str = "판정 기준";
const NO_EVIDENCE: &str = "증거를 적으세요";
const TOO_LONG: &str = "증거는 500자까지입니다";
const APART: &str = "표가 바뀌어 판정을 적지 못했습니다. 다시 골라 주세요";
const DIRECT: u64 = FIRST + 1_000;
const DISMISS: u64 = FIRST + 2_000;
const EVIDENCE: u64 = FIRST + 3_000;
const TOLD: u64 = FIRST + 10_000_000;
const MAX_LINES: u64 = 100;
const MAX_TOLD: usize = 3;
const WITHIN: usize = 52;
const BESIDE: usize = 40;
const BELOW: usize = 64;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Docket {
    item: Item,
    proposals: Vec<Proposal>,
    is_judged: bool,
}

const fn label(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Pass => "PASS",
        Verdict::Fail => "FAIL",
        Verdict::Blocked => "BLOCKED",
        Verdict::Unverified => "UNVERIFIED",
    }
}

fn folded(text: &str, room: usize) -> Vec<String> {
    let (mut lines, mut line, mut used) = (Vec::new(), String::new(), 0);
    for ch in text.chars() {
        if used + width(ch) > room {
            lines.push(std::mem::take(&mut line));
            used = 0;
        }
        used += width(ch);
        line.push(ch);
    }
    lines.push(line);
    lines
}

fn told(text: &str, detail: String, from: u64) -> impl Iterator<Item = Row> {
    let mut detail = Some(detail);
    let lines = folded(text, WITHIN).into_iter().take(MAX_TOLD);
    lines.zip(from..).map(move |(line, id)| Row {
        detail: detail.take().unwrap_or_default(),
        ..row(Id(id), line, false)
    })
}

fn names(item: &Item) -> String {
    shorten(&format!("{} {}", item.name, item.told))
}

impl Docket {
    fn of(item: Item, path: &str, ledger: Option<&Ledger>) -> Self {
        let proposals = ledger.into_iter().flat_map(|one| &one.proposals);
        let proposals = proposals.filter(|one| one.path == path && one.item == item.name);
        let digest = item.digest();
        let mut judged = ledger.into_iter().flat_map(|one| &one.judged);
        let same =
            |one: &Judged| (&*one.path, &*one.item, &*one.digest) == (path, &*item.name, &*digest);
        Self {
            proposals: proposals.cloned().collect(),
            is_judged: judged.any(same),
            item,
        }
    }

    pub(super) fn is_left(&self) -> bool {
        self.item.verdict != Verdict::Pass || !self.is_judged
    }

    fn standing(&self) -> String {
        let count = self.proposals.len();
        let first = self.proposals.first().map(|one| one.verdict);
        let agrees = |one: &Proposal| Some(one.verdict) == first;
        match first {
            Some(verdict) if count == 1 => format!("제안 {}", label(verdict)),
            Some(verdict) if self.proposals.iter().all(agrees) => {
                format!("제안 {} · {count}", label(verdict))
            }
            Some(_) => format!("제안 갈림 · {count}"),
            None if self.item.verdict == Verdict::Pass && !self.is_judged => {
                "PASS · 확인 안 됨".to_owned()
            }
            None => label(self.item.verdict).to_owned(),
        }
    }

    pub(super) fn row(&self) -> (String, String) {
        (names(&self.item), self.standing())
    }

    pub(super) const fn start(&self) -> usize {
        self.item.line.start
    }

    fn evidence(&self, one: &Proposal, written: &str) -> Option<String> {
        let written = clean_evidence(written)?;
        Some(if written.is_empty() {
            one.evidence.clone()
        } else {
            written
        })
    }

    pub(super) fn rows(&self, written: &str) -> Vec<Row> {
        let proposals = self.proposals.iter().zip(0..).flat_map(|(one, at)| {
            let (evidence, who) = (self.evidence(one, written), shorten(&one.title));
            let mut more = Vec::new();
            let detail = match &evidence {
                None => TOO_LONG.to_owned(),
                Some(evidence) => match folded(&format!("{evidence} — {who}"), BESIDE).as_slice()
                {
                    [whole] => whole.clone(),
                    _ => {
                        more = folded(evidence, BELOW);
                        who
                    }
                },
            };
            let title = format!("제안대로 {}", label(one.verdict));
            let head = Row {
                detail,
                ..row(Id(FIRST + at), title, evidence.is_some())
            };
            let first = EVIDENCE + at * MAX_LINES;
            let more = more.into_iter().zip(first..).map(|(line, id)| Row {
                depth: 1,
                ..row(Id(id), line, false)
            });
            [head].into_iter().chain(more)
        });
        let typed = clean_evidence(written);
        let direct = Verdict::ALL.into_iter().zip(DIRECT..).map(|(verdict, id)| {
            let detail = match typed.as_deref() {
                None => TOO_LONG,
                Some("") if verdict != Verdict::Unverified => NO_EVIDENCE,
                Some(evidence) => evidence,
            };
            let enabled = typed.as_deref() == Some(detail);
            Row {
                detail: detail.to_owned(),
                ..row(Id(id), format!("직접 {}", label(verdict)), enabled)
            }
        });
        let dismiss = (!self.proposals.is_empty()).then(|| Row {
            detail: "노트는 그대로 둡니다".to_owned(),
            ..row(Id(DISMISS), "제안 반려", true)
        });
        let item = &self.item;
        let now = format!("지금 {}", label(item.verdict));
        let standard = Some(&item.standard).filter(|text| !text.is_empty());
        let standard = standard.map(|text| told(text, STANDARD.to_owned(), TOLD + MAX_LINES));
        let asked = told(&item.told, now, TOLD).chain(standard.into_iter().flatten());
        let rows = asked.chain(proposals).chain(direct).chain(dismiss);
        rows.collect()
    }

    fn verdict(&self, chosen: Id, written: &str) -> Option<(Verdict, String)> {
        let mut proposals = self.proposals.iter().zip(FIRST..);
        if let Some((one, _)) = proposals.find(|(_, id)| Id(*id) == chosen) {
            return Some((one.verdict, self.evidence(one, written)?));
        }
        let mut direct = Verdict::ALL.into_iter().zip(DIRECT..);
        let (verdict, _) = direct.find(|(_, id)| Id(*id) == chosen)?;
        Some((verdict, clean_evidence(written)?))
    }
}

impl Shell {
    pub(super) fn is_ledger(&self) -> bool {
        self.note().is_some_and(|note| {
            let mut all = note.study.meta.properties.iter();
            all.any(|one| {
                one.name == "type" && one.value.to_string().eq_ignore_ascii_case("ledger")
            })
        })
    }

    pub(super) fn docket(&self) -> Option<Vec<Docket>> {
        let note = self.note().filter(|_| self.is_ledger())?;
        let items = read(note.editor.text())?.into_iter();
        let ledger = self.projects.ledger();
        Some(
            items
                .map(|item| Docket::of(item, &note.path, ledger))
                .collect(),
        )
    }

    pub(super) fn ask_items(&mut self, measure: &dyn Measure) -> Result<()> {
        let mut all = self.docket().unwrap_or_default();
        all.sort_by_key(|one| (one.proposals.is_empty(), !one.is_left()));
        let rows = all.iter().zip(FIRST..).map(|(one, id)| {
            let (title, detail) = one.row();
            Row {
                detail,
                ..row(Id(id), title, true)
            }
        });
        let palette = Palette::new(rows.collect(), ITEMS)?;
        self.ask(Purpose::Items(all), palette, measure)
    }

    pub(super) fn ask_judge(&mut self, start: usize, measure: &dyn Measure) -> Result<()> {
        let mut all = self.docket().into_iter().flatten();
        let Some(one) = all.find(|one| one.start() == start) else {
            return Ok(());
        };
        let palette = Palette::new(Vec::new(), &format!("{} · {HINT}", one.item.name))?;
        self.ask(Purpose::Judge(Box::new(one)), palette, measure)
    }

    pub(super) fn judge(&mut self, docket: &Docket, chosen: Id, written: &str) -> Result<()> {
        if !self.is_pressed() {
            self.warn(UNSURE);
            return Ok(());
        }
        if chosen == Id(DISMISS) {
            let ids = docket.proposals.iter().map(|one| one.id).collect();
            self.projects.ask(Call::Dismiss { ids });
            return Ok(());
        }
        let (Some((verdict, evidence)), Some(vault)) = (
            docket.verdict(chosen, written),
            self.open_vault_path().map(str::to_owned),
        ) else {
            return Ok(());
        };
        if let Some((notes, id)) = self.notes.as_mut().zip(self.tabs.selected()) {
            let _ = notes.look(id);
        }
        let Some(note) = self.note_mut() else {
            return Ok(());
        };
        let (text, path) = (note.editor.text(), note.path.clone());
        let is_same = read(text).is_some_and(|all| all.contains(&docket.item));
        let made = docket.item.judged(text, verdict, &evidence);
        let Some((row, item)) = made.filter(|_| is_same) else {
            self.warn(APART);
            return Ok(());
        };
        let (id, rewritten) = (note.id, note.rewrite(docket.item.line.clone(), &row));
        let saved = match rewritten {
            Ok(()) => self.save_all(vec![id]),
            Err(error) => Err(error.into()),
        };
        self.tell(saved)?;
        let note = self.note();
        if note.is_some_and(|note| !note.is_unsaved() && note.path == path) {
            self.projects.ask(Call::Judge(Judged {
                vault,
                path,
                digest: item.digest(),
                item: item.name,
            }));
        }
        Ok(())
    }

    pub(super) fn hear_ledger(&mut self, vault: &str, ledger: Ledger) {
        if !self.projects.asks_of(vault) {
            return;
        }
        let old = self.projects.put_ledger(ledger);
        let known = |one: &Proposal| {
            let mut old = old.iter().flat_map(|old| &old.proposals);
            old.any(|old| old.id == one.id)
        };
        let all = self.projects.ledger().into_iter();
        let mut all = all.flat_map(|ledger| &ledger.proposals).rev();
        if let Some(new) = all.find(|one| old.is_some() && !known(one)) {
            let told = format!(
                "{}에 {} 제안이 왔습니다: {}",
                new.item,
                label(new.verdict),
                shorten(&new.path)
            );
            self.notice = Some((Role::Focus, told));
        }
    }
}
