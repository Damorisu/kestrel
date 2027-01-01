use super::agents::{Desk, eventually, refused, rests, say};
use super::*;
use crate::note::ledger::read;
use kestrel_proto::{Condition, Judged, Ledger, Manner, Notes, Proposal, Provider, Setup, Verdict};

const LEDGER: &str = "---\ntype: ledger\n---\n\n| 번호 | 원문 | 판정 기준 | 상태 | 증거 |\n|---|---|---|---|---|\n| K1 | 표를 그려 | 보인다 | | |\n| K2 | 저장해 | 남는다 | FAIL | |\n";

fn call(id: usize, item: &str, verdict: &str, path: &str, evidence: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"propose_verdict","arguments":{{"path":"{path}","item":"{item}","verdict":"{verdict}","evidence":"{evidence}"}}}}}}"#
    )
}

#[test]
fn an_agent_only_proposes_and_a_person_settles_what_the_file_says() {
    let desk = Desk::new();
    let vault = desk.place.folder("볼트");
    let file = Path::new(&vault).join("원장.md");
    fs::write(&file, LEDGER).unwrap();
    fs::write(Path::new(&vault).join("글.md"), "| 번호 |\n|---|\n| K1 |\n").unwrap();
    let own = std::env::current_exe().unwrap();
    std::os::unix::fs::symlink(own, Path::new(&desk.folder).join("kestrel")).unwrap();
    let requests = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#.to_owned(),
        call(2, "K1", "FAIL", "원장.md", "아직"),
        call(3, "K9", "PASS", "원장.md", "없는 번호"),
        call(4, "K1", "PASS", "글.md", "원장이 아님"),
        call(5, "K1", "통과", "원장.md", "모르는 판정"),
    ];
    let last = call(6, "K1", "PASS", "원장.md", "시험 통과 ghp_0123456789abcdef");
    let requests = requests.join("\n") + "\n";
    fs::write(Path::new(&desk.folder).join("requests"), requests).unwrap();
    let judge = |mode| {
        Some(match mode {
            Mode::Window => Role::App,
            _ => Role::Tool,
        })
    };
    let daemon = desk.place.start_with(judge);
    let mut wire = desk.place.join(Mode::Window);
    let space = desk.space(&mut wire);
    let setup = Setup {
        notes: Some(Notes {
            vault: vault.clone(),
            folder: String::new(),
            adds: false,
        }),
        manner: Manner::Reads,
        ..Setup::usual(Provider::Claude)
    };
    let Ok(Reply::Added(id)) = wire.ask(super::agents::begin(space, setup, "말해")) else {
        panic!()
    };
    rests(&mut wire, id, Condition::Resting);
    say(&mut wire, id, "노트시험").unwrap();
    let answered = |id: usize| desk.read("replies").contains(&format!("\"id\":{id}"));
    eventually(|| (1..=5).all(answered));
    let folder = Path::new(&desk.folder);
    fs::write(folder.join("next"), last + "\n").unwrap();
    fs::rename(folder.join("next"), folder.join("more")).unwrap();
    eventually(|| answered(6));
    let replies = desk.read("replies");
    assert!(
        replies.contains("그런 번호가 없습니다. 있는 번호: K1, K2"),
        "{replies}"
    );
    assert_eq!(replies.matches("\"isError\":true").count(), 3, "{replies}");
    assert!(replies.contains("K1에 PASS를 제안했습니다. 사용자가 보고 확정합니다"));
    assert_eq!(fs::read_to_string(&file).unwrap(), LEDGER);
    let ledger = |wire: &mut Wire| match wire.ask(Call::Ledger {
        vault: vault.clone(),
    }) {
        Ok(Reply::Ledger(ledger)) => ledger,
        other => panic!("{other:?}"),
    };
    let Ledger { proposals, judged } = ledger(&mut wire);
    let [
        Proposal {
            item,
            verdict,
            evidence,
            agent,
            path,
            ..
        },
    ] = &proposals[..]
    else {
        panic!("{proposals:?}")
    };
    assert_eq!(
        (&**path, &**item, *verdict),
        ("원장.md", "K1", Verdict::Pass)
    );
    assert_eq!((&**evidence, *agent), ("시험 통과 •••", id));
    assert!(judged.is_empty());

    let items = read(LEDGER).unwrap();
    let (row, item) = items[0].judged(LEDGER, Verdict::Pass, evidence).unwrap();
    let settled = Judged {
        vault: vault.clone(),
        path: "원장.md".into(),
        item: "K1".into(),
        digest: item.digest(),
    };
    let early = wire.ask(Call::Judge(settled.clone()));
    assert_eq!(refused(early), Refusal::Invalid);
    let mut text = LEDGER.to_owned();
    text.replace_range(items[0].line.clone(), &row);
    fs::write(&file, &text).unwrap();
    wire.ask(Call::Judge(settled.clone())).unwrap();
    let kept = Ledger {
        proposals: Vec::new(),
        judged: vec![settled],
    };
    assert_eq!(ledger(&mut wire), kept);
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    let audit = desk.place.0.join(".kestrel/audit/decisions.jsonl");
    let audit = fs::read_to_string(audit).unwrap();
    assert!(audit.contains("\"act\":\"judged\"") && audit.contains("\"item\":\"K1\""));
    drop(wire);
    daemon.stop();
    let daemon = desk.place.start_with(judge);
    let mut wire = desk.place.join(Mode::Window);
    assert_eq!(ledger(&mut wire), kept);
    drop(wire);
    daemon.stop();
}
