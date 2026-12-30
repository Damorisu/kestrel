#![cfg(test)]

use kestrel_ui::{
    Action, Builder, Command, Error, Event, Fixed, Id, Key, KeyEvent, KeyState, Mode, Modifiers,
    NamedKey::{self, Enter, Left, Right},
    Point, PointerButton, PointerEvent, PointerKind, Rect, ScrollPhase, ScrollUnit, Size, Tabs,
    Theme, WheelEvent, Widget,
};

fn area(w: f64) -> Rect {
    Rect::new(10., 20., w, 30.).unwrap()
}
fn tabs(count: u64) -> Tabs {
    let tabs: Vec<_> = (1..=count).map(|id| (Id(id), format!("탭{id}"))).collect();
    Tabs::new(&tabs).unwrap()
}
fn press(tabs: &mut Tabs, key: NamedKey, modifiers: Modifiers) -> Option<Action> {
    let key = KeyEvent::new(Key::Named(key), KeyState::Down, true, modifiers).unwrap();
    tabs.event(&Event::Key(key), area(300.), &Fixed).unwrap()
}
fn click(tabs: &mut Tabs, x: f64, button: PointerButton) -> Option<Action> {
    let at = Point::new(x, 49.).unwrap();
    let down = PointerEvent::new(PointerKind::Down, at, Some(button), 1).unwrap();
    tabs.event(&Event::Pointer(down), area(300.), &Fixed)
        .unwrap()
}
fn paint(tabs: &Tabs, w: f64) -> kestrel_ui::DisplayList {
    let mut out = Builder::new(Size::new(400., 60.).unwrap()).unwrap();
    let theme = Theme::new(Mode::Light);
    tabs.paint(area(w), &theme, &Fixed, &mut out).unwrap();
    out.finish().unwrap()
}
fn titles(tabs: &Tabs, w: f64) -> Vec<String> {
    let texts = |c: &Command| match c {
        Command::Text { text, .. } => Some(text.replace('탭', "")),
        _ => None,
    };
    paint(tabs, w).commands().iter().filter_map(texts).collect()
}

#[test]
fn malformed_tabs_are_refused() {
    let tab = |id, bytes| (Id(id), "a".repeat(bytes));
    let duplicate = Tabs::new(&[tab(1, 1), tab(1, 1)]);
    assert_eq!(duplicate, Err(Error::Invalid("duplicate tab id")));
    assert!(Tabs::new(&[tab(1, 256)]).is_ok());
    assert_eq!(Tabs::new(&[tab(1, 257)]), Err(Error::Limit("tab title")));
    let mut many: Vec<_> = (0..256).map(|id| tab(id, 1)).collect();
    assert!(Tabs::new(&many).is_ok());
    many.push(tab(256, 1));
    assert_eq!(Tabs::new(&many), Err(Error::Limit("tabs")));
}

#[test]
fn keys_go_around_and_clicks_pick_the_same_tabs() {
    let (mut keyed, mut clicked) = (tabs(3), tabs(3));
    assert_eq!(keyed.selected(), Some(Id(1)));
    for (id, x) in [(2, 110.), (3, 309.9), (1, 109.9), (3, 210.), (2, 209.9)] {
        let key = if id == 3 && keyed.selected() == Some(Id(1)) || id == 2 && x > 200. {
            Left
        } else {
            Right
        };
        let expected = Some(Action::Select(Id(id)));
        assert_eq!(press(&mut keyed, key, Modifiers::NONE), expected);
        assert_eq!(click(&mut clicked, x, PointerButton::Left), expected);
        assert_eq!(keyed, clicked);
    }
}

#[test]
fn other_input_changes_nothing() {
    let mut t = tabs(2);
    assert_eq!(press(&mut t, Right, Modifiers::SHIFT), None);
    assert_eq!(press(&mut t, Enter, Modifiers::NONE), None);
    assert_eq!(click(&mut t, 200., PointerButton::Right), None);
    for x in [9., 50., 310., 311.] {
        assert_eq!(click(&mut t, x, PointerButton::Left), None);
    }
    t.select(Id(2)).unwrap();
    assert_eq!(click(&mut t, 9., PointerButton::Left), None);
    let mut narrow = tabs(1);
    assert_eq!(click(&mut narrow, 250., PointerButton::Left), None);
    let widest = Command::PushClip(Rect::new(18., 20., 184., 30.).unwrap());
    assert!(paint(&narrow, 300.).commands().contains(&widest));
    assert_eq!(press(&mut narrow, Left, Modifiers::NONE), None);
    assert_eq!(narrow.selected(), Some(Id(1)));
}

#[test]
fn closing_prefers_the_right_neighbor_then_the_left() {
    let mut t = tabs(5);
    t.select(Id(3)).unwrap();
    assert_eq!(t.close(Id(3)), Ok(Some(Id(4))));
    assert_eq!(t.close(Id(1)), Ok(Some(Id(4))));
    assert_eq!(t.close(Id(5)), Ok(Some(Id(4))));
    assert_eq!(t.close(Id(4)), Ok(Some(Id(2))));
    assert_eq!(t.close(Id(2)), Ok(None));
    assert_eq!(t.selected(), None);
    assert_eq!(press(&mut t, Right, Modifiers::NONE), None);
    assert_eq!(press(&mut t, Left, Modifiers::NONE), None);
    assert_eq!(click(&mut t, 50., PointerButton::Left), None);
    assert_eq!(titles(&t, 300.), Vec::<String>::new());
}

#[test]
fn unknown_tabs_are_refused() {
    let mut t = tabs(2);
    let before = t.clone();
    assert_eq!(t.select(Id(9)), Err(Error::Invalid("tab")));
    assert_eq!(t.close(Id(9)), Err(Error::Invalid("tab")));
    assert_eq!(t, before);
}

#[test]
fn tabs_that_do_not_fit_scroll_to_the_selected_one() {
    let mut t = tabs(10);
    assert_eq!(titles(&t, 192.), ["1", "2"]);
    t.select(Id(5)).unwrap();
    assert_eq!(titles(&t, 192.), ["4", "5"]);
    assert_eq!(titles(&t, 200.), ["3", "4", "5"]);
    press(&mut t, Right, Modifiers::NONE);
    press(&mut t, Left, Modifiers::NONE);
    assert_eq!(titles(&t, 300.), ["3", "4", "5", "6"]);
    let expected = Some(Action::Select(Id(6)));
    assert_eq!(click(&mut t, 309., PointerButton::Left), expected);
}

#[test]
fn the_wheel_reaches_hidden_tabs_until_the_selection_changes() {
    let mut t = tabs(10);
    let (at, none) = (Point::new(50., 30.).unwrap(), ScrollPhase::None);
    let wheel = WheelEvent::new(at, -4., 0., ScrollUnit::Lines, none, none).unwrap();
    assert_eq!(t.event(&Event::Wheel(wheel), area(192.), &Fixed), Ok(None));
    assert_eq!(titles(&t, 192.), ["5", "6"]);
    t.event(&Event::Focus(true), area(192.), &Fixed).unwrap();
    assert_eq!(titles(&t, 192.), ["5", "6"]);
    let mut closed = t.clone();
    closed.close(Id(9)).unwrap();
    assert_eq!(titles(&closed, 192.), ["1", "2"]);
    let mut chosen = t.clone();
    chosen.select(Id(1)).unwrap();
    assert_eq!(titles(&chosen, 192.), ["1", "2"]);
    assert_eq!(
        press(&mut t, Right, Modifiers::NONE),
        Some(Action::Select(Id(2)))
    );
    assert_eq!(titles(&t, 192.), ["2", "3"]);
}

#[test]
fn the_selected_tab_is_marked_and_the_focus_is_ringed() {
    let mut t = tabs(2);
    let head = "display 1 400.000 60.000\n\
                fill 10.000 20.000 300.000 30.000 0.000 #EEEEEEFF\n\
                clip 10.000 20.000 300.000 30.000\n";
    let plain = "fill 10.000 20.000 150.000 30.000 0.000 #FFFFFFFF\n";
    let ring = "fill 10.000 20.000 150.000 30.000 0.000 #0F4A96FF\n\
                fill 12.000 22.000 146.000 26.000 0.000 #FFFFFFFF\n";
    let rest = "fill 10.000 20.000 150.000 2.000 0.000 #0F4A96FF\n\
                clip 18.000 20.000 134.000 30.000\n\
                text 77.000 39.000 system 13.000 #0B0B0BFF \"탭1\"\n\
                pop\n\
                clip 168.000 20.000 134.000 30.000\n\
                text 227.000 39.000 system 13.000 #474747FF \"탭2\"\n\
                pop\n\
                pop\n";
    assert_eq!(paint(&t, 300.).snapshot(), [head, plain, rest].concat());
    t.event(&Event::Focus(true), area(300.), &Fixed).unwrap();
    assert_eq!(paint(&t, 300.).snapshot(), [head, ring, rest].concat());
}

#[test]
fn a_tab_put_first_leaves_the_chosen_one() {
    let mut tabs = tabs(2);
    let chosen = tabs.selected();
    tabs.put_first(Id(9), "흐름").unwrap();
    assert_eq!(tabs.selected(), chosen);
    assert_eq!(titles(&tabs, 900.0)[0], "흐름");
    tabs.put_first(Id(9), "다시").unwrap();
    assert_eq!(titles(&tabs, 900.0).len(), 3);
}

#[test]
fn a_tab_that_is_not_there_gets_no_new_name() {
    let mut t = tabs(2);
    t.select(Id(2)).unwrap();
    let before = paint(&t, 300.);
    t.retitle(Id(3), "셋").unwrap();
    assert_eq!(paint(&t, 300.), before);
    t.retitle(Id(1), "하나").unwrap();
    assert_ne!(paint(&t, 300.), before);
    assert_eq!(t.selected(), Some(Id(2)));
}
