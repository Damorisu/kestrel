use super::notes::shown;
use super::*;
use crate::link::{Happening, Link, Step, Tie};
use crate::shell::commands::{DISCARD, DROP_PROJECT, RELOCATE, RENAME, RUN_COMMAND};
use kestrel_base::id::Id as Key;
use kestrel_proto::{Call, Overview, Project, Refusal, Reply, Space};
use std::slice::from_ref;
use std::sync::mpsc::{Receiver, Sender, channel};

pub(super) struct Tied {
    pub(super) shell: Shell,
    asked: Receiver<Step>,
    tell: Sender<Happening>,
}

pub(super) fn tied(mut shell: Shell) -> Tied {
    let (steps, asked) = channel();
    let (tell, happened) = channel();
    shell.projects.link = Some(Link { steps, happened });
    show(&shell, 1440.0, 900.0);
    send(&mut shell, Event::Focus(true));
    Tied { shell, asked, tell }
}

impl Tied {
    pub(super) fn new(projects: &[Project]) -> Self {
        let mut tied = tied(Shell::new(false).unwrap());
        tied.happen([Happening::Tie(Tie::Joined), overview(projects)]);
        tied.asks();
        tied
    }

    pub(super) fn happen(&mut self, all: impl IntoIterator<Item = Happening>) {
        for one in all {
            self.tell.send(one).unwrap();
        }
        assert!(self.shell.tick(&Fixed).unwrap());
        show(&self.shell, 1440.0, 900.0);
    }

    pub(super) fn asks(&self) -> Vec<Call> {
        let steps = self.asked.try_iter().filter_map(|step| match step {
            Step::Ask(call) => Some(call),
            _ => None,
        });
        steps.collect()
    }

    pub(super) fn sees(&self, area: Area) -> String {
        shown(&self.shell, area)
    }

    pub(super) fn can(&self, id: u16) -> bool {
        let bindings = self.shell.bindings();
        bindings.iter().any(|one| one.id == id && one.enabled)
    }
}

pub(super) fn project(name: &str, branch: Option<&str>) -> Project {
    Project {
        id: Key::new().unwrap(),
        name: name.to_owned(),
        spaces: vec![Space {
            id: Key::new().unwrap(),
            name: "기본".to_owned(),
            path: format!("/{name}"),
            branch: branch.map(str::to_owned),
            missing: false,
            archived: false,
        }],
    }
}

pub(super) fn overview(projects: &[Project]) -> Happening {
    Happening::Overview(Overview {
        projects: projects.to_vec(),
        terminals: Vec::new(),
        agents: Vec::new(),
        checkups: Vec::new(),
        profiles: Vec::new(),
    })
}

fn two() -> [Project; 2] {
    [project("매", Some("main")), project("솔개", None)]
}

#[test]
fn the_sidebar_and_the_status_tell_how_the_daemon_is() {
    let shell = Shell::new(false).unwrap();
    show(&shell, 1440.0, 900.0);
    assert!(shown(&shell, Area::Tree).starts_with("프로젝트|프로젝트 없음|"));
    assert!(shell.wake().is_none());
    let mut tied = tied(shell);
    assert_eq!(tied.sees(Area::Status), "데몬 연결 안 됨");
    tied.happen([Happening::Tie(Tie::Joining)]);
    assert!(tied.sees(Area::Tree).starts_with("프로젝트|불러오는 중|"));
    assert_eq!(tied.sees(Area::Status), "데몬 연결 중");
    tied.happen([Happening::Tie(Tie::Joined), overview(&[])]);
    let empty = "프로젝트|프로젝트 없음 (⇧⌘O로 열기)|";
    assert!(tied.sees(Area::Tree).starts_with(empty));
    assert_eq!(tied.sees(Area::Status), "데몬 연결됨");
    let mut lost = project("둥지", None);
    lost.spaces[0].missing = true;
    let [first, second] = two();
    tied.happen([overview(&[first, second, lost])]);
    let rows = tied.sees(Area::Tree);
    assert!(
        rows.starts_with("프로젝트|main|매|솔개|열 수 없음|둥지|"),
        "{rows}"
    );
    assert_eq!(tied.sees(Area::Title), "매|main");
    tied.happen([Happening::Tie(Tie::Apart), Happening::Unreached]);
    assert_eq!(tied.sees(Area::Tree), rows);
    let status = "데몬 연결 안 됨|데몬에 연결하지 못했습니다";
    assert_eq!(tied.sees(Area::Status), status);
}

#[test]
fn choosing_a_project_shows_it_above() {
    let [first, second] = two();
    let mut tied = Tied::new(&[first.clone(), second.clone()]);
    press_text(&mut tied.shell, Area::Tree, "솔개");
    assert_eq!(tied.sees(Area::Title), "솔개");
    tied.happen([overview(&[project("새것", None), first.clone(), second])]);
    assert_eq!(tied.sees(Area::Title), "솔개");
    tied.happen([overview(&[first])]);
    assert_eq!(tied.sees(Area::Title), "매|main");
    tied.happen([overview(&[])]);
    assert_eq!(tied.sees(Area::Title), "프로젝트 없음");
}

#[test]
fn a_folder_becomes_a_project_and_is_shown() {
    let [first, second] = two();
    let mut tied = Tied::new(from_ref(&first));
    command(&mut tied.shell, Binding::OPEN_PROJECT);
    assert_eq!(tied.shell.requested(), Some(Binding::OPEN_PROJECT));
    let folder = PathBuf::from("/솔개");
    let opened = tied.shell.folder(Binding::OPEN_PROJECT, folder, &Fixed);
    opened.unwrap();
    let call = Call::Add {
        path: "/솔개".to_owned(),
    };
    assert_eq!(tied.asks(), from_ref(&call));
    let added = Ok(Reply::Added(second.id));
    let both = overview(&[first.clone(), second.clone()]);
    tied.happen([both, Happening::Answer(call.clone(), added)]);
    assert_eq!(tied.sees(Area::Title), "솔개");
    let row = tied.shell.tree.selected().unwrap();
    assert_eq!(tied.shell.projects.at(row).unwrap().id, second.id);
    let told = "데몬 연결됨|프로젝트를 열었습니다: 솔개";
    assert_eq!(tied.sees(Area::Status), told);
    let taken = Err(Refusal::Taken(first.id));
    tied.happen([Happening::Answer(call.clone(), taken)]);
    assert_eq!(tied.sees(Area::Title), "매|main");
    let told = "데몬 연결됨|이미 있는 프로젝트입니다: 매";
    assert_eq!(tied.sees(Area::Status), told);
    let refused = Err(Refusal::Unusable);
    tied.happen([Happening::Answer(call, refused)]);
    let told = "데몬 연결됨|프로젝트로 쓸 수 없는 폴더입니다";
    assert_eq!(tied.sees(Area::Status), told);
    assert_eq!(tied.shell.notice.as_ref().unwrap().0, Role::Danger);
    tied.shell.notice = None;
    let odd = PathBuf::from("/a\u{202e}b");
    let opened = tied.shell.folder(Binding::OPEN_PROJECT, odd, &Fixed);
    opened.unwrap();
    assert_eq!(
        (tied.asks(), tied.sees(Area::Status)),
        (vec![], told.into())
    );
}

#[test]
fn a_palette_opened_right_after_the_page_changed_stays_open() {
    let [first, _] = two();
    let mut tied = Tied::new(&[]);
    let start = Area::OpenButton;
    tied.shell.move_focus(start, &Fixed).unwrap();
    let call = Call::Add {
        path: "/매".to_owned(),
    };
    let added = Happening::Answer(call, Ok(Reply::Added(first.id)));
    tied.happen([overview(from_ref(&first)), added]);
    command(&mut tied.shell, RUN_COMMAND);
    let results = tied.sees(Area::Results);
    assert_eq!(results, "실행할 명령을 적으세요");
    press(&mut tied.shell, NamedKey::Escape, Modifiers::NONE);
    assert_eq!(tied.shell.focus, Area::Tabs);
}

#[test]
fn a_project_is_renamed_in_the_palette() {
    let [first, second] = two();
    let mut tied = Tied::new(&[first, second.clone()]);
    press_text(&mut tied.shell, Area::Tree, "솔개");
    command(&mut tied.shell, RENAME);
    assert_eq!(tied.sees(Area::Field), "솔개");
    assert_eq!(tied.sees(Area::Results), "지금 이름과 같습니다");
    let long = "가".repeat(200);
    for (name, told) in [
        (&*long, "쓸 수 없는 이름입니다"),
        (" ", "새 이름을 적으세요"),
        ("붉은 매", "‘붉은 매’ 이름으로 바꾸기"),
    ] {
        send(&mut tied.shell, Event::Edit(Edit::SelectAll));
        typed(&mut tied.shell, name);
        assert_eq!(tied.sees(Area::Results), told, "{name:?}");
    }
    press(&mut tied.shell, NamedKey::Enter, Modifiers::NONE);
    let call = Call::Rename {
        id: second.id,
        name: "붉은 매".to_owned(),
    };
    assert_eq!(tied.asks(), from_ref(&call));
    tied.happen([Happening::Answer(call, Ok(Reply::Done))]);
    let told = "데몬 연결됨|이름을 바꿨습니다: 붉은 매";
    assert_eq!(tied.sees(Area::Status), told);
}

#[test]
fn a_project_leaves_the_list_but_its_folder_stays() {
    let [first, second] = two();
    let mut tied = Tied::new(&[first.clone(), second.clone()]);
    press_text(&mut tied.shell, Area::Tree, "솔개");
    assert!(tied.can(DROP_PROJECT) && tied.can(RENAME));
    assert!(!tied.can(RELOCATE) && !tied.can(DISCARD));
    command(&mut tied.shell, DROP_PROJECT);
    let call = Call::Remove { id: second.id };
    assert_eq!(tied.asks(), from_ref(&call));
    let gone = Happening::Answer(call, Ok(Reply::Done));
    tied.happen([overview(&[first]), gone]);
    assert_eq!(tied.sees(Area::Title), "매|main");
    let told = "데몬 연결됨|프로젝트를 목록에서 뺐습니다. 폴더는 그대로입니다";
    assert_eq!(tied.sees(Area::Status), told);
    tied.happen([overview(&[])]);
    assert!(!tied.can(DROP_PROJECT) && !tied.can(RENAME));
    assert!(tied.can(Binding::OPEN_PROJECT));
}

#[test]
fn the_folders_are_looked_at_again_only_while_the_window_is_in_front() {
    let mut tied = Tied::new(&two());
    let looks = |tied: &Tied| {
        let steps = tied.asked.try_iter();
        steps.filter(|step| matches!(step, Step::Look)).count()
    };
    looks(&tied);
    let start = Instant::now();
    let later = |seconds| start + Duration::from_secs(seconds);
    for (at, expected) in [(1, 0), (6, 1), (7, 0), (12, 1)] {
        tied.shell.on_tick(later(at)).unwrap();
        assert_eq!(looks(&tied), expected, "{at}");
    }
    assert_eq!(tied.shell.wake(), Some(Duration::from_millis(250)));
    send(&mut tied.shell, Event::Focus(false));
    assert_eq!(tied.shell.wake(), Some(Duration::from_secs(1)));
    tied.shell.on_tick(later(60)).unwrap();
    assert_eq!(looks(&tied), 0);
    send(&mut tied.shell, Event::Focus(true));
    assert_eq!(looks(&tied), 1);
}

#[test]
fn the_demo_has_no_daemon() {
    let shell = opened(1440.0, 900.0);
    let shell = shell.linked();
    assert!(shell.projects.link.is_none() && shell.wake().is_none());
    let bindings = shell.bindings();
    let open = bindings.iter().find(|one| one.id == Binding::OPEN_PROJECT);
    assert!(!open.unwrap().enabled);
}
