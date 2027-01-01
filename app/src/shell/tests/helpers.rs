use super::agents::{agent as working, told};
use super::profiles::write;
use super::projects::{Tied, project};
use super::*;
use crate::link::Happening;
use crate::shell::commands::{HELPERS, NEW_AGENT, SEND};
use kestrel_proto::{
    Act, Agent, Ask, Bond, Call, Condition, Deed, End, Kin, Moment, Overview, Project, Reply, Setup,
};

fn agent(project: &Project, title: &str) -> Agent {
    Agent {
        condition: Condition::Resting,
        ..working(project, title)
    }
}

fn young(project: &Project, title: &str, of: &Agent, bond: Bond) -> Agent {
    Agent {
        kin: Some(Kin { of: of.id, bond }),
        ..agent(project, title)
    }
}

fn seen(tied: &mut Tied, project: &Project, agents: &[Agent]) {
    tied.happen([Happening::Overview(Overview {
        projects: vec![project.clone()],
        agents: agents.to_vec(),
        ..Overview::default()
    })]);
}

#[test]
fn a_family_is_shown_as_a_tree_in_the_sidebar_and_the_flow() {
    let hawk = project("매", None);
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    let first = agent(&hawk, "설계");
    let other = agent(&hawk, "따로");
    let mut helper = young(&hawk, "조사", &first, Bond::Helper);
    let moment = |at, act| Moment { at, act };
    helper.trail = vec![
        moment(1_000, Act::Told("찾아 줘".into())),
        moment(
            2_000,
            Act::Turned {
                end: End::Done,
                input: 1,
                output: 1,
                took: 5,
            },
        ),
    ];
    let advisor = young(&hawk, "의견", &first, Bond::Advisor);
    let lost = young(&hawk, "남은 것", &agent(&hawk, "지운 것"), Bond::Helper);
    let crew = [helper.clone(), other, first.clone(), lost, advisor];
    seen(&mut tied, &hawk, &crew);
    let rows = tied.shell.projects.rows();
    let rows: Vec<_> = rows
        .iter()
        .skip(2)
        .map(|row| (row.depth, row.title.as_str(), row.detail.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            (1, "따로", "쉬는 중"),
            (1, "설계", "쉬는 중"),
            (2, "조사", "하위 · 쉬는 중"),
            (2, "의견", "조언 · 쉬는 중"),
            (1, "남은 것", "하위 · 쉬는 중"),
        ]
    );
    let log = tied.shell.projects.log().unwrap();
    let id = |one: &Agent| tied.shell.projects.id(one.id).unwrap().0;
    let column = |one: &Agent| {
        let part = log.parts.iter().find(|part| part.id == id(one));
        part.unwrap().column
    };
    assert_eq!((column(&first), column(&helper)), (1, 2));
    let ends: Vec<_> = log.records.iter().map(|one| (one.from, one.to)).collect();
    assert_eq!(ends, [(id(&first), id(&helper)), (id(&helper), id(&first))]);
    press_text(&mut tied.shell, Area::Tree, "조사");
    assert!(tied.sees(Area::Summary).contains("하위 · ‘설계’"));
    press_text(&mut tied.shell, Area::Tree, "설계");
    assert!(tied.sees(Area::Summary).contains("딸린 에이전트 2개"));
    helper.condition = Condition::Working;
    helper.asks = vec![Ask {
        id: 1,
        at: 3_000,
        deed: Deed::Run,
        what: "make".into(),
        detail: String::new(),
        cut: false,
    }];
    seen(&mut tied, &hawk, &[first, helper]);
    assert!(tied.sees(Area::Ask).contains("설계 › 조사"));
}

#[test]
fn helpers_are_allowed_by_hand_and_only_where_they_can_be() {
    let hawk = project("매", None);
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    assert!(!tied.can(HELPERS));
    let first = agent(&hawk, "설계");
    let helper = young(&hawk, "조사", &first, Bond::Helper);
    seen(&mut tied, &hawk, &[first.clone(), helper]);
    press_text(&mut tied.shell, Area::Tree, "조사");
    assert!(!tied.can(HELPERS));
    press_text(&mut tied.shell, Area::Tree, "설계");
    assert!(tied.can(HELPERS));
    let call = Call::Helpers {
        id: first.id,
        allowed: true,
    };
    tied.asks();
    for (by_hand, asked) in [(false, vec![]), (true, vec![call.clone()])] {
        command(&mut tied.shell, HELPERS);
        assert!(
            tied.sees(Area::Results)
                .starts_with("지금 고른 것|혼자 일하기|")
        );
        write(&mut tied, "나눠 일하기", by_hand);
        assert_eq!(tied.asks(), asked);
    }
    tied.happen([Happening::Answer(call, Ok(Reply::Done))]);
    assert!(told(&tied).1.contains("하위 에이전트를 만들 수 있습니다"));
    command(&mut tied.shell, NEW_AGENT);
    command(&mut tied.shell, HELPERS);
    write(&mut tied, "나눠 일하기", false);
    assert!(tied.shell.projects.choice().helpers);
    typed(&mut tied.shell, "나눠서 해");
    tied.asks();
    for (by_hand, count) in [(false, 0), (true, 1)] {
        tied.shell.touched(by_hand);
        command(&mut tied.shell, SEND);
        tied.shell.touched(false);
        let asked = tied.asks();
        assert_eq!(asked.len(), count);
        let helpers = |call: &Call| {
            matches!(
                call,
                Call::Run {
                    setup: Setup { helpers: true, .. },
                    ..
                }
            )
        };
        assert!(asked.iter().all(helpers));
    }
}
