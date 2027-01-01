use super::agents::{agent, middle, push, told, touch};
use super::projects::{Tied, project};
use super::*;
use crate::link::Happening;
use crate::shell::commands::{
    ADD_PLAIN, CAP, CHOOSE, FORGET_PROFILE, KEEP_PROFILE, MANNER, NEW_AGENT, SEND,
};
use kestrel_proto::{
    Agent, Call, Checkup, Condition, Manner, Overview, Profile, Project, Provider, Refusal, Reply,
    Setup,
};
use std::slice::from_ref;

const TOOL: &str = "/bin/sh a.sh";

fn overview(project: &Project, agents: &[Agent], profiles: &[Profile]) -> Happening {
    Happening::Overview(Overview {
        projects: vec![project.clone()],
        agents: agents.to_vec(),
        profiles: profiles.to_vec(),
        ..Overview::default()
    })
}

fn plain() -> Setup {
    Setup {
        command: Some(TOOL.to_owned()),
        ..Setup::usual(Provider::Plain)
    }
}

pub(super) fn named(name: &str, note: &str, setup: Setup) -> Profile {
    Profile {
        name: name.to_owned(),
        note: note.to_owned(),
        setup,
    }
}

pub(super) fn enter(tied: &mut Tied, by_hand: bool) {
    tied.shell.touched(by_hand);
    super::press(&mut tied.shell, NamedKey::Enter, Modifiers::NONE);
    tied.shell.touched(false);
}

fn order(tied: &mut Tied, id: u16, by_hand: bool) {
    tied.shell.touched(by_hand);
    command(&mut tied.shell, id);
    tied.shell.touched(false);
}

pub(super) fn write(tied: &mut Tied, text: &str, by_hand: bool) {
    typed(&mut tied.shell, text);
    enter(tied, by_hand);
}

fn is_refused(tied: &Tied) {
    let unsure = crate::shell::asks::UNSURE.to_owned();
    assert_eq!((told(tied), tied.asks()), ((Role::Danger, unsure), vec![]));
}

fn start(hawk: &Project, profiles: &[Profile]) -> Tied {
    let mut tied = Tied::new(from_ref(hawk));
    tied.happen([overview(hawk, &[], profiles)]);
    command(&mut tied.shell, NEW_AGENT);
    tied.asks();
    tied
}

#[test]
fn a_manner_is_chosen_first_and_later_changed_only_by_a_person() {
    let hawk = project("매", None);
    let mut tied = start(&hawk, &[]);
    assert_eq!(tied.sees(Area::Manner), "묻고 하기  ▾");
    push(&mut tied, Area::Manner);
    let rows = "고름|묻고 하기|파일 변경과 명령을 모두 거부합니다|읽기만";
    assert_eq!(tied.sees(Area::Results), rows);
    write(&mut tied, "읽기", false);
    assert_eq!(tied.sees(Area::Manner), "읽기만  ▾");
    assert!(tied.sees(Area::Feed).contains("묻지 않고 거부합니다"));
    typed(&mut tied.shell, "살펴봐");
    order(&mut tied, SEND, false);
    let setup = Setup {
        manner: Manner::Reads,
        ..Setup::usual(Provider::Claude)
    };
    let run = Call::Run {
        space: hawk.spaces[0].id,
        setup: setup.clone(),
        text: "살펴봐".to_owned(),
        attached: Vec::new(),
    };
    assert_eq!(tied.asks(), from_ref(&run));
    let worker = Agent {
        setup,
        condition: Condition::Resting,
        ..agent(&hawk, "살펴봐")
    };
    let added = Happening::Answer(run, Ok(Reply::Added(worker.id)));
    tied.happen([overview(&hawk, from_ref(&worker), &[]), added]);
    assert_eq!(tied.sees(Area::Manner), "");
    assert!(tied.sees(Area::Summary).contains("방식: 읽기만"));
    tied.asks();
    let mut change = |by_hand| {
        command(&mut tied.shell, MANNER);
        write(&mut tied, "묻고", by_hand);
        tied.asks()
    };
    assert_eq!(change(false), []);
    let (id, manner) = (worker.id, Manner::Asks);
    let asked = Call::Manner { id, manner };
    assert_eq!(change(true), from_ref(&asked));
    let refused = Happening::Answer(asked.clone(), Err(Refusal::Working));
    tied.happen([refused]);
    assert!(told(&tied).1.contains("일하는 중에는"));
    tied.happen([Happening::Answer(asked, Ok(Reply::Done))]);
    assert!(told(&tied).1.contains("묻고 하기"));
}

#[test]
fn the_choices_are_whole_in_a_narrow_window() {
    let hawk = project("매", None);
    let mut tied = start(&hawk, &[]);
    let expected = ["claude · 기본 모델  ▾", "묻고 하기  ▾", "상한 5,000,000  ▾"];
    let areas = [Area::Choice, Area::Manner, Area::Cap];
    command(&mut tied.shell, CAP);
    write(&mut tied, "5,000,000", false);
    for (w, rows) in [(1440.0, 1), (1200.0, 1), (1100.0, 2), (960.0, 2)] {
        show(&tied.shell, w, 600.0);
        let regions = super::areas(&mut tied.shell);
        let [send, foot, composer] =
            [Area::Send, Area::Foot, Area::Composer].map(|area| regions.get(area));
        let choices = areas.map(|area| regions.get(area));
        let shown = areas.map(|area| tied.sees(area));
        assert_eq!(shown, expected, "{w}");
        for pair in choices.windows(2) {
            assert!(pair[0].right() + 8.0 <= pair[1].x() && pair[0].y() == pair[1].y());
        }
        let is_apart = choices[0].bottom() < send.y();
        assert_eq!(is_apart, rows == 2, "{w}");
        assert!(choices[2].right() <= send.right() && composer.bottom() <= choices[0].y());
        assert!(foot.right() <= send.x() && foot.y() == send.y() && send.bottom() < 600.0);
    }
}

#[test]
fn a_narrow_window_has_room_to_say_that_it_sends() {
    let hawk = project("매", None);
    for plain in [false, true] {
        let mut tied = start(&hawk, &[named("도구", "", self::plain())]);
        if plain {
            command(&mut tied.shell, CHOOSE);
            write(&mut tied, "도구", false);
        }
        typed(&mut tied.shell, "고쳐 줘");
        push(&mut tied, Area::Send);
        assert_eq!(tied.sees(Area::Foot), "보내는 중");
        for w in [1440.0, 1200.0, 1100.0, 960.0] {
            show(&tied.shell, w, 600.0);
            let foot = super::areas(&mut tied.shell).get(Area::Foot);
            assert!(foot.w() >= 64.0, "{w} {}", foot.w());
        }
    }
}

#[test]
fn a_profile_is_named_then_noted_then_kept_by_a_person() {
    let hawk = project("매", None);
    let old = named("검토", "", Setup::usual(Provider::Agy));
    let mut tied = start(&hawk, from_ref(&old));
    command(&mut tied.shell, KEEP_PROFILE);
    let row = |tied: &Tied| tied.sees(Area::Results);
    assert_eq!(row(&tied), "프로필 이름을 적으세요");
    typed(&mut tied.shell, "검토");
    assert_eq!(row(&tied), "이미 있는 ‘검토’ 바꾸기");
    typed(&mut tied.shell, " 둘");
    assert_eq!(row(&tied), "‘검토 둘’ 이름으로 저장");
    enter(&mut tied, false);
    assert_eq!(row(&tied), "메모 없이 저장");
    write(&mut tied, "PR을 읽을 때", false);
    is_refused(&tied);
    command(&mut tied.shell, KEEP_PROFILE);
    write(&mut tied, "검토 둘", true);
    write(&mut tied, "PR을 읽을 때", true);
    let profile = named("검토 둘", "PR을 읽을 때", Setup::usual(Provider::Claude));
    let asked = Call::Keep { profile };
    assert_eq!(tied.asks(), from_ref(&asked));
    tied.happen([Happening::Answer(asked.clone(), Err(Refusal::Full))]);
    assert!(told(&tied).1.contains("너무 많습니다"));
    tied.happen([Happening::Answer(asked, Ok(Reply::Done))]);
    assert_eq!(told(&tied).0, Role::Focus);
    assert!(told(&tied).1.contains("검토 둘"));
}

#[test]
fn a_profile_is_chosen_with_the_tool_and_forgotten_by_a_person() {
    let hawk = project("매", None);
    let review = Setup {
        model: Some("b-2".to_owned()),
        manner: Manner::Reads,
        cap: Some(5_000_000),
        ..Setup::usual(Provider::Agy)
    };
    let profiles = [
        named("검토", "PR을 읽을 때", review.clone()),
        named("도구", "", plain()),
    ];
    let mut tied = start(&hawk, &profiles);
    command(&mut tied.shell, CHOOSE);
    let rows = tied.sees(Area::Results);
    let first = "PR을 읽을 때|검토|승인 없음 · /bin/sh a.sh|도구|";
    assert!(rows.starts_with(first), "{rows}");
    write(&mut tied, "검토", false);
    assert_ne!(tied.shell.projects.choice(), review);
    command(&mut tied.shell, CHOOSE);
    write(&mut tied, "검토", true);
    let shown = [Area::Choice, Area::Manner, Area::Cap].map(|area| tied.sees(area));
    let expected = ["agy · b-2  ▾", "읽기만  ▾", "상한 5,000,000  ▾"];
    assert_eq!(shown, expected);
    command(&mut tied.shell, CHOOSE);
    assert!(tied.sees(Area::Results).starts_with("고름|검토|"));
    super::press(&mut tied.shell, NamedKey::Escape, Modifiers::NONE);
    let mut forget = |by_hand| {
        command(&mut tied.shell, FORGET_PROFILE);
        write(&mut tied, "도구", by_hand);
        tied.asks()
    };
    assert_eq!(forget(false), []);
    let name = "도구".to_owned();
    assert_eq!(forget(true), [Call::Forget { name }]);
    let trouble = Checkup {
        provider: Provider::Agy,
        path: None,
        version: None,
        models: Vec::new(),
        trouble: Some("설치되어 있지 않습니다".to_owned()),
        signed_out: false,
    };
    let Happening::Overview(seen) = overview(&hawk, &[], &profiles) else {
        panic!();
    };
    let checkups = vec![trouble];
    tied.happen([Happening::Overview(Overview { checkups, ..seen })]);
    command(&mut tied.shell, CHOOSE);
    let rows = tied.sees(Area::Results);
    assert!(rows.contains("|설치되어 있지 않습니다|검토|"), "{rows}");
}

#[test]
fn a_command_without_approval_is_checked_before_it_is_named() {
    let hawk = project("매", None);
    let mut tied = start(&hawk, &[]);
    command(&mut tied.shell, ADD_PLAIN);
    let row = |tied: &Tied| tied.sees(Area::Results);
    assert_eq!(row(&tied), "실행할 명령을 적으세요");
    for (written, why) in [
        ("/bin/sh a.sh | cat", "셸 문법은"),
        ("/bin/sh API_TOKEN=abcdef0123456789", "열쇠처럼"),
        ("없는것", "그 프로그램이 없습니다"),
    ] {
        press(&mut tied.shell, NamedKey::Escape, Modifiers::NONE);
        command(&mut tied.shell, ADD_PLAIN);
        typed(&mut tied.shell, written);
        assert!(row(&tied).starts_with(why), "{}", row(&tied));
        enter(&mut tied, true);
        assert!(row(&tied).starts_with(why) && tied.asks().is_empty());
    }
    press(&mut tied.shell, NamedKey::Escape, Modifiers::NONE);
    command(&mut tied.shell, ADD_PLAIN);
    typed(&mut tied.shell, TOOL);
    assert_eq!(row(&tied), "승인 없음|‘/bin/sh a.sh’ 쓰기");
    enter(&mut tied, true);
    let clear = |tied: &mut Tied, written: &str| {
        typed(&mut tied.shell, written);
        assert_eq!(row(tied), "열쇠처럼 보이는 글은 적을 수 없습니다");
        enter(tied, true);
        assert!(tied.asks().is_empty());
        send(&mut tied.shell, Event::Edit(Edit::SelectAll));
    };
    clear(&mut tied, "ghp_0123456789abcdef");
    write(&mut tied, "도구", true);
    clear(&mut tied, "TOKEN=abc");
    write(&mut tied, "한 번", true);
    let profile = named("도구", "한 번", plain());
    assert_eq!(tied.asks(), [Call::Keep { profile }]);
}

#[test]
fn only_a_person_starts_or_tells_a_command_without_approval() {
    let hawk = project("매", None);
    let profiles = [named("도구", "", plain())];
    let mut tied = start(&hawk, &profiles);
    command(&mut tied.shell, CHOOSE);
    write(&mut tied, "도구", true);
    assert_eq!(tied.sees(Area::Choice), "/bin/sh a.sh  ▾");
    assert_eq!(
        (tied.sees(Area::Manner), tied.sees(Area::Cap)),
        Default::default()
    );
    assert!(!tied.can(CAP) && !tied.can(MANNER));
    let feed = tied.sees(Area::Feed);
    assert!(
        feed.contains("승인 없음") && feed.contains("기억하지 않습니다"),
        "{feed}"
    );
    typed(&mut tied.shell, "고쳐 줘");
    tied.asks();
    order(&mut tied, SEND, false);
    is_refused(&tied);
    assert_eq!(tied.sees(Area::Composer), "고쳐 줘");
    for (down, up) in [(false, false), (true, false), (false, true)] {
        touch(&mut tied, Area::Send, PointerKind::Down, down);
        touch(&mut tied, Area::Send, PointerKind::Up, up);
        is_refused(&tied);
    }
    push(&mut tied, Area::Send);
    let (space, setup) = (hawk.spaces[0].id, plain());
    let run = |text: &str| Call::Run {
        space,
        setup: setup.clone(),
        text: text.to_owned(),
        attached: Vec::new(),
    };
    assert_eq!(tied.asks(), [run("고쳐 줘")]);
    let worker = Agent {
        setup: plain(),
        ..agent(&hawk, "고쳐 줘")
    };
    let added = Happening::Answer(run("고쳐 줘"), Ok(Reply::Added(worker.id)));
    tied.happen([overview(&hawk, from_ref(&worker), &profiles), added]);
    assert_eq!(tied.sees(Area::Foot), "승인 없음 · 일하는 중");
    let about = tied.sees(Area::Summary);
    assert!(
        about.contains("/bin/sh a.sh|승인 없음|상태: 일하는 중"),
        "{about}"
    );
    assert!(!about.contains("토큰"));
    tied.asks();
    typed(&mut tied.shell, "더");
    order(&mut tied, SEND, false);
    is_refused(&tied);
    touch(&mut tied, Area::Composer, PointerKind::Down, false);
    touch(&mut tied, Area::Composer, PointerKind::Up, false);
    order(&mut tied, SEND, true);
    let (id, text) = (worker.id, "더".to_owned());
    assert_eq!(
        tied.asks(),
        [Call::Say {
            id,
            text,
            attached: Vec::new()
        }]
    );
    command(&mut tied.shell, NEW_AGENT);
    assert_eq!(tied.sees(Area::Choice), "claude · 기본 모델  ▾");
    assert!(middle(&tied, Area::Manner).0 > 0.0);
}

#[test]
fn note_scopes_survive_search_profiles_and_narrow_windows() {
    let hawk = project("매", None);
    let mut tied = start(&hawk, &[]);
    assert_eq!(tied.sees(Area::Scope), "");
    let folder = super::notes::Folder::new();
    for i in 0..210 {
        std::fs::create_dir(folder.0.join(format!("f{i:03}"))).unwrap();
        folder.write(&format!("f{i:03}/a.md"), "");
    }
    let long = "z".repeat(240);
    std::fs::create_dir(folder.0.join(&long)).unwrap();
    folder.write(&format!("{long}/a.md"), "");
    tied.shell.open_vault(&folder.0).unwrap();
    command(&mut tied.shell, NEW_AGENT);
    tied.asks();
    show(&tied.shell, 960., 600.);
    let regions = super::areas(&mut tied.shell);
    let buttons = [Area::Choice, Area::Manner, Area::Scope, Area::Cap].map(|a| regions.get(a));
    for pair in buttons.windows(2) {
        assert!(pair[0].right() <= pair[1].x() && pair[0].w() > 0.);
    }
    assert!(buttons[3].right() <= regions.get(Area::Send).right());
    push(&mut tied, Area::Scope);
    assert!(tied.sees(Area::Results).contains("모든 노트 읽고 덧붙이기"));
    write(&mut tied, "f209/ 읽고", false);
    assert!(tied.shell.projects.choice().notes.is_none());
    push(&mut tied, Area::Scope);
    typed(&mut tied.shell, "f209/ 읽고");
    assert!(
        tied.sees(Area::Results).contains("f209/ 읽고"),
        "{} {:?}",
        tied.sees(Area::Results),
        tied.shell.palette.as_ref().map(|p| p.all.len())
    );
    enter(&mut tied, true);
    let setup = tied.shell.projects.choice();
    let scope = setup.notes.as_ref().unwrap();
    assert_eq!(scope.folder, "f209");
    assert!(scope.adds);
    command(&mut tied.shell, KEEP_PROFILE);
    write(&mut tied, "노트용", true);
    enter(&mut tied, true);
    assert_eq!(
        tied.asks(),
        [Call::Keep {
            profile: named("노트용", "", setup)
        }]
    );
    push(&mut tied, Area::Scope);
    write(&mut tied, "zzzz", true);
    show(&tied.shell, 960., 600.);
    assert_eq!(tied.shell.projects.choice().notes.unwrap().folder, long);
    assert!(!tied.sees(Area::Scope).is_empty());
}

#[test]
fn another_vault_stays_with_a_profile_and_an_idle_agent() {
    let hawk = project("매", None);
    let setup = Setup {
        notes: Some(kestrel_proto::Notes {
            vault: "/다른".into(),
            folder: "모임".into(),
            adds: false,
        }),
        ..Setup::usual(Provider::Claude)
    };
    let profile = named("정리", "", setup.clone());
    let mut tied = start(&hawk, &[profile]);
    let folder = super::notes::Folder::with_notes();
    tied.shell.open_vault(&folder.0).unwrap();
    command(&mut tied.shell, NEW_AGENT);
    command(&mut tied.shell, CHOOSE);
    write(&mut tied, "정리", true);
    assert!(tied.sees(Area::Scope).contains("다른"));
    assert_eq!(tied.shell.projects.choice(), setup);
    typed(&mut tied.shell, "해");
    order(&mut tied, SEND, true);
    let run = Call::Run {
        space: hawk.spaces[0].id,
        setup: setup.clone(),
        text: "해".into(),
        attached: Vec::new(),
    };
    assert!(tied.asks().contains(&run));
    let mut worker = Agent {
        setup,
        ..agent(&hawk, "해")
    };
    tied.happen([
        overview(&hawk, from_ref(&worker), &[]),
        Happening::Answer(run, Ok(Reply::Added(worker.id))),
    ]);
    assert_eq!(tied.sees(Area::Scope), "");
    worker.condition = Condition::Resting;
    tied.happen([overview(&hawk, from_ref(&worker), &[])]);
    assert!(tied.sees(Area::Summary).contains("노트: 다른/모임 읽기"));
    tied.asks();
    for by_hand in [false, true] {
        push(&mut tied, Area::Scope);
        write(&mut tied, "쓰지 않음", by_hand);
        assert_eq!(
            tied.asks(),
            if by_hand {
                vec![Call::Notes {
                    agent: worker.id,
                    notes: None,
                }]
            } else {
                vec![]
            }
        );
    }
}

#[test]
fn schedules_need_a_real_press_and_default_to_capped_reads() {
    for pressed in [false, true] {
        let mut tied = start(&project("매", None), &[]);
        command(&mut tied.shell, crate::shell::commands::SCHEDULE);
        write(&mut tied, "0 9 * * *", false);
        write(&mut tied, "확인", false);
        write(&mut tied, "5", false);
        enter(&mut tied, false);
        enter(&mut tied, pressed);
        if !pressed {
            is_refused(&tied);
            continue;
        }
        let calls = tied.asks();
        let [
            Call::ScheduleAdd {
                target: kestrel_proto::Target::Space { setup, .. },
                max_runs: Some(5),
                ..
            },
        ] = calls.as_slice()
        else {
            panic!("{calls:?}")
        };
        assert_eq!((setup.manner, setup.cap), (Manner::Reads, Some(5000000)));
    }
}

#[test]
fn only_a_press_can_resume_or_delete_a_schedule() {
    use kestrel_proto::{Cadence, Schedule, ScheduleState, Target};
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    let id = kestrel_base::id::Id::new().unwrap();
    let mut setup = Setup::usual(Provider::Claude);
    setup.cap = Some(5000000);
    let item = Schedule {
        id,
        name: "아침 점검".into(),
        target: Target::Space {
            space: hawk.spaces[0].id,
            setup,
        },
        cadence: Cadence::Cron("0 9 * * *".into()),
        state: ScheduleState::Paused,
        created: 1,
        text: "읽어".into(),
        runs: 0,
        failures: 0,
        max_runs: None,
        expires_at: None,
        next_at: None,
        last_at: None,
        last_agent: None,
        last_error: None,
    };
    tied.happen([Happening::Overview(Overview {
        projects: vec![hawk],
        schedules: vec![item],
        ..Overview::default()
    })]);
    assert!(tied.sees(Area::Tree).contains("일정 아침 점검"));
    super::access::pressed(&mut tied.shell, Area::Tree, "일정 아침 점검");
    assert!(tied.sees(Area::Results).contains("다시 켜기|지우기"));
    press(&mut tied.shell, NamedKey::Escape, Modifiers::NONE);
    for pressed in [false, true] {
        for delete in [false, true] {
            command(&mut tied.shell, crate::shell::commands::SCHEDULES);
            enter(&mut tied, false);
            let call = if delete {
                write(&mut tied, "지우기", false);
                write(&mut tied, "지우기", pressed);
                Call::ScheduleDelete { id }
            } else {
                enter(&mut tied, pressed);
                Call::ScheduleSet { id, active: true }
            };
            if pressed {
                assert_eq!(tied.asks(), [call]);
            } else {
                is_refused(&tied);
            }
        }
    }
}
