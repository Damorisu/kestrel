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
        last: 0,
    }
}
fn build(nodes: &[FlowNode], links: &[FlowLink]) -> kestrel_ui::Result<Flow> {
    Flow::new(nodes, links, "구석", "합계")
}
fn links() -> Vec<FlowLink> {
    vec![
        link(1, 2, "지시", 2),
        link(1, 3, "지시", 1),
        link(2, 4, "명령", 5),
        link(4, 2, "출력", 4),
        link(2, 4, "저장", 1),
    ]
}
fn sample() -> Flow {
    let nodes = [node(1, 0), node(2, 1), node(3, 1), node(4, 2)];
    build(&nodes, &links()).unwrap()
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
fn counts_apart(list: &DisplayList) -> usize {
    let badge = |command: &Command| match command {
        Command::Fill { rect, radius, .. } if (rect.h(), *radius) == (16.0, 8.0) => Some(*rect),
        _ => None,
    };
    let badges: Vec<_> = list.commands().iter().filter_map(badge).collect();
    for (at, one) in badges.iter().enumerate() {
        let apart = |other: &Rect| one.intersect(*other).is_none();
        assert!(badges[at + 1..].iter().all(apart), "{one:?}");
    }
    badges.len()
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
    let nodes = |columns: usize| -> Vec<_> {
        let mut nodes: Vec<_> = (0..800).map(|id| node(id, id as usize % columns)).collect();
        nodes
            .iter_mut()
            .for_each(|node| node.detail = "끝줄".into());
        nodes
    };
    let ends = |at: u64| (at % 800, (at % 800 + 1 + at / 800) % 800);
    let links: Vec<_> = (0..2_000)
        .map(|at| link(ends(at).0, ends(at).1, &format!("종류{at}"), u32::MAX))
        .collect();
    for (columns, w, h) in [(4, 2560., 1440.), (4, 8192., 8192.), (34, 8192., 8192.)] {
        let mut flow = build(&nodes(columns), &links).unwrap();
        let screen = Rect::new(0., 0., w, h).unwrap();
        assert!(paint_in(&flow, screen).commands().len() < MAX_COMMANDS);
        flow.pick(Some(Pick::Node(Id(250)))).unwrap();
        assert!(paint_in(&flow, screen).commands().len() < MAX_COMMANDS);
    }
    let mut more = nodes(4);
    more.push(node(800, 0));
    assert_eq!(build(&more, &[]), Err(Error::Limit("flow nodes")));
    let mut links = links;
    links.push(link(0, 799, "하나 더", 1));
    assert_eq!(build(&more[..800], &links), Err(Error::Limit("flow links")));
}

#[test]
fn no_wire_is_drawn_over_a_count() {
    let list = paint_in(&sample(), area());
    let commands = || list.commands().iter();
    let line = commands().rposition(|command| matches!(command, Command::Line { .. }));
    let count = |text: &str| text.parse::<u32>().is_ok();
    let count =
        commands().position(|command| matches!(command, Command::Text { text, .. } if count(text)));
    assert!(line.unwrap() < count.unwrap());
}

#[test]
fn a_card_stands_beside_what_it_is_tied_to() {
    let mut nodes = vec![node(1, 0), node(2, 0), node(3, 0)];
    nodes.extend((10..16).map(|id| node(id, 1)));
    nodes.push(node(20, 2));
    let links = [
        link(1, 10, "지시", 1),
        link(2, 13, "지시", 1),
        link(2, 15, "지시", 1),
        link(15, 20, "명령", 1),
    ];
    let flow = build(&nodes, &links).unwrap();
    let list = paint_in(&flow, Rect::new(0.0, 0.0, 900.0, 2_000.0).unwrap());
    let y = |id: u64| {
        let title = format!("칸{id}");
        let mut found = list.commands().iter().filter_map(|command| match command {
            Command::Text { text, origin, .. } if *text == title => Some(origin.y()),
            _ => None,
        });
        found.next().unwrap()
    };
    assert_eq!([y(1), y(20)], [y(10), y(15)]);
    assert!((y(2) - (y(13) + y(15)) / 2.0).abs() <= 1.0);
    assert!(y(3) > y(2) + 76.0);
}

#[test]
fn counts_of_wires_that_share_a_port_or_cross_stand_apart() {
    let nodes: Vec<_> = (0..8).map(|id| node(id, usize::from(id > 0))).collect();
    let mut links = Vec::new();
    for id in 1..5 {
        for (at, kind) in (0..).zip(["지시", "결과", "권한", "답"]) {
            let count = id as u32 * 10 + at;
            links.push(match at {
                0 | 3 => link(0, id, kind, count),
                _ => link(id, 0, kind, count),
            });
        }
    }
    for id in 5..8 {
        links.push(link(0, id, "명령", id as u32 * 10));
        links.push(link(id, 0, "결과", id as u32 * 10 + 1));
    }
    let flow = build(&nodes, &links).unwrap();
    let list = paint_in(&flow, Rect::new(0.0, 0.0, 600.0, 2_000.0).unwrap());
    assert_eq!(counts_apart(&list), links.len());
}

#[test]
fn a_count_with_no_room_is_left_to_the_matrix() {
    let nodes: Vec<_> = (0..64).map(|id| node(id, id as usize / 32)).collect();
    let pairs = (0..32).flat_map(|from| (32..64).map(move |to| (from, to)));
    let links: Vec<_> = pairs
        .map(|(from, to)| link(from, to, "지시", 12_345))
        .collect();
    let mut flow = build(&nodes, &links).unwrap();
    let area = Rect::new(0.0, 0.0, 600.0, 8_000.0).unwrap();
    let shown = counts_apart(&paint_in(&flow, area));
    assert!((100..links.len()).contains(&shown), "{shown}");
    flow.pick(Some(Pick::Node(Id(3)))).unwrap();
    assert_eq!(counts_apart(&paint_in(&flow, area)), 32);
}

#[test]
fn a_card_tied_twice_pulls_no_harder() {
    let mut nodes: Vec<_> = (0..6).map(|id| node(id, 0)).collect();
    nodes.push(node(9, 1));
    let links = [
        link(1, 9, "지시", 1),
        link(9, 1, "결과", 1),
        link(4, 9, "지시", 1),
    ];
    let flow = build(&nodes, &links).unwrap();
    let list = paint_in(&flow, area());
    let middle = |id: u64| {
        let title = card(&flow, id);
        let mut whole = list.commands().iter().filter_map(|command| match command {
            Command::Fill { rect, .. } if rect.w() == 168.0 && rect.contains(title) => Some(*rect),
            _ => None,
        });
        let whole = whole.next().unwrap();
        whole.y() + whole.h() / 2.0
    };
    assert!((middle(9) - (middle(1) + middle(4)) / 2.0).abs() <= 1.0);
}

#[test]
fn a_failure_is_written_and_not_only_coloured() {
    let nodes = [node(1, 0), node(2, 1)];
    let shown = |tone: Role, last: usize| {
        let run = FlowLink {
            tone,
            last,
            ..link(1, 2, "명령", 2)
        };
        build(&nodes, &[run, link(1, 2, "지시", 1)]).unwrap()
    };
    assert_eq!(spots(&shown(Role::Danger, 1), "3 명령·지시 실패").len(), 1);
    assert_eq!(spots(&shown(Role::Warning, 1), "3 명령·지시").len(), 1);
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
fn no_bar_lies_over_a_count_whose_cell_is_whole() {
    for kind in ["지시", "abcdef"] {
        let nodes: Vec<_> = (0..20).map(|id| node(id, id as usize % 4)).collect();
        let pairs = (0..400).filter(|at| at / 20 != at % 20);
        let links: Vec<_> = pairs.map(|at| link(at / 20, at % 20, kind, 888)).collect();
        let mut flow = build(&nodes, &links).unwrap();
        let view = Rect::new(228., 424., 764., 318.).unwrap();
        let mut seen = 0;
        let mut partial = 0;
        for step in 0..200 {
            let list = paint_in(&flow, area());
            let outside = |command: &&Command| **command != Command::PushClip(view);
            let table: Vec<_> = list.commands().iter().skip_while(outside).collect();
            let bars = table.iter().filter_map(|command| match command {
                Command::Fill { rect, .. } if rect.w().min(rect.h()) == 4. => Some(*rect),
                _ => None,
            });
            let bars: Vec<_> = bars.collect();
            assert_eq!(bars.len(), 2, "{step}");
            let mut depth = 0;
            for pair in table.windows(2) {
                match pair[0] {
                    Command::PushClip(_) => depth += 1,
                    Command::PopClip => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                let [Command::PushClip(cell), Command::Text { origin, text, .. }] = pair else {
                    continue;
                };
                if cell.x() < view.x()
                    || cell.y() < view.y()
                    || cell.right() > view.right()
                    || cell.bottom() > view.bottom()
                {
                    partial += 1;
                    assert_eq!(depth, 2);
                    assert!(
                        bars.iter()
                            .all(|bar| view.right() <= bar.x() || view.bottom() <= bar.y())
                    );
                    continue;
                }
                if (cell.w(), cell.h()) == (82., 22.) {
                    seen += 1;
                    let right = origin.x() + 8. * text.chars().count() as f64;
                    let clear = |bar: &Rect| right <= bar.x() || origin.y() <= bar.y();
                    assert!(bars.iter().all(clear), "{step} {text} {origin:?} {bars:?}");
                }
            }
            wheel(&mut flow, (600., 600.), -5., -1.);
        }
        assert!(seen > 10_000 && partial > 0, "{seen} {partial}");
    }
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
fn a_cell_takes_the_colour_of_its_last_exchange() {
    let theme = Theme::new(Mode::Light);
    for (last, shown) in [([1, 2], Role::Danger), ([2, 1], Role::Warning)] {
        let kinds = [
            ("지시", last[0], Role::Warning),
            ("답", last[1], Role::Danger),
        ];
        let links = kinds.map(|(kind, last, tone)| FlowLink {
            tone,
            last,
            ..link(1, 2, kind, 1)
        });
        let flow = build(&[node(1, 0), node(2, 1)], &links).unwrap();
        let table = spots(&flow, "구석")[0].y();
        for role in [Role::Warning, Role::Danger] {
            let is_dot = |command: &&Command| {
                matches!(command, Command::Fill { rect, color, .. }
                    if *color == theme.color(role) && rect.y() > table)
            };
            let dots = paint_in(&flow, area())
                .commands()
                .iter()
                .filter(is_dot)
                .count();
            assert_eq!(dots, usize::from(role == shown), "{role:?}");
        }
    }
}

#[test]
fn a_tall_graph_opens_at_its_top_with_the_first_card_whole() {
    let opened = |count: u64| {
        let nodes: Vec<_> = (1..=count)
            .map(|id| node(id, usize::from(id > 1)))
            .collect();
        let links: Vec<_> = (2..=count).map(|id| link(1, id, "지시", 1)).collect();
        let flow = build(&nodes, &links).unwrap();
        let canvas = spots(&flow, "구석")[0].y() - 16.;
        let first = card(&flow, 1).y() - 18.;
        (card(&flow, 2).y() - 18. - AREA.1, canvas - first - 76.)
    };
    let (top, below) = opened(8);
    assert_eq!(top, 16.);
    assert!(below >= 16., "{below}");
    assert_eq!(opened(13).1, 16.);
}

#[test]
fn a_narrow_screen_opens_with_the_first_card_whole() {
    let flow = build(&[node(1, 0), node(2, 1)], &[]).unwrap();
    for (room, left) in [(200., 16.), (199., 16.), (180., 6.), (168., 0.), (100., 0.)] {
        let list = paint_in(&flow, Rect::new(0., 0., room, 400.).unwrap());
        let mut cards = list.commands().iter().filter_map(|command| match command {
            Command::Fill { rect, .. } if rect.w() == 168. => Some(rect.x()),
            _ => None,
        });
        assert_eq!(cards.next(), Some(left), "{room}");
    }
}

#[test]
fn a_card_far_down_still_moves_one_step() {
    let nodes = |columns: usize, taller: usize| -> Vec<_> {
        let column = |id: u64| id as usize * columns / 800;
        let mut nodes: Vec<_> = (0..800).map(|id| node(id, column(id))).collect();
        nodes[taller].detail = "끝줄".into();
        nodes
    };
    let moves = |mut flow: Flow| {
        flow.pick(Some(Pick::Node(Id(799)))).unwrap();
        let gap = |flow: &Flow| moved(card(flow, 798), card(flow, 799)).1;
        let before = gap(&flow);
        press(&mut flow, Down, Modifiers::OPTION);
        assert_eq!(gap(&flow), before + 8.);
    };
    moves(build(&nodes(1, 0), &[]).unwrap());
    let turns = [
        (1, link(399, 400, "지시", 1)),
        (401, link(799, 0, "지시", 1)),
    ];
    let mut flow = sample();
    for (taller, link) in turns.iter().cycle().take(99) {
        let links = std::slice::from_ref(link);
        flow.update(&nodes(2, *taller), links).unwrap();
    }
    moves(flow);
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
    let more = [links(), vec![link(1, 5, "지시", 1)]].concat();
    flow.update(&nodes, &more).unwrap();
    assert_eq!([1, 2, 3, 4].map(|id| card(&flow, id)), before);
    assert_eq!(flow.picked(), Some(Pick::Node(Id(3))));
    let fresh = card(&flow, 5);
    assert_eq!(fresh.x(), before[1].x());
    assert!(before.iter().all(|at| *at != fresh));
    let mut retied = flow.clone();
    retied.update(&nodes, &[link(1, 5, "지시", 1)]).unwrap();
    assert_eq!(card(&retied, 3), before[2]);
    assert_eq!(retied.picked(), Some(Pick::Node(Id(3))));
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

#[test]
fn a_press_on_a_bar_picks_no_cell() {
    let nodes: Vec<_> = (0..20).map(|id| node(id, id as usize % 4)).collect();
    let pairs = (0..400).filter(|at| at / 20 != at % 20);
    let links: Vec<_> = pairs.map(|at| link(at / 20, at % 20, "지시", 1)).collect();
    let mut flow = build(&nodes, &links).unwrap();
    let view = Rect::new(228., 424., 764., 318.).unwrap();
    let (right, bottom) = (view.right(), view.bottom());
    for (x, y, picks) in [
        (right - 4., view.y() + 12., true),
        (right + 4., view.y() + 12., false),
        (view.x() + 12., bottom + 4., false),
        (right + 4., view.y() - 12., false),
        (view.x() - 12., bottom + 4., false),
    ] {
        press(&mut flow, NamedKey::Escape, Modifiers::NONE);
        click(&mut flow, Point::new(x, y).unwrap());
        assert_eq!(flow.picked().is_some(), picks, "{x} {y}");
    }
}

#[test]
fn either_bar_can_make_the_other_necessary() {
    let flow = sample();
    for (width, height, count) in [
        (548., 288., 0),
        (547., 288., 2),
        (548., 286., 2),
        (560., 286., 1),
    ] {
        let area = Rect::new(0., 0., width, height).unwrap();
        let list = paint_in(&flow, area);
        let bars = list.commands().iter().filter(|command| matches!(command,Command::Fill {rect,..} if rect.y() >= height/2. && rect.w().min(rect.h()) == 4.));
        assert_eq!(bars.count(), count, "{width} {height}");
    }
}
