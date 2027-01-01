use super::agents::{agent as working, told};
use super::profiles::enter;
use super::projects::{Tied, project};
use super::*;
use crate::link::Happening;
use crate::shell::commands::{ADVISE, COMMITTEE, HAND_OVER, TAKE_ANSWER};
use kestrel_proto::{
    Act, Agent, Bond, Call, Checkup, Condition, Kin, Manner, Moment, Overview, Project, Provider,
    Reply,
};

fn checkup(provider: Provider, trouble: Option<&str>) -> Checkup {
    Checkup {
        provider,
        path: None,
        version: Some("1".into()),
        models: Vec::new(),
        trouble: trouble.map(str::to_owned),
        signed_out: false,
    }
}

fn asked(project: &Project, title: &str) -> Agent {
    Agent {
        condition: Condition::Resting,
        trail: vec![Moment {
            at: 1,
            act: Act::Told("해".into()),
        }],
        ..working(project, title)
    }
}

fn seen(tied: &mut Tied, project: &Project, agents: &[Agent], second: Option<&str>) {
    tied.happen([Happening::Overview(Overview {
        projects: vec![project.clone()],
        agents: agents.to_vec(),
        checkups: vec![
            checkup(Provider::Claude, None),
            checkup(Provider::Codex, second),
        ],
        ..Overview::default()
    })]);
}

fn called(tied: &Tied) -> Vec<(Bond, Provider, Manner, String)> {
    let calls = tied.asks().into_iter();
    let calls = calls.filter_map(|call| match call {
        Call::Recipe {
            bond, setup, text, ..
        } => Some((bond, setup.provider, setup.manner, text)),
        _ => None,
    });
    calls.collect()
}

#[test]
fn counsel_is_asked_by_hand_and_its_answer_waits_in_the_composer() {
    let hawk = project("매", None);
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    let first = asked(&hawk, "설계");
    seen(&mut tied, &hawk, std::slice::from_ref(&first), Some("없음"));
    press_text(&mut tied.shell, Area::Tree, "설계");
    assert!(tied.can(ADVISE) && !tied.can(TAKE_ANSWER));
    command(&mut tied.shell, COMMITTEE);
    assert!(told(&tied).1.contains("도구가 둘 있어야"));
    seen(&mut tied, &hawk, std::slice::from_ref(&first), None);
    press_text(&mut tied.shell, Area::Tree, "설계");
    command(&mut tied.shell, ADVISE);
    typed(&mut tied.shell, "codex");
    enter(&mut tied, true);
    assert_eq!(tied.sees(Area::Results), "codex|묻기");
    let usual = "지금까지 한 일에서 빠뜨린 것과 위험을 짚어 줘".to_owned();
    enter(&mut tied, false);
    assert_eq!(called(&tied), []);
    command(&mut tied.shell, ADVISE);
    typed(&mut tied.shell, "codex");
    enter(&mut tied, true);
    enter(&mut tied, true);
    let reads = Manner::Reads;
    assert_eq!(
        called(&tied),
        [(Bond::Advisor, Provider::Codex, reads, usual)]
    );
    command(&mut tied.shell, COMMITTEE);
    typed(&mut tied.shell, "맞나");
    enter(&mut tied, true);
    let member = |provider| (Bond::Member, provider, reads, "맞나".to_owned());
    assert_eq!(
        called(&tied),
        [member(Provider::Claude), member(Provider::Codex)]
    );
    command(&mut tied.shell, HAND_OVER);
    typed(&mut tied.shell, "codex");
    enter(&mut tied, true);
    enter(&mut tied, true);
    let heir = (
        Bond::Heir,
        Provider::Codex,
        Manner::Asks,
        "이어서 해 줘".to_owned(),
    );
    assert_eq!(called(&tied), [heir]);

    let kin = |title: &str| Agent {
        kin: Some(Kin {
            of: first.id,
            bond: Bond::Member,
        }),
        ..asked(&hawk, title)
    };
    let (one, two) = (kin("첫 의견"), kin("둘째 의견"));
    seen(
        &mut tied,
        &hawk,
        &[first.clone(), one.clone(), two.clone()],
        None,
    );
    press_text(&mut tied.shell, Area::Tree, "첫 의견");
    assert!(tied.can(TAKE_ANSWER));
    command(&mut tied.shell, TAKE_ANSWER);
    let answers: Vec<_> = tied
        .asks()
        .into_iter()
        .filter(|call| matches!(call, Call::Answer { .. }))
        .collect();
    assert_eq!(
        answers,
        [Call::Answer { id: one.id }, Call::Answer { id: two.id }]
    );
    for (call, text) in answers.into_iter().zip(["좋다\n둘째 줄", "아니다"]) {
        let answer = Ok(Reply::Answer(text.to_owned()));
        tied.happen([Happening::Answer(call, answer)]);
    }
    assert_eq!(tied.shell.talk().unwrap().agent, Some(first.id));
    let written = tied.shell.talk().unwrap().composer.text().to_owned();
    assert_eq!(
        written,
        "첫 의견 (claude)의 답:\n\n> 좋다\n> 둘째 줄\n\n\n둘째 의견 (claude)의 답:\n\n> 아니다\n\n"
    );
    assert!(tied.asks().is_empty());
}
