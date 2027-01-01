use super::agents::{agent, told};
use super::profiles::enter;
use super::projects::{Tied, project};
use super::*;
use crate::link::Happening;
use crate::shell::commands::{ADOPT, REOPEN, SEND};
use kestrel_base::id::Id as Key;
use kestrel_proto::{
    Agent, Call, Condition, Overview, Project, Provider, Refusal, Reply, Session, Setup, Terminal,
};

fn rested(project: &Project, title: &str, provider: Provider) -> Agent {
    Agent {
        condition: Condition::Resting,
        setup: Setup::usual(provider),
        ..agent(project, title)
    }
}

fn seen(tied: &mut Tied, project: &Project, agents: &[Agent], terminals: &[Terminal]) {
    tied.happen([Happening::Overview(Overview {
        projects: vec![project.clone()],
        agents: agents.to_vec(),
        terminals: terminals.to_vec(),
        ..Overview::default()
    })]);
}

fn asked(tied: &Tied) -> Vec<Call> {
    let asked = tied.asks().into_iter();
    let asked = asked.filter(|call| {
        matches!(
            call,
            Call::Reopen { .. } | Call::Show { .. } | Call::Sessions { .. } | Call::Adopt { .. }
        )
    });
    asked.collect()
}

#[test]
fn an_agent_is_reopened_by_hand_and_stays_read_only_meanwhile() {
    let hawk = project("매", None);
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    let one = rested(&hawk, "설계", Provider::Claude);
    let other = rested(&hawk, "검토", Provider::Codex);
    let busy = agent(&hawk, "바쁨");
    let all = [one.clone(), other, busy];
    seen(&mut tied, &hawk, &all, &[]);
    for (title, can) in [("검토", false), ("바쁨", false), ("설계", true)] {
        press_text(&mut tied.shell, Area::Tree, title);
        assert_eq!(tied.can(REOPEN), can, "{title}");
    }
    command(&mut tied.shell, REOPEN);
    assert!(tied.sees(Area::Results).contains("그대로 두기"));
    enter(&mut tied, true);
    assert_eq!(asked(&tied), []);
    for pressed in [false, true] {
        command(&mut tied.shell, REOPEN);
        typed(&mut tied.shell, "이어 열기");
        enter(&mut tied, pressed);
        let wanted = [Call::Reopen { id: one.id }];
        assert_eq!(asked(&tied), if pressed { &wanted[..] } else { &[] });
    }
    let away = Agent {
        away: true,
        ..one.clone()
    };
    let terminal = Terminal {
        agent: Some(one.id),
        ..super::terminals::terminal(&hawk, 1, None)
    };
    seen(&mut tied, &hawk, &[away], std::slice::from_ref(&terminal));
    press_text(&mut tied.shell, Area::Tree, "설계");
    let tree = tied.sees(Area::Tree);
    assert!(tree.contains("Ghostty에 열림"), "{tree}");
    assert!(tied.sees(Area::Tree).contains("이어 열기 1"));
    super::terminals::double_click(&mut tied, Area::Tree, "설계");
    typed(&mut tied.shell, "더 해 줘");
    command(&mut tied.shell, SEND);
    assert!(told(&tied).1.contains("그 탭에서 끝내면"));
    assert!(
        tied.asks()
            .iter()
            .all(|call| !matches!(call, Call::Say { .. }))
    );
    command(&mut tied.shell, REOPEN);
    assert_eq!(asked(&tied), [Call::Show { id: terminal.id }]);
}

#[test]
fn a_past_session_is_chosen_from_what_was_found() {
    let hawk = project("매", None);
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    seen(&mut tied, &hawk, &[], &[]);
    let space = hawk.spaces[0].id;
    command(&mut tied.shell, ADOPT);
    assert_eq!(asked(&tied), [Call::Sessions { space }]);
    assert!(tied.sees(Area::Results).contains("찾는 중"));
    let past = |id: &str, title: &str| Session {
        id: id.to_owned(),
        title: title.to_owned(),
        changed: 1_798_761_600_000,
    };
    let found = vec![past("c-1", "표 만들기"), past("c-2", "글 다듬기")];
    let answer = |found| Happening::Answer(Call::Sessions { space }, found);
    tied.happen([answer(Ok(Reply::Sessions(found)))]);
    assert!(tied.sees(Area::Results).contains("표 만들기"));
    typed(&mut tied.shell, "글 다");
    enter(&mut tied, false);
    let adopt = Call::Adopt {
        space,
        session: "c-2".into(),
    };
    assert_eq!(asked(&tied), std::slice::from_ref(&adopt));
    let adopted = rested(&hawk, "글 다듬기", Provider::Claude);
    seen(&mut tied, &hawk, std::slice::from_ref(&adopted), &[]);
    tied.happen([Happening::Answer(adopt, Ok(Reply::Added(adopted.id)))]);
    assert!(told(&tied).1.contains("사본으로"));
    assert_eq!(
        tied.shell.chosen_agent().map(|one| one.id),
        Some(adopted.id)
    );
    for (found, notice) in [
        (Ok(Reply::Sessions(Vec::new())), None),
        (Err(Refusal::Full), Some("너무 많습니다")),
    ] {
        command(&mut tied.shell, ADOPT);
        tied.happen([answer(found)]);
        assert!(tied.sees(Area::Results).contains("가져올 세션이 없습니다"));
        assert!(notice.is_none_or(|notice| told(&tied).1.contains(notice)));
    }
    let elsewhere = Call::Sessions {
        space: Key::new().unwrap(),
    };
    tied.happen([Happening::Answer(
        elsewhere,
        Ok(Reply::Sessions(Vec::new())),
    )]);
}
