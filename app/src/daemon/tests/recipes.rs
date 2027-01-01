use super::agents::{Desk, begin, follow, refused, rests, seen, told};
use super::*;
use kestrel_proto::{Act, Bond, Condition, Judge, Kin, Manner, Provider, Setup};

#[test]
fn advisors_only_read_and_an_heir_knows_nothing_but_the_record() {
    let desk = Desk::new();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let space = desk.space(&mut wire);
    let usual = Setup::usual(Provider::Claude);
    let mut parent = |setup: Setup, text: &str| {
        let Ok(Reply::Added(id)) = wire.ask(begin(space, setup, text)) else {
            panic!()
        };
        rests(&mut wire, id, Condition::Resting);
        id
    };
    let reads = Setup {
        manner: Manner::Reads,
        ..usual.clone()
    };
    let first = parent(reads.clone(), "표를 물어");
    let id = parent(usual.clone(), "표를 말해");
    let before = desk.read("args");
    let recipe = |of, bond, manner, text: &str| Call::Recipe {
        of,
        bond,
        setup: Setup {
            manner,
            ..usual.clone()
        },
        text: text.to_owned(),
    };
    let mut ask = |of, bond, manner, text: &str| {
        let Ok(Reply::Added(young)) = wire.ask(recipe(of, bond, manner, text)) else {
            panic!()
        };
        let agent = rests(&mut wire, young, Condition::Resting);
        assert_eq!(agent.kin, Some(Kin { of, bond }));
        (agent, follow(&mut wire, young))
    };
    let (advisor, acts) = ask(first, Bond::Advisor, Manner::Reads, "의견을 물어");
    assert_eq!(advisor.setup.manner, Manner::Reads);
    let told_of = "의견을 물어\n\n붙인 노트: 표를 물어";
    assert!(matches!(&acts[0], Act::Told(text) if text.starts_with(told_of)));
    let judged = |act: &Act| {
        let by = Judge::Rule;
        matches!(act, Act::Settled { allowed: false, judge, .. } if *judge == by)
    };
    assert!(acts.iter().any(judged));
    let heard = desk.read("heard");
    let sent = heard
        .lines()
        .find(|line| line.contains("의견을 물어"))
        .unwrap();
    assert!(
        sent.contains("너는 조언자다.") && sent.contains("> 표를 물어"),
        "{sent}"
    );
    let (_, acts) = ask(id, Bond::Heir, Manner::Asks, "이어서 말해");
    assert_eq!(acts[0], told("이어서 말해\n\n붙인 노트: 표를 말해"));
    let heard = desk.read("heard");
    let sent = heard
        .lines()
        .find(|line| line.contains("이어서 말해"))
        .unwrap();
    assert!(
        sent.contains("이어받는다") && sent.contains("알겠습니다"),
        "{sent}"
    );
    let after = desk.read("args");
    assert!(!after[before.len()..].contains("--resume"));
    let Ok(Reply::Answer(answer)) = wire.ask(Call::Answer { id }) else {
        panic!()
    };
    assert_eq!(answer, "알겠습니다");
    for (bond, manner) in [(Bond::Member, Manner::Asks), (Bond::Helper, Manner::Reads)] {
        let call = recipe(id, bond, manner, "해");
        assert_eq!(refused(wire.ask(call)), Refusal::Invalid);
    }
    let nobody = Call::Recipe {
        of: Id::new().unwrap(),
        bond: Bond::Advisor,
        setup: reads,
        text: "해".into(),
    };
    assert_eq!(refused(wire.ask(nobody)), Refusal::Missing);
    super::crew::shelve(&mut wire, first);
    assert!(seen(&mut wire, advisor.id).unwrap().archived);
    drop(wire);
    daemon.stop();
}
