use super::*;
use crate::window::ax::{GUARDED, WORDS, chosen, seen};
use kestrel_sys::apple::{AxAct, AxValue};
use kestrel_ui::{
    Id,
    ax::{Action, Key, Node, Role, Tree, Written},
};

#[derive(Default)]
struct Desk {
    looked: usize,
    label: String,
    focus: u64,
    caret: usize,
    notice: Option<String>,
    acts: Vec<(Key, Action)>,
    reveal: Option<PathBuf>,
}
type Shared = Rc<RefCell<Desk>>;

struct Screen(Shared);

fn page(desk: &Desk) -> Node {
    let area = rect(0.0, 0.0, 300.0, 200.0);
    let button = Node::new(Key::area(Id(1)), Role::Button, &desk.label, area);
    let text = Written {
        text: "가🦅b".to_owned(),
        selected: desk.caret..desk.caret,
    };
    let editor = Node::new(Key::area(Id(2)), Role::Editor, "노트", area);
    let children = vec![
        button.focused(desk.focus == 1),
        editor.written(text).focused(desk.focus == 2),
    ];
    Node::new(Key::area(Id(9)), Role::Window, "창", area).children(children)
}

impl Client for Screen {
    fn frame(&self, size: Size, _: bool, _: &dyn Measure) -> Result<DisplayList> {
        Ok(Builder::new(size)?.finish()?)
    }
    fn event(&mut self, _: Event, _: &dyn Measure) -> Result<bool> {
        Ok(true)
    }
    fn access(&mut self, _: Size, _: &dyn Measure) -> Result<Option<Tree>> {
        let mut desk = self.0.borrow_mut();
        desk.looked += 1;
        Ok(Some(Tree::new(page(&desk))?))
    }
    fn act(&mut self, key: Key, action: Action, _: &dyn Measure) -> Result<Option<&'static str>> {
        self.0.borrow_mut().acts.push((key, action));
        Ok((key.area == Id(1)).then_some("직접"))
    }
    fn told(&self) -> Option<String> {
        self.0.borrow().notice.clone()
    }
    fn reveal(&mut self) -> Option<PathBuf> {
        self.0.borrow_mut().reveal.take()
    }
    fn bindings(&self) -> Vec<Binding> {
        Vec::new()
    }
}

fn opened(run: impl Fn(&FakeToken, &Rc<Controller<FakeHost>>, &Shared) + 'static) {
    let desk = Shared::default();
    let client = Box::new(Screen(Rc::clone(&desk)));
    let host = FakeHost::new(move |main, controller| {
        controller.launched(main);
        run(main, controller, &desk);
        Ok(())
    });
    let options = WindowOptions {
        initial: size(320.0, 240.0),
        min: size(200.0, 200.0),
        dark: None,
    };
    run_with(host, options, client).unwrap();
}

fn heard(controller: &Controller<FakeHost>) -> Vec<String> {
    std::mem::take(&mut controller.host.0.borrow_mut().heard)
}

fn described(controller: &Controller<FakeHost>) -> Vec<Vec<AxNode>> {
    std::mem::take(&mut controller.host.0.borrow_mut().described)
}

#[test]
fn nothing_is_described_until_someone_asks() {
    opened(|main, controller, desk| {
        controller.send(main, Event::Focus(true), false);
        assert_eq!((desk.borrow().looked, heard(controller).len()), (0, 0));
        for _ in 0..3 {
            controller.asked(main);
        }
        assert_eq!(desk.borrow().looked, 1);
        let all = described(controller);
        let [nodes] = all.as_slice() else { panic!() };
        assert_eq!(nodes.len(), 2);
        assert_eq!((nodes[0].role, nodes[0].key), ("AXButton", (1, 0)));
        assert_eq!(heard(controller), ["Layout"]);
    });
}

#[test]
fn only_what_changed_is_told() {
    opened(|main, controller, desk| {
        desk.borrow_mut().focus = 1;
        controller.asked(main);
        assert_eq!(heard(controller), ["Layout", "Focus((1, 0))"]);
        let turn = |change: &dyn Fn(&mut Desk)| {
            change(&mut desk.borrow_mut());
            controller.send(main, Event::Focus(true), false);
            (described(controller).len(), heard(controller))
        };
        described(controller);
        assert_eq!(turn(&|_| {}), (0, vec![]));
        let moved = turn(&|desk| desk.focus = 2);
        assert_eq!(moved, (1, vec!["Layout".into(), "Focus((2, 0))".into()]));
        let typed = turn(&|desk| desk.caret = 3);
        assert_eq!(typed, (1, vec!["Chosen((2, 0))".into()]));
        let named = turn(&|desk| desk.label = "열기".into());
        assert_eq!(named, (1, vec![]));
        let told = turn(&|desk| desk.notice = Some("저장했습니다".into()));
        assert_eq!(told, (0, vec!["저장했습니다".into()]));
        assert_eq!(turn(&|_| {}), (0, vec![]));
        assert_eq!(turn(&|desk| desk.notice = None), (0, vec![]));
    });
}

#[test]
fn it_goes_quiet_when_nobody_has_asked_for_a_while() {
    opened(|main, controller, desk| {
        let wait = |seconds| {
            let mut host = controller.host.0.borrow_mut();
            host.clock += Duration::from_secs(seconds);
        };
        controller.asked(main);
        controller.host.0.borrow_mut().reader = true;
        wait(40);
        controller.send(main, Event::Focus(true), false);
        assert_eq!((desk.borrow().looked, described(controller).len()), (2, 1));
        controller.host.0.borrow_mut().reader = false;
        controller.send(main, Event::Focus(true), false);
        assert_eq!(described(controller), [Vec::new()]);
        controller.send(main, Event::Focus(true), false);
        assert_eq!((desk.borrow().looked, described(controller).len()), (2, 0));
        controller.asked(main);
        assert_eq!(described(controller).len(), 1);
    });
}

#[test]
fn what_assistance_asks_for_goes_through_the_client() {
    opened(|main, controller, desk| {
        desk.borrow_mut().reveal = Some(PathBuf::from("/tmp/a"));
        assert!(!controller.act(main, (1, 0), AxAct::Press));
        assert_eq!(heard(controller), ["직접"]);
        assert!(controller.act(main, (2, 7 | WORDS), AxAct::Open(true)));
        assert!(controller.act(main, (2, 7), AxAct::Focus));
        let row = Key::new(Id(2), 7);
        assert_eq!(
            desk.borrow().acts,
            [
                (Key::area(Id(1)), Action::Press),
                (row, Action::Open(true)),
                (row, Action::Focus),
            ]
        );
        let events = controller.host.0.borrow().events.clone();
        let shown = events.iter().filter(|one| one.starts_with("reveal"));
        assert_eq!(shown.collect::<Vec<_>>(), ["reveal:/tmp/a"]);
    });
}

#[test]
fn a_new_size_is_described_after_the_callback() {
    opened(|main, controller, desk| {
        let wider = kestrel_sys::apple::Size {
            width: 500.0,
            height: 400.0,
        };
        controller.changed(main, wider, 1.0, false);
        assert_eq!(desk.borrow().looked, 0);
        controller.asked(main);
        let taller = kestrel_sys::apple::Size {
            width: 500.0,
            height: 500.0,
        };
        controller.changed(main, taller, 1.0, false);
        assert_eq!(desk.borrow().looked, 1);
        let timers = std::mem::take(&mut controller.host.0.borrow_mut().timers);
        for (delay, run) in timers {
            if delay.is_zero() {
                run(main);
            }
        }
        assert_eq!(desk.borrow().looked, 2);
    });
}

#[test]
fn every_part_of_the_screen_has_a_role_macos_knows() {
    let area = rect(0.0, 0.0, 10.0, 10.0);
    let node = |role| Node::new(Key::new(Id(4), 3), role, "이름", area).value("값");
    for (role, name, label, value) in [
        (Role::Window, "AXGroup", "이름", AxValue::Text("값".into())),
        (
            Role::Toolbar,
            "AXToolbar",
            "이름",
            AxValue::Text("값".into()),
        ),
        (Role::Group, "AXGroup", "이름", AxValue::Text("값".into())),
        (Role::Button, "AXButton", "이름", AxValue::Text("값".into())),
        (Role::Tabs, "AXTabGroup", "이름", AxValue::Text("값".into())),
        (Role::Tab, "AXRadioButton", "이름", AxValue::Number(0)),
        (Role::List, "AXOutline", "이름", AxValue::Text("값".into())),
        (Role::Row, "AXRow", "이름", AxValue::Nothing),
        (
            Role::Text,
            "AXStaticText",
            "",
            AxValue::Text("이름, 값".into()),
        ),
        (
            Role::Cell,
            "AXStaticText",
            "",
            AxValue::Text("이름, 값".into()),
        ),
        (Role::Heading(2), "AXHeading", "이름", AxValue::Number(2)),
        (Role::Link, "AXLink", "이름", AxValue::Text("값".into())),
        (Role::Check, "AXCheckBox", "이름", AxValue::Number(0)),
        (
            Role::Field,
            "AXTextField",
            "이름",
            AxValue::Text("값".into()),
        ),
        (
            Role::Editor,
            "AXTextArea",
            "이름",
            AxValue::Text("값".into()),
        ),
        (Role::Image, "AXImage", "이름", AxValue::Text("값".into())),
        (Role::Table, "AXGroup", "이름", AxValue::Text("값".into())),
        (
            Role::Splitter,
            "AXSplitter",
            "이름",
            AxValue::Text("값".into()),
        ),
    ] {
        let seen = seen(&node(role));
        assert_eq!((seen.role, &*seen.label, seen.value), (name, label, value));
    }
    let checked = seen(&node(Role::Check).checked(Some(true)).guarded(true));
    assert_eq!(
        (checked.value, checked.help),
        (AxValue::Number(1), Some(GUARDED))
    );
    let row = seen(
        &node(Role::Row)
            .place(Some((6, 9)))
            .open(Some(true))
            .level(2),
    );
    assert_eq!((row.index, row.open, row.level), (5, true, 2));
    let [words] = row.children.as_slice() else {
        panic!()
    };
    assert_eq!((words.key, words.role), ((4, 3 | WORDS), "AXStaticText"));
    assert_eq!(words.value, AxValue::Text("이름, 값".into()));
    let gap = Node::new(Key::new(Id(4), 1), Role::Row, "", area);
    let list = node(Role::List).children(vec![gap, node(Role::Row)]);
    assert_eq!(seen(&list).children, [seen(&node(Role::Row))]);
}

#[test]
fn the_caret_is_counted_the_way_macos_counts_it() {
    let written = |selected| Written {
        text: "가🦅b".to_owned(),
        selected,
    };
    for (selected, expected) in [(0..0, (0, 0)), (3..7, (1, 2)), (7..8, (3, 1))] {
        let range = chosen(&written(selected)).unwrap();
        assert_eq!((range.location, range.length), expected);
    }
    for bad in [1..3, 0..9] {
        assert_eq!(chosen(&written(bad)), None);
    }
}
