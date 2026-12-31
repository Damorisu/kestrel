use super::agents::{agent, overview, push, told, touch};
use super::notes::Folder;
use super::profiles::{enter, named};
use super::projects::{Tied, project};
use super::*;
use crate::link::{Happening, Tie};
use crate::shell::commands::{CHOOSE, CLOSE_TAB, HALT, NEW_AGENT, RENAME, SEND, UNDO};
use kestrel_proto::{
    Agent, Ask, Call, Checkup, Condition, Deed, Model, Overview, Past, Project, Provider, Refusal,
    Reply, Setup,
};
use std::slice::from_ref;
use std::time::Duration;

fn open(tied: &mut Tied, agent: &Agent) {
    let id = tied.shell.projects.id(agent.id).unwrap();
    assert!(tied.shell.open_agent(id, &Fixed).unwrap());
    show(&tied.shell, 1440.0, 900.0);
}

fn talking() -> (Tied, Project, Agent) {
    let hawk = project("매", Some("main"));
    let mut tied = Tied::new(from_ref(&hawk));
    let worker = agent(&hawk, "하나");
    tied.happen([overview(&hawk, from_ref(&worker))]);
    open(&mut tied, &worker);
    tied.asks();
    (tied, hawk, worker)
}

#[test]
fn a_small_window_shows_the_whole_state_of_a_spent_agent() {
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    let setup = Setup {
        cap: Some(1_000_000),
        ..Setup::usual(Provider::Claude)
    };
    let worker = Agent {
        condition: Condition::Stopped,
        tokens: 1_204_880,
        setup,
        ..agent(&hawk, "하나")
    };
    tied.happen([overview(&hawk, from_ref(&worker))]);
    open(&mut tied, &worker);
    show(&tied.shell, 960.0, 600.0);
    assert_eq!(tied.sees(Area::Foot), "상한에 닿음");
    assert_eq!(tied.sees(Area::Cap), "상한 1,000,000  ▾");
}

#[test]
fn a_button_that_has_nothing_to_send_looks_so() {
    let (mut tied, ..) = talking();
    let is_dim = |tied: &Tied| {
        let list = tied.shell.frame(size(1440.0, 900.0), false, &Fixed);
        let list = list.unwrap();
        let mut inks = list.commands().iter().filter_map(|command| match command {
            Command::Text { text, color, .. } if text.starts_with("보내기") => Some(*color),
            _ => None,
        });
        inks.next().unwrap() == Theme::new(Mode::Light).color(Role::Muted)
    };
    assert!(is_dim(&tied));
    typed(&mut tied.shell, " \n");
    assert!(is_dim(&tied));
    typed(&mut tied.shell, "고쳐 줘");
    assert!(!is_dim(&tied));
    push(&mut tied, Area::Send);
    assert!(is_dim(&tied));
}

fn say(agent: &Agent, text: &str) -> Call {
    Call::Say {
        id: agent.id,
        text: text.to_owned(),
        attached: Vec::new(),
    }
}

#[test]
fn a_press_on_one_talk_never_sends_another() {
    let hawk = project("매", Some("main"));
    let mut tied = Tied::new(from_ref(&hawk));
    let mut crew = ["하나", "둘"].map(|name| agent(&hawk, name));
    tied.happen([overview(&hawk, &crew)]);
    for (worker, text) in crew.iter().zip(["남겨 둔 글", "보낼 글"]) {
        open(&mut tied, worker);
        typed(&mut tied.shell, text);
    }
    tied.asks();
    touch(&mut tied, Area::Send, PointerKind::Down, true);
    crew[1].archived = true;
    tied.happen([overview(&hawk, &crew)]);
    assert_eq!(tied.sees(Area::Composer), "남겨 둔 글");
    super::press(&mut tied.shell, NamedKey::Down, Modifiers::NONE);
    touch(&mut tied, Area::Send, PointerKind::Up, true);
    assert_eq!(tied.asks(), []);
    push(&mut tied, Area::Send);
    assert_eq!(tied.asks(), [say(&crew[0], "남겨 둔 글")]);
}

#[test]
fn a_hand_on_something_else_does_not_vouch_for_a_press() {
    let (mut tied, hawk, mut worker) = talking();
    worker.asks = vec![Ask {
        id: 1,
        at: 1,
        deed: Deed::Run,
        what: "git push".to_owned(),
        detail: String::new(),
        cut: false,
    }];
    tied.happen([overview(&hawk, from_ref(&worker))]);
    std::thread::sleep(Duration::from_millis(520));
    let key = |tied: &mut Tied, state: KeyState| {
        let key = KeyEvent::new(Key::Char('a'), state, false, Modifiers::NONE);
        tied.shell.touched(true);
        tied.shell.event(Event::Key(key.unwrap()), &Fixed).unwrap();
        tied.shell.touched(false);
    };
    for area in [Area::Allow, Area::Refuse] {
        touch(&mut tied, area, PointerKind::Down, false);
        key(&mut tied, KeyState::Down);
        touch(&mut tied, area, PointerKind::Up, true);
        assert!(told(&tied).1.starts_with("마우스나 키보드로 직접"));
        assert_eq!(tied.asks(), []);
    }
    let settle = |allowed| Call::Settle {
        id: worker.id,
        ask: 1,
        allowed,
    };
    push(&mut tied, Area::Allow);
    assert_eq!(tied.asks(), [settle(true)]);
}

#[test]
fn what_is_written_while_sending_is_kept() {
    let (mut tied, _, worker) = talking();
    let answer = |text: &str, reply| Happening::Answer(say(&worker, text), reply);
    typed(&mut tied.shell, "첫 글");
    command(&mut tied.shell, SEND);
    assert_eq!(tied.sees(Area::Composer), "시킬 일을 적으세요");
    assert_eq!(tied.sees(Area::Foot), "보내는 중");
    typed(&mut tied.shell, "다음 글");
    command(&mut tied.shell, SEND);
    assert_eq!(tied.asks(), [say(&worker, "첫 글")]);
    tied.happen([answer("첫 글", Ok(Reply::Done))]);
    assert_eq!(tied.sees(Area::Composer), "다음 글");
    command(&mut tied.shell, SEND);
    typed(&mut tied.shell, "더");
    tied.happen([answer("다음 글", Err(Refusal::Full))]);
    assert_eq!(tied.sees(Area::Composer), "다음 글|더");
    command(&mut tied.shell, SEND);
    let both = "다음 글\n더";
    tied.happen([answer(both, Err(Refusal::Full))]);
    typed(&mut tied.shell, "!");
    assert_eq!(tied.sees(Area::Composer), "다음 글|더!");
}

#[test]
fn a_lost_connection_gives_the_text_back() {
    let (mut tied, _, worker) = talking();
    typed(&mut tied.shell, "고쳐 줘");
    command(&mut tied.shell, SEND);
    assert_eq!(tied.asks(), [say(&worker, "고쳐 줘")]);
    let unsent = Happening::Unsent(say(&worker, "고쳐 줘"));
    tied.happen([Happening::Tie(Tie::Apart), unsent, Happening::Unreached]);
    assert_eq!(tied.sees(Area::Composer), "고쳐 줘");
    tied.happen([Happening::Tie(Tie::Joined)]);
    tied.asks();
    command(&mut tied.shell, SEND);
    assert_eq!(tied.asks(), [say(&worker, "고쳐 줘")]);
}

#[test]
fn an_old_break_does_not_give_back_what_went_after_it() {
    let (mut tied, _, worker) = talking();
    typed(&mut tied.shell, "고쳐 줘");
    command(&mut tied.shell, SEND);
    tied.happen([Tie::Apart, Tie::Joining, Tie::Joined].map(Happening::Tie));
    assert_eq!(tied.sees(Area::Composer), "시킬 일을 적으세요");
    assert_eq!(tied.sees(Area::Foot), "보내는 중");
    let sent = Happening::Answer(say(&worker, "고쳐 줘"), Ok(Reply::Done));
    tied.happen([sent]);
    assert_eq!(tied.sees(Area::Composer), "시킬 일을 적으세요");
    assert_eq!(tied.sees(Area::Foot), "일하는 중");
}

#[test]
fn a_refused_text_that_does_not_fit_takes_the_place_of_the_rest() {
    let (mut tied, _, worker) = talking();
    typed(&mut tied.shell, "고쳐 줘");
    command(&mut tied.shell, SEND);
    tied.asks();
    let long = "a\n".repeat(2 << 20);
    let talk = tied.shell.talk_mut().unwrap();
    talk.composer.reload(&long).unwrap();
    let refused = Happening::Answer(say(&worker, "고쳐 줘"), Err(Refusal::Full));
    tied.happen([refused, Happening::Tie(Tie::Joined)]);
    assert_eq!(tied.sees(Area::Composer), "고쳐 줘");
    assert_eq!(tied.asks().len(), 1);
    command(&mut tied.shell, UNDO);
    let talk = tied.shell.talk().unwrap();
    assert!(talk.composer.text() == long);
}

#[test]
fn a_vault_opens_with_only_the_talks_that_were_open() {
    let folder = Folder::new();
    let (mut tied, hawk, mut worker) = talking();
    typed(&mut tied.shell, "나중에");
    tied.shell.open_vault(&folder.0).unwrap();
    assert!(tied.sees(Area::Tabs).contains("하나"));
    worker.archived = true;
    tied.happen([overview(&hawk, from_ref(&worker))]);
    tied.shell.open_vault(&folder.0).unwrap();
    assert!(!tied.sees(Area::Tabs).contains("하나"));
    assert_eq!(tied.shell.talks.len(), 1);
}

#[test]
fn a_draft_outlives_its_tab_and_the_shelf() {
    let (mut tied, hawk, mut worker) = talking();
    typed(&mut tied.shell, "나중에");
    command(&mut tied.shell, CLOSE_TAB);
    let mut shelve = |tied: &mut Tied, archived: bool| {
        worker.archived = archived;
        let later = Happening::Tie(Tie::Joined);
        tied.happen([overview(&hawk, from_ref(&worker)), later]);
        assert_eq!(tied.asks().len(), 1);
    };
    shelve(&mut tied, true);
    shelve(&mut tied, true);
    shelve(&mut tied, false);
    open(&mut tied, &worker);
    assert_eq!(tied.sees(Area::Composer), "나중에");
    tied.happen([overview(&hawk, &[])]);
    assert!(tied.shell.talks.is_empty());
    assert!(!tied.sees(Area::Tabs).contains("하나"));
}

#[test]
fn a_tab_closed_while_sending_stays_closed() {
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    command(&mut tied.shell, NEW_AGENT);
    typed(&mut tied.shell, "고쳐 줘");
    tied.asks();
    command(&mut tied.shell, SEND);
    let [run] = tied.asks().try_into().unwrap();
    command(&mut tied.shell, CLOSE_TAB);
    let tabs = tied.sees(Area::Tabs);
    let worker = agent(&hawk, "고쳐 줘");
    let added = Happening::Answer(run, Ok(Reply::Added(worker.id)));
    tied.happen([overview(&hawk, from_ref(&worker)), added]);
    assert_eq!(tied.sees(Area::Tabs), tabs);
    assert_eq!(tied.asks(), [Call::Follow { id: worker.id }]);
    open(&mut tied, &worker);
    assert_eq!(tied.sees(Area::Foot), "일하는 중");
    assert_eq!(tied.sees(Area::Composer), "시킬 일을 적으세요");
}

#[test]
fn the_row_in_hand_stays_when_the_tools_are_told_again() {
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    let tool = |provider: Provider| Checkup {
        provider,
        path: Some("/합성".to_owned()),
        version: Some("1.2.3".to_owned()),
        models: vec![Model {
            id: "m".to_owned(),
            name: "큰 것".to_owned(),
        }],
        trouble: None,
        signed_out: false,
    };
    let seen = |crew: &[Agent], tools: &[Provider]| {
        Happening::Overview(Overview {
            projects: vec![hawk.clone()],
            agents: crew.to_vec(),
            checkups: tools.iter().copied().map(tool).collect(),
            ..Overview::default()
        })
    };
    command(&mut tied.shell, NEW_AGENT);
    tied.happen([seen(&[], &[Provider::Agy])]);
    command(&mut tied.shell, CHOOSE);
    super::press(&mut tied.shell, NamedKey::Down, Modifiers::NONE);
    let worker = agent(&hawk, "다른 일");
    tied.happen([seen(from_ref(&worker), &[Provider::Claude, Provider::Agy])]);
    enter(&mut tied, true);
    assert_eq!(tied.sees(Area::Choice), "agy · 큰 것  ▾");
}

#[test]
fn a_profile_named_like_a_model_is_not_taken_for_it() {
    for (cap, model) in [(Some(5), false), (None, false), (None, true)] {
        let hawk = project("매", None);
        let mut tied = Tied::new(from_ref(&hawk));
        let title = if model {
            "agy · 큰 것"
        } else {
            "agy · 기본 모델"
        };
        let setup = Setup {
            cap,
            model: model.then(|| "m".into()),
            ..Setup::usual(Provider::Agy)
        };
        let seen = || {
            Happening::Overview(Overview {
                projects: vec![hawk.clone()],
                profiles: vec![
                    named(title, "", setup.clone()),
                    named("같은 것", "", Setup::usual(Provider::Agy)),
                ],
                checkups: vec![Checkup {
                    provider: Provider::Agy,
                    path: Some("/합성".to_owned()),
                    version: Some("1.2.3".to_owned()),
                    models: vec![Model {
                        id: "m".into(),
                        name: "큰 것".into(),
                    }],
                    trouble: None,
                    signed_out: false,
                }],
                ..Overview::default()
            })
        };
        for (steps, back, cap) in [
            (if model { 3 } else { 2 }, 0, "상한 없음  ▾"),
            (2, 1, "상한 없음  ▾"),
            (
                0,
                0,
                if cap.is_some() {
                    "상한 5  ▾"
                } else {
                    "상한 없음  ▾"
                },
            ),
        ] {
            command(&mut tied.shell, NEW_AGENT);
            tied.happen([seen()]);
            command(&mut tied.shell, CHOOSE);
            for _ in 0..steps {
                super::press(&mut tied.shell, NamedKey::Down, Modifiers::NONE);
            }
            let held = tied.shell.palette.as_ref().unwrap().results.selected();
            tied.happen([seen()]);
            assert_eq!(
                tied.shell.palette.as_ref().unwrap().results.selected(),
                held
            );
            for _ in 0..back {
                super::press(&mut tied.shell, NamedKey::Up, Modifiers::NONE);
            }
            enter(&mut tied, true);
            let selected = if back == 1 {
                "agy · 기본 모델"
            } else {
                title
            };
            assert_eq!(tied.sees(Area::Choice), format!("{selected}  ▾"));
            assert_eq!(tied.sees(Area::Cap), cap);
        }
    }
}

#[test]
fn the_card_in_hand_takes_the_commands_of_its_agent() {
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    let worker = agent(&hawk, "하나");
    tied.happen([overview(&hawk, from_ref(&worker))]);
    command(&mut tied.shell, SHOW_FLOW);
    assert!(!tied.can(HALT));
    press_text(&mut tied.shell, Area::Page, "하나");
    assert!(tied.can(HALT) && tied.can(RENAME));
    tied.asks();
    command(&mut tied.shell, HALT);
    assert_eq!(tied.asks(), [Call::Halt { id: worker.id }]);
}

#[test]
fn many_relations_leave_room_for_the_records() {
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    let crew = |count: usize| {
        let worker = |at: usize| Agent {
            condition: Condition::Resting,
            past: Past {
                told: 1,
                turned: 1,
                ..Past::default()
            },
            setup: Setup::usual(Provider::Claude),
            ..agent(&hawk, &format!("일 {at}"))
        };
        (0..count).map(worker).collect::<Vec<_>>()
    };
    for (count, told) in [(2, false), (40, true)] {
        tied.happen([overview(&hawk, &crew(count))]);
        command(&mut tied.shell, SHOW_FLOW);
        press_text(&mut tied.shell, Area::Page, "매");
        show(&tied.shell, 960.0, 600.0);
        let about = tied.sees(Area::Summary);
        assert_eq!(about.contains("그 밖에"), told, "{about}");
        assert!(about.contains("명령 기록"), "{about}");
        assert!(areas(&mut tied.shell).get(Area::Records).h() > 200.0);
        show(&tied.shell, 1440.0, 900.0);
    }
}
