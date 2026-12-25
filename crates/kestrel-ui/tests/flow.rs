#![cfg(test)]

use kestrel_ui::{
    Builder, Command, DisplayList, Error, Event, Fixed, Flow, FlowLink, FlowNode, Id, Key,
    KeyEvent, KeyState, MAX_COMMANDS, Mode, Modifiers,
    NamedKey::{self, Down, Escape, Left, Right, Up},
    Pick, Point, PointerButton, PointerEvent, PointerKind, Rect, Role, ScrollPhase, ScrollUnit,
    Size, Theme, WheelEvent, Widget,
};

const AREA: (f64, f64, f64, f64) = (100., 50., 900., 700.);

fn area() -> Rect {
    Rect::new(AREA.0, AREA.1, AREA.2, AREA.3).unwrap()
}
fn node(id: u64, column: usize) -> FlowNode {
    FlowNode {
        id: Id(id),
        column,
        title: format!("칸{id}"),
        kind: "종류".to_owned(),
        state: "상태".to_owned(),
        detail: String::new(),
        tone: Role::Muted,
    }
}
fn link(from: u64, to: u64, kind: &str, count: u32) -> FlowLink {
    FlowLink {
        from: Id(from),
        to: Id(to),
        kind: kind.to_owned(),
        count,
        tone: Role::Muted,
    }
}
fn build(nodes: &[FlowNode], links: &[FlowLink]) -> kestrel_ui::Result<Flow> {
    Flow::new(nodes, links, "구석", "합계")
}
fn sample() -> Flow {
    let nodes = [node(1, 0), node(2, 1), node(3, 1), node(4, 2)];
    let links = [
        link(1, 2, "지시", 2),
        link(1, 3, "지시", 1),
        link(2, 4, "명령", 5),
        link(4, 2, "출력", 4),
        link(2, 4, "저장", 1),
    ];
    build(&nodes, &links).unwrap()
}
fn paint_in(flow: &Flow, area: Rect) -> DisplayList {
    let size = Size::new(area.right(), area.bottom()).unwrap();
    let mut out = Builder::new(size).unwrap();
    let theme = Theme::new(Mode::Light);
    flow.paint(area, &theme, &Fixed, &mut out).unwrap();
    out.finish().unwrap()
}
fn texts(flow: &Flow) -> Vec<(String, Point)> {
    let text = |command: &Command| match command {
        Command::Text { text, origin, .. } => Some((text.clone(), *origin)),
        _ => None,
    };
    let list = paint_in(flow, area());
    list.commands().iter().filter_map(text).collect()
}
fn spots(flow: &Flow, wanted: &str) -> Vec<Point> {
    let found = texts(flow).into_iter().filter(|(text, _)| text == wanted);
    found.map(|(_, at)| at).collect()
}
fn card(flow: &Flow, id: u64) -> Point {
    spots(flow, &format!("칸{id}"))[0]
}
fn send(flow: &mut Flow, event: Event) {
    assert_eq!(flow.event(&event, area(), &Fixed).unwrap(), None);
}
fn press(flow: &mut Flow, key: NamedKey, modifiers: Modifiers) {
    let key = KeyEvent::new(Key::Named(key), KeyState::Down, true, modifiers).unwrap();
    send(flow, Event::Key(key));
}
fn point(flow: &mut Flow, kind: PointerKind, x: f64, y: f64) {
    let at = Point::new(x, y).unwrap();
    let event = PointerEvent::new(kind, at, Some(PointerButton::Left), 1);
    send(flow, Event::Pointer(event.unwrap()));
}
fn click(flow: &mut Flow, at: Point) {
    point(flow, PointerKind::Down, at.x(), at.y());
    point(flow, PointerKind::Up, at.x(), at.y());
}
fn wheel(flow: &mut Flow, (x, y): (f64, f64), dx: f64, dy: f64) {
    let at = Point::new(x, y).unwrap();
    let (phase, momentum) = (ScrollPhase::Changed, ScrollPhase::None);
    let event = WheelEvent::new(at, dx, dy, ScrollUnit::Points, phase, momentum);
    send(flow, Event::Wheel(event.unwrap()));
}
fn moved(before: Point, after: Point) -> (f64, f64) {
    (after.x() - before.x(), after.y() - before.y())
}

#[test]
fn malformed_graphs_are_refused() {
    let two = [node(1, 0), node(2, 1)];
    let refused = |nodes: &[FlowNode], links: &[FlowLink]| build(nodes, links).unwrap_err();
    let twice = [node(1, 0), node(1, 1)];
    assert_eq!(refused(&twice, &[]), Error::Invalid("duplicate flow node"));
    for link in [
        link(1, 3, "가", 1),
        link(3, 1, "가", 1),
        link(1, 1, "가", 1),
    ] {
        assert_eq!(refused(&two, &[link]), Error::Invalid("flow link"));
    }
    let twice = [link(1, 2, "가", 1), link(1, 2, "가", 2)];
    assert_eq!(refused(&two, &twice), Error::Invalid("duplicate flow link"));
    assert_eq!(refused(&[node(1, 64)], &[]), Error::Limit("flow columns"));
    let mut long = node(1, 63);
    long.detail = "a".repeat(256);
    assert!(build(&[long.clone()], &[]).is_ok());
    long.detail.push('a');
    assert_eq!(refused(&[long], &[]), Error::Limit("flow text"));
    let long = link(1, 2, &"a".repeat(257), 1);
    assert_eq!(refused(&two, &[long]), Error::Limit("flow text"));
}

#[test]
fn the_largest_graph_still_fits_one_drawing() {
    let nodes: Vec<_> = (0..500).map(|id| node(id, id as usize % 4)).collect();
    let ends = |at: u64| (at % 500, (at % 500 + 1 + at / 500) % 500);
    let links: Vec<_> = (0..2_000)
        .map(|at| link(ends(at).0, ends(at).1, &format!("종류{at}"), u32::MAX))
        .collect();
    let mut flow = build(&nodes, &links).unwrap();
    let screen = Rect::new(0., 0., 2560., 1440.).unwrap();
    assert!(paint_in(&flow, screen).commands().len() < MAX_COMMANDS);
    flow.pick(Some(Pick::Node(Id(250)))).unwrap();
    assert!(paint_in(&flow, screen).commands().len() < MAX_COMMANDS);
    let mut more = nodes;
    more.push(node(500, 0));
    assert_eq!(build(&more, &[]), Err(Error::Limit("flow nodes")));
    let mut links = links;
    links.push(link(0, 499, "하나 더", 1));
    assert_eq!(build(&more[..500], &links), Err(Error::Limit("flow links")));
}

#[test]
fn every_exchange_is_counted_once_in_the_matrix() {
    let flow = sample();
    for (cell, expected) in [
        ("2 지시", 1),
        ("1 지시", 1),
        ("6 명령·저장", 1),
        ("4 출력", 1),
    ] {
        assert_eq!(spots(&flow, cell).len(), expected, "{cell}");
    }
    let total = spots(&flow, "합계");
    let (row, column) = (total[1], total[0]);
    let mut sums: Vec<_> = texts(&flow)
        .into_iter()
        .filter(|(text, at)| at.x() > column.x() - 9. && text.parse::<u32>().is_ok())
        .map(|(text, _)| text)
        .collect();
    assert_eq!(sums, ["3", "6", "0", "4", "13"]);
    sums = texts(&flow)
        .into_iter()
        .filter(|(text, at)| at.y() == row.y() && text.parse::<u32>().is_ok())
        .map(|(text, _)| text)
        .collect();
    assert_eq!(sums, ["0", "6", "1", "6", "13"]);
}

#[test]
fn a_part_is_picked_on_its_card_its_row_and_its_column() {
    let mut flow = sample();
    for spot in spots(&flow, "칸2") {
        flow.pick(None).unwrap();
        click(&mut flow, spot);
        assert_eq!(flow.picked(), Some(Pick::Node(Id(2))));
    }
    assert_eq!(spots(&flow, "칸2").len(), 3);
}

#[test]
fn a_relation_is_picked_on_its_wire_and_its_cell() {
    let mut flow = sample();
    let pair = |from, to| {
        Some(Pick::Pair {
            from: Id(from),
            to: Id(to),
        })
    };
    let badge = spots(&flow, "5")[0];
    click(&mut flow, badge);
    assert_eq!(flow.picked(), pair(2, 4));
    for (cell, expected) in [
        ("4 출력", pair(4, 2)),
        ("6 명령·저장", pair(2, 4)),
        ("1 지시", pair(1, 3)),
    ] {
        let at = spots(&flow, cell)[0];
        click(&mut flow, at);
        assert_eq!(flow.picked(), expected);
    }
    click(&mut flow, Point::new(AREA.0 + 2., AREA.1 + 2.).unwrap());
    assert_eq!(flow.picked(), None);
    let unknown = Err(Error::Invalid("flow pick"));
    assert_eq!(flow.pick(Some(Pick::Node(Id(9)))), unknown);
    assert_eq!(flow.pick(pair(1, 9)), unknown);
    assert_eq!(flow.pick(pair(9, 1)), unknown);
}

#[test]
fn arrows_walk_the_cards_and_escape_lets_go() {
    let mut flow = sample();
    let steps = [
        (Down, 1),
        (Left, 1),
        (Right, 2),
        (Down, 3),
        (Down, 3),
        (Up, 2),
        (Up, 2),
        (Right, 4),
        (Right, 4),
    ];
    for (key, expected) in steps {
        press(&mut flow, key, Modifiers::NONE);
        assert_eq!(flow.picked(), Some(Pick::Node(Id(expected))), "{key:?}");
    }
    press(&mut flow, Left, Modifiers::SHIFT);
    assert_eq!(flow.picked(), Some(Pick::Node(Id(4))));
    press(&mut flow, Escape, Modifiers::NONE);
    assert_eq!(flow.picked(), None);
}

#[test]
fn a_card_moves_alone_and_the_canvas_moves_together() {
    let mut flow = sample();
    let (one, two) = (card(&flow, 1), card(&flow, 2));
    point(&mut flow, PointerKind::Down, two.x(), two.y());
    point(&mut flow, PointerKind::Drag, two.x() + 40., two.y() - 30.);
    point(&mut flow, PointerKind::Drag, two.x() + 50., two.y() - 20.);
    point(&mut flow, PointerKind::Up, two.x() + 50., two.y() - 20.);
    point(&mut flow, PointerKind::Drag, 0., 0.);
    assert_eq!(moved(two, card(&flow, 2)), (50., -20.));
    assert_eq!(card(&flow, 1), one);
    press(&mut flow, Right, Modifiers::OPTION);
    press(&mut flow, Down, Modifiers::OPTION);
    assert_eq!(moved(two, card(&flow, 2)), (58., -12.));
    assert_eq!(card(&flow, 1), one);
    let (x, y) = (AREA.0 + 2., AREA.1 + 2.);
    point(&mut flow, PointerKind::Down, x, y);
    point(&mut flow, PointerKind::Drag, x + 15., y + 25.);
    let at = Point::new(x, y).unwrap();
    let cancel = PointerEvent::new(PointerKind::Cancel, at, None, 0);
    send(&mut flow, Event::Pointer(cancel.unwrap()));
    point(&mut flow, PointerKind::Drag, x, y);
    wheel(&mut flow, (x, y), 5., -5.);
    assert_eq!(moved(one, card(&flow, 1)), (20., 20.));
    assert_eq!(moved(two, card(&flow, 2)), (78., 8.));
}

#[test]
fn nothing_can_be_lost_outside_the_canvas() {
    let mut flow = sample();
    let (x, y) = (AREA.0 + 2., AREA.1 + 2.);
    for far in [1e9, -1e9] {
        wheel(&mut flow, (x, y), far, far);
        let seen = (1..=4).any(|id| {
            let at = card(&flow, id);
            at.x() > AREA.0 - 200. && at.x() < AREA.0 + AREA.2
        });
        assert!(seen, "{far}");
    }
    for id in 1..=4 {
        flow.pick(Some(Pick::Node(Id(id)))).unwrap();
        assert!(area().contains(card(&flow, id)), "{id}");
    }
    let four = card(&flow, 4);
    point(&mut flow, PointerKind::Down, four.x(), four.y());
    point(&mut flow, PointerKind::Drag, 1e300, -1e300);
    point(&mut flow, PointerKind::Up, 1e300, -1e300);
    paint_in(&flow, area());
    press(&mut flow, Left, Modifiers::NONE);
    assert!(area().contains(card(&flow, 2)) || area().contains(card(&flow, 3)));
}

#[test]
fn unrelated_wires_step_back_when_something_is_picked() {
    let mut flow = sample();
    let counts = |flow: &Flow| {
        let above = |at: &Point| at.y() < spots(flow, "구석")[0].y();
        let wires = ["2", "1", "5", "4"];
        wires.map(|count| spots(flow, count).iter().filter(|at| above(at)).count())
    };
    assert_eq!(counts(&flow), [1, 2, 1, 1]);
    flow.pick(Some(Pick::Node(Id(1)))).unwrap();
    assert_eq!(counts(&flow), [1, 1, 0, 0]);
    let pair = Pick::Pair {
        from: Id(4),
        to: Id(2),
    };
    flow.pick(Some(pair)).unwrap();
    assert_eq!(counts(&flow), [0, 0, 0, 1]);
}

#[test]
fn a_picked_cell_lights_only_its_row_its_column_and_itself() {
    let mut flow = sample();
    let theme = Theme::new(Mode::Light);
    let colors = |flow: &Flow, role: Role| {
        let wanted = theme.color(role);
        let list = paint_in(flow, area());
        let table = spots(flow, "구석")[0].y() - 9.;
        let text = |command: &Command| match command {
            Command::Text {
                text,
                origin,
                color,
                ..
            } if *color == wanted && origin.y() > table => Some(text.clone()),
            _ => None,
        };
        let cell = |command: &Command| match command {
            Command::Fill { rect, color, .. } => *color == wanted && rect.y() > table + 9.,
            _ => false,
        };
        let commands = list.commands();
        let cells = commands.iter().filter(|command| cell(command)).count();
        (commands.iter().filter_map(text).collect::<Vec<_>>(), cells)
    };
    let none: [&str; 0] = [];
    assert_eq!(colors(&flow, Role::Focus).0, none);
    assert_eq!(colors(&flow, Role::Selection).1, 0);
    assert_eq!(colors(&flow, Role::Track).1, 4);
    let pair = Pick::Pair {
        from: Id(2),
        to: Id(4),
    };
    flow.pick(Some(pair)).unwrap();
    assert_eq!(colors(&flow, Role::Focus).0, ["칸4", "칸2"]);
    assert_eq!(colors(&flow, Role::Selection).1, 1);
    assert_eq!(colors(&flow, Role::Track).1, 3);
    flow.pick(Some(Pick::Node(Id(2)))).unwrap();
    assert_eq!(colors(&flow, Role::Focus).0, ["칸2", "칸2"]);
    assert_eq!(colors(&flow, Role::Selection).1, 3);
}

#[test]
fn any_size_draws() {
    let empty = build(&[], &[]).unwrap();
    for (w, h) in [(0., 0.), (1., 1.), (40., 900.), (900., 40.), (300., 200.)] {
        let area = Rect::new(0., 0., w, h).unwrap();
        for mut flow in [empty.clone(), sample()] {
            for key in [Right, Down, Escape] {
                paint_in(&flow, area);
                let key = KeyEvent::new(Key::Named(key), KeyState::Down, false, Modifiers::NONE);
                let key = Event::Key(key.unwrap());
                flow.event(&key, area, &Fixed).unwrap();
                flow.event(&Event::Focus(true), area, &Fixed).unwrap();
            }
        }
    }
}

#[test]
fn a_graph_that_changes_keeps_the_view() {
    let mut flow = sample();
    let (x, y) = (card(&flow, 3).x(), card(&flow, 3).y());
    point(&mut flow, PointerKind::Down, x, y);
    point(&mut flow, PointerKind::Drag, x + 30., y + 40.);
    point(&mut flow, PointerKind::Up, x + 30., y + 40.);
    wheel(&mut flow, (500., 600.), -20., -30.);
    let before = [1, 2, 3, 4].map(|id| card(&flow, id));
    let nodes = [node(1, 0), node(2, 1), node(3, 1), node(4, 2), node(5, 1)];
    flow.update(&nodes, &[link(1, 5, "지시", 1)]).unwrap();
    assert_eq!([1, 2, 3, 4].map(|id| card(&flow, id)), before);
    assert_eq!(flow.picked(), Some(Pick::Node(Id(3))));
    let fresh = card(&flow, 5);
    assert_eq!(fresh.x(), before[1].x());
    assert!(before.iter().all(|at| *at != fresh));
    flow.update(&nodes[..2], &[]).unwrap();
    assert_eq!(flow.picked(), None);
    assert_eq!([1, 2].map(|id| card(&flow, id)), [before[0], before[1]]);
    let twice = [node(1, 0), node(1, 1)];
    assert!(flow.update(&twice, &[]).is_err());
    assert_eq!(card(&flow, 1), before[0]);
}

#[test]
fn a_card_is_opened_by_a_double_click_or_enter() {
    let mut flow = sample();
    let at = card(&flow, 2);
    let mut twice = |clicks| {
        let kinds = [PointerKind::Down, PointerKind::Up];
        kinds.map(|kind| {
            let event = PointerEvent::new(kind, at, Some(PointerButton::Left), clicks);
            let event = Event::Pointer(event.unwrap());
            flow.event(&event, area(), &Fixed).unwrap()
        })
    };
    let opened = Some(kestrel_ui::Action::Activate(Id(2)));
    assert_eq!(twice(1), [None, None]);
    assert!(twice(2).contains(&opened));
    let key = KeyEvent::new(
        Key::Named(NamedKey::Enter),
        KeyState::Down,
        false,
        Modifiers::NONE,
    );
    let key = Event::Key(key.unwrap());
    assert_eq!(flow.event(&key, area(), &Fixed).unwrap(), opened);
    send(&mut flow, Event::Focus(true));
    press(&mut flow, Escape, Modifiers::NONE);
    assert_eq!(flow.event(&key, area(), &Fixed).unwrap(), None);
}
