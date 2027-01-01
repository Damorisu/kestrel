use super::agents::told;
use super::notes::Folder;
use super::profiles::enter;
use super::projects::{Tied, project};
use super::*;
use crate::link::Happening;
use crate::note::ledger::read;
use crate::shell::commands::{CLOSE_TAB, JUDGE, READ_OR_EDIT};
use kestrel_base::id::Id as Key;
use kestrel_proto::{Call, Judged, Ledger, Overview, Project, Proposal, Refusal, Reply, Verdict};
use kestrel_ui::Motion;

const TEXT: &str = "---\ntype: ledger\n---\n\n| 번호 | 원문 | 판정 기준 | 상태 | 증거 |\n|---|---|---|---|---|\n| K1 | 표를 그려 | 보인다 | PASS | 사진 |\n| K2 | 저장해 | 남는다 | FAIL | |\n| K3 | 지워 | 없다 | | |\n";

fn seen(tied: &mut Tied, project: &Project, organized: u64) {
    tied.happen([Happening::Overview(Overview {
        projects: vec![project.clone()],
        organized,
        ..Overview::default()
    })]);
}

fn asked(tied: &Tied) -> Vec<Call> {
    let asked = tied.asks().into_iter();
    asked
        .filter(|call| matches!(call, Call::Judge(_) | Call::Dismiss { .. }))
        .collect()
}

#[test]
fn what_a_person_did_not_settle_stays_open() {
    let folder = Folder::new();
    folder.write("원장.md", TEXT);
    folder.write("글.md", "글\n");
    let hawk = project("매", None);
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    tied.shell.open_vault(&folder.0).unwrap();
    seen(&mut tied, &hawk, 1);
    let root = tied.asks().into_iter().find_map(|call| match call {
        Call::Ledger { vault } => Some(vault),
        _ => None,
    });
    let root = root.unwrap();
    press_text(&mut tied.shell, Area::Tree, "글");
    assert!(!tied.can(JUDGE));
    press_text(&mut tied.shell, Area::Tree, "원장");
    assert!(tied.can(JUDGE));
    let hear = |tied: &mut Tied, ledger: Ledger| {
        let vault = root.clone();
        let answer = Ok(Reply::Ledger(ledger));
        tied.happen([Happening::Answer(Call::Ledger { vault }, answer)]);
    };
    hear(&mut tied, Ledger::default());
    let records = tied.sees(Area::Records);
    assert!(
        records.contains("남은 3 / 3") && records.contains("PASS · 확인"),
        "{records}"
    );
    let propose = |item: &str, verdict, evidence: &str| Proposal {
        id: Key::new().unwrap(),
        vault: root.clone(),
        path: "원장.md".into(),
        item: item.into(),
        verdict,
        evidence: evidence.into(),
        agent: Key::new().unwrap(),
        title: "검토".into(),
        at: 1,
    };
    let first = read(TEXT).unwrap();
    let judged = |item: &str, digest: String| Judged {
        vault: root.clone(),
        path: "원장.md".into(),
        item: item.into(),
        digest,
    };
    let ledger = Ledger {
        proposals: vec![
            propose("K2", Verdict::Pass, "저장 시험"),
            propose("K2", Verdict::Pass, "다시 봄"),
            propose(
                "K3",
                Verdict::Blocked,
                &format!("권한 없음 {}끝", "가".repeat(60)),
            ),
        ],
        judged: vec![judged("K1", first[0].digest())],
    };
    hear(&mut tied, ledger.clone());
    assert!(told(&tied).1.contains("K3에 BLOCKED 제안이 왔습니다"));
    let records = tied.sees(Area::Records);
    assert!(
        records.contains("남은 2 / 3") && records.contains("제안 PASS · 2"),
        "{records}"
    );
    press_text(&mut tied.shell, Area::Records, "K2 저장해");
    let rows = tied.sees(Area::Results);
    assert!(
        rows.contains("지금 FAIL|저장해|판정 기준|남는다|저장 시험 — 검토|제안대로 PASS"),
        "{rows}"
    );
    enter(&mut tied, false);
    assert_eq!(asked(&tied), []);
    assert_eq!(folder.read("원장.md"), TEXT);
    command(&mut tied.shell, JUDGE);
    enter(&mut tied, true);
    typed(&mut tied.shell, "직접 | 봄");
    enter(&mut tied, true);
    let text = folder.read("원장.md");
    let row = "| K2 | 저장해 | 남는다 | PASS | 직접 \\| 봄 |";
    assert_eq!(text, TEXT.replace("| K2 | 저장해 | 남는다 | FAIL | |", row));
    let digest = read(&text).unwrap()[1].digest();
    let judge = Call::Judge(judged("K2", digest));
    assert_eq!(asked(&tied), std::slice::from_ref(&judge));
    tied.happen([Happening::Answer(judge.clone(), Err(Refusal::Invalid))]);
    assert!(told(&tied).1.contains("다시 확정하세요"));
    tied.happen([Happening::Answer(judge, Ok(Reply::Done))]);
    assert!(told(&tied).1.contains("K2의 판정을 확정했습니다"));
    press_text(&mut tied.shell, Area::Records, "K3 지워");
    let rows = tied.sees(Area::Results);
    let below = format!("검토|제안대로 BLOCKED|권한 없음 {}|", "가".repeat(27));
    assert!(rows.contains(&below) && rows.contains("가끝|"), "{rows}");
    typed(&mut tied.shell, "");
    let rows = tied.sees(Area::Results);
    assert!(rows.contains("증거를 적으세요|직접 PASS"), "{rows}");
    for _ in 0..5 {
        press(&mut tied.shell, NamedKey::Down, Modifiers::NONE);
    }
    enter(&mut tied, true);
    let ids = vec![ledger.proposals[2].id];
    assert_eq!(asked(&tied), [Call::Dismiss { ids }]);
    assert_eq!(folder.read("원장.md"), text);
}

#[test]
fn a_table_that_changed_outside_is_not_settled() {
    let folder = Folder::new();
    folder.write("원장.md", TEXT);
    let hawk = project("매", None);
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    tied.shell.open_vault(&folder.0).unwrap();
    seen(&mut tied, &hawk, 1);
    press_text(&mut tied.shell, Area::Tree, "원장");
    let judge = |tied: &mut Tied| {
        command(&mut tied.shell, JUDGE);
        typed(&mut tied.shell, "K2");
        enter(tied, true);
        typed(&mut tied.shell, "봄");
    };
    judge(&mut tied);
    let other = TEXT.replace("저장해", "저장하지 마");
    folder.write("원장.md", &other);
    enter(&mut tied, true);
    assert!(told(&tied).1.contains("표가 바뀌어"), "{:?}", told(&tied));
    assert_eq!(folder.read("원장.md"), other);
    assert_eq!(asked(&tied), []);
    folder.write("원장.md", &other.replace("| FAIL |", "| TODO |"));
    command(&mut tied.shell, CLOSE_TAB);
    press_text(&mut tied.shell, Area::Tree, "원장");
    judge(&mut tied);
    let waits = other.replace("| FAIL |", "| WAIT |");
    folder.write("원장.md", &waits);
    enter(&mut tied, true);
    assert!(told(&tied).1.contains("표가 바뀌어"), "{:?}", told(&tied));
    assert_eq!(folder.read("원장.md"), waits);
    folder.write("원장.md", &other);
    command(&mut tied.shell, CLOSE_TAB);
    press_text(&mut tied.shell, Area::Tree, "원장");
    command(&mut tied.shell, READ_OR_EDIT);
    let to = Motion::TextEnd;
    send(
        &mut tied.shell,
        Event::Edit(Edit::Move { to, shift: false }),
    );
    typed(&mut tied.shell, "\n쓰던 글\n");
    judge(&mut tied);
    let third = other.replace("지워", "두어");
    folder.write("원장.md", &third);
    enter(&mut tied, true);
    assert!(
        folder
            .read("원장 (충돌).md")
            .contains("| K2 | 저장하지 마 | 남는다 | PASS | 봄 |")
    );
    assert_eq!(asked(&tied), []);
    assert_eq!(folder.read("원장.md"), third);
}
