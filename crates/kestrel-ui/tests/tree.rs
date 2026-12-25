#![cfg(test)]

use kestrel_base::rng::Rng;
use kestrel_ui::{
    Action::{self, *},
    Builder, Command, DisplayList, Error, Event, Fixed, Id,
    Key::{self, Char, Named},
    KeyEvent, KeyState, Mode, Modifiers,
    NamedKey::{Down, Enter, Left, Right, Up},
    Point, PointerButton, PointerEvent, PointerKind, Rect, Role, Row, ScrollPhase, ScrollUnit,
    Size, Theme, Tree, WheelEvent, Widget,
};

fn area(h: f64) -> Rect {
    Rect::new(10., 0., 200., h).unwrap()
}
fn row(id: u64, depth: usize) -> Row {
    let title = format!("행 {id}");
    let enabled = true;
    Row {
        id: Id(id),
        depth,
        title,
        detail: String::new(),
        enabled,
    }
}
fn disabled(id: u64, depth: usize) -> Row {
    Row {
        enabled: false,
        ..row(id, depth)
    }
}
fn sample() -> Tree {
    let rows = [
        row(1, 0),
        disabled(2, 1),
        row(3, 1),
        row(4, 2),
        disabled(5, 0),
        row(6, 0),
    ];
    Tree::new(&rows).unwrap()
}
fn send(tree: &mut Tree, event: &Event) -> Option<Action> {
    tree.event(event, area(280.), &Fixed).unwrap()
}
fn press(tree: &mut Tree, key: Key) -> Option<Action> {
    let event = KeyEvent::new(key, KeyState::Down, false, Modifiers::NONE).unwrap();
    send(tree, &Event::Key(event))
}
fn mouse(tree: &mut Tree, kind: PointerKind, x: f64, row: usize) -> Option<Action> {
    let button = (kind != PointerKind::Cancel).then_some(PointerButton::Left);
    let at = Point::new(x, row as f64 * 28. + 27.9).unwrap();
    let clicks = u32::from(kind == PointerKind::Down);
    send(
        tree,
        &Event::Pointer(PointerEvent::new(kind, at, button, clicks).unwrap()),
    )
}
fn paint(tree: &Tree, h: f64) -> DisplayList {
    let mut out = Builder::new(Size::new(220., 300.).unwrap()).unwrap();
    tree.paint(area(h), &Theme::new(Mode::Light), &Fixed, &mut out)
        .unwrap();
    out.finish().unwrap()
}
fn titles(tree: &Tree, h: f64) -> Vec<String> {
    let texts = |c: &Command| match c {
        Command::Text { text, .. } => Some(text.replace("행 ", "")),
        _ => None,
    };
    paint(tree, h).commands().iter().filter_map(texts).collect()
}

#[test]
fn malformed_rows_are_refused() {
    let depth = Err(Error::Invalid("tree depth"));
    assert_eq!(Tree::new(&[row(1, 1)]), depth);
    assert_eq!(Tree::new(&[row(1, 0), row(2, 2)]), depth);
    let twice = Tree::new(&[row(1, 0), row(1, 0)]);
    assert_eq!(twice, Err(Error::Invalid("duplicate tree id")));
    let mut deep: Vec<_> = (0..64).map(|d| row(d, d as usize)).collect();
    assert_eq!(titles(&Tree::new(&deep).unwrap(), 28.), ["0"]);
    deep.push(row(64, 64));
    assert_eq!(Tree::new(&deep), Err(Error::Limit("tree depth")));
}

#[test]
fn row_and_title_limits_are_exact() {
    let mut many: Vec<_> = (0..100_000).map(|id| row(id, 0)).collect();
    assert!(Tree::new(&many).is_ok());
    many.push(row(100_000, 0));
    assert_eq!(Tree::new(&many), Err(Error::Limit("tree rows")));
    let title = "a".repeat(65_536);
    let mut heavy: Vec<_> = (0..64)
        .map(|id| Row {
            title: title.clone(),
            ..row(id, 0)
        })
        .collect();
    assert!(Tree::new(&heavy).is_ok());
    heavy.push(Row {
        title: "a".to_owned(),
        ..row(64, 0)
    });
    assert_eq!(Tree::new(&heavy), Err(Error::Limit("tree titles")));
}

#[test]
fn a_list_without_enabled_rows_has_no_selection() {
    for rows in [vec![], vec![disabled(1, 0), disabled(2, 1)]] {
        let mut tree = Tree::new(&rows).unwrap();
        for key in [
            Named(Up),
            Named(Down),
            Named(Left),
            Named(Right),
            Named(Enter),
        ] {
            assert_eq!(press(&mut tree, key), None);
        }
        assert_eq!(mouse(&mut tree, PointerKind::Down, 60., 0), None);
        assert_eq!(tree.selected(), None);
    }
}

#[test]
fn up_and_down_visit_shown_enabled_rows_and_stop_at_the_ends() {
    let mut tree = sample();
    assert_eq!(tree.selected(), Some(Id(1)));
    assert_eq!(press(&mut tree, Named(Up)), None);
    for id in [3, 4, 6] {
        assert_eq!(press(&mut tree, Named(Down)), Some(Select(Id(id))));
    }
    assert_eq!(press(&mut tree, Named(Down)), None);
    tree.toggle(Id(3)).unwrap();
    for id in [3, 1] {
        assert_eq!(press(&mut tree, Named(Up)), Some(Select(Id(id))));
    }
    assert_eq!(tree.selected(), Some(Id(1)));
}

#[test]
fn left_and_right_fold_and_walk_the_tree() {
    let mut tree = sample();
    assert_eq!(press(&mut tree, Named(Left)), Some(Expand(Id(1), false)));
    assert_eq!(titles(&tree, 280.), ["1", "5", "6"]);
    assert_eq!(press(&mut tree, Named(Left)), None);
    assert_eq!(press(&mut tree, Named(Right)), Some(Expand(Id(1), true)));
    assert_eq!(press(&mut tree, Named(Right)), Some(Select(Id(3))));
    assert_eq!(press(&mut tree, Named(Right)), Some(Select(Id(4))));
    assert_eq!(press(&mut tree, Named(Right)), None);
    assert_eq!(press(&mut tree, Named(Left)), Some(Select(Id(3))));
    assert_eq!(press(&mut tree, Named(Left)), Some(Expand(Id(3), false)));
    assert_eq!(press(&mut tree, Named(Left)), Some(Select(Id(1))));
    let rows = [row(1, 0), disabled(2, 1), row(3, 2), row(4, 0)];
    let mut tree = Tree::new(&rows).unwrap();
    press(&mut tree, Named(Down));
    assert_eq!(press(&mut tree, Named(Left)), Some(Select(Id(1))));
}

#[test]
fn left_skips_siblings_and_right_stays_inside_the_subtree() {
    let rows = [row(1, 0), row(2, 1), row(3, 1), disabled(4, 2), row(5, 0)];
    let mut tree = Tree::new(&rows).unwrap();
    press(&mut tree, Named(Down));
    press(&mut tree, Named(Down));
    assert_eq!(press(&mut tree, Named(Right)), None);
    assert_eq!(tree.selected(), Some(Id(3)));
    press(&mut tree, Named(Left));
    assert_eq!(press(&mut tree, Named(Left)), Some(Select(Id(1))));
}

#[test]
fn folding_a_selected_descendant_selects_the_folded_row() {
    let mut tree = sample();
    for key in [Down, Down] {
        press(&mut tree, Named(key));
    }
    assert_eq!(tree.selected(), Some(Id(4)));
    tree.toggle(Id(3)).unwrap();
    assert_eq!(tree.selected(), Some(Id(3)));
    tree.toggle(Id(1)).unwrap();
    assert_eq!(tree.selected(), Some(Id(1)));
    tree.toggle(Id(1)).unwrap();
    assert_eq!(titles(&tree, 280.), ["1", "2", "3", "5", "6"]);
    assert_eq!(tree.selected(), Some(Id(1)));
    press(&mut tree, Named(Down));
    press(&mut tree, Named(Down));
    tree.toggle(Id(1)).unwrap();
    assert_eq!(tree.selected(), Some(Id(6)));
}

#[test]
fn only_enabled_rows_with_children_can_be_folded() {
    let mut tree = Tree::new(&[row(1, 0), disabled(2, 0), row(3, 1)]).unwrap();
    let before = tree.clone();
    for id in [1, 2, 3, 9] {
        assert_eq!(tree.toggle(Id(id)), Err(Error::Invalid("tree row")));
    }
    assert_eq!(tree, before);
}

#[test]
fn enter_and_space_activate_the_selected_row_once() {
    let mut tree = sample();
    for key in [Named(Enter), Char(' ')] {
        assert_eq!(press(&mut tree, key), Some(Activate(Id(1))));
        for (state, repeat, modifiers) in [
            (KeyState::Down, true, Modifiers::NONE),
            (KeyState::Down, false, Modifiers::SHIFT),
            (KeyState::Up, false, Modifiers::NONE),
        ] {
            let event = KeyEvent::new(key, state, repeat, modifiers).unwrap();
            assert_eq!(send(&mut tree, &Event::Key(event)), None);
        }
    }
}

#[test]
fn a_click_selects_on_press_and_activates_on_release() {
    use PointerKind::{Cancel, Down, Up};
    let mut tree = sample();
    assert_eq!(mouse(&mut tree, Down, 100., 3), Some(Select(Id(4))));
    assert_eq!(mouse(&mut tree, Up, 100., 3), Some(Activate(Id(4))));
    assert_eq!(mouse(&mut tree, Up, 100., 3), None);
    assert_eq!(mouse(&mut tree, Down, 100., 3), None);
    assert_eq!(mouse(&mut tree, Up, 100., 2), None);
    for (row, x) in [(4, 100.), (6, 100.), (0, 9.)] {
        assert_eq!(mouse(&mut tree, Down, x, row), None);
        assert_eq!(mouse(&mut tree, Up, x, row), None);
    }
    for end in [None, Some(Event::Focus(false))] {
        mouse(&mut tree, Down, 100., 3);
        match end {
            Some(event) => assert_eq!(send(&mut tree, &event), None),
            None => assert_eq!(mouse(&mut tree, Cancel, 100., 3), None),
        }
        assert_eq!(mouse(&mut tree, Up, 100., 3), None);
    }
    assert_eq!(tree.selected(), Some(Id(4)));
}

#[test]
fn the_chevron_folds_without_selecting() {
    use PointerKind::{Down, Up};
    let mut tree = sample();
    for (x, folds) in [(25.9, false), (26., true), (45.9, true), (46., false)] {
        let mut tree = tree.clone();
        let expected = if folds {
            Expand(Id(3), false)
        } else {
            Select(Id(3))
        };
        assert_eq!(mouse(&mut tree, Down, x, 2), Some(expected), "{x}");
        assert_eq!(mouse(&mut tree, Up, x, 2).is_some(), !folds);
        assert_eq!(tree.selected(), Some(Id(if folds { 1 } else { 3 })));
    }
    assert_eq!(mouse(&mut tree, Down, 15., 0), Some(Expand(Id(1), false)));
    assert_eq!(mouse(&mut tree, Down, 15., 0), Some(Expand(Id(1), true)));
}

#[test]
fn updating_rows_keeps_folds_the_selection_a_press_and_the_scroll() {
    let next = [
        row(7, 0),
        row(8, 1),
        row(1, 0),
        row(3, 1),
        row(4, 2),
        row(6, 0),
        row(9, 1),
    ];
    for (fresh, shown) in [(false, "7136"), (true, "781369")] {
        let mut tree = sample();
        tree.toggle(Id(3)).unwrap();
        mouse(&mut tree, PointerKind::Down, 100., 4);
        assert_eq!(tree.selected(), Some(Id(6)));
        tree.update(&next, |_| fresh).unwrap();
        assert_eq!(titles(&tree, 280.).concat(), shown);
        assert_eq!(tree.selected(), Some(Id(6)));
        let place = shown.find('6').unwrap();
        let up = mouse(&mut tree, PointerKind::Up, 100., place);
        assert_eq!(up, Some(Activate(Id(6))));
        tree.update(&[disabled(6, 0), row(1, 0)], |_| fresh)
            .unwrap();
        assert_eq!(tree.selected(), Some(Id(1)));
    }
    let rows: Vec<_> = (0..40).map(|id| row(id, 0)).collect();
    let mut tree = Tree::new(&rows).unwrap();
    tree.show(Id(30)).unwrap();
    press(&mut tree, Named(Up));
    let before = titles(&tree, 280.);
    assert!(!before.contains(&"0".to_owned()));
    tree.update(&rows, |_| true).unwrap();
    assert_eq!(titles(&tree, 280.), before);
}

#[test]
fn only_shown_rows_are_drawn_and_the_selection_scrolls_into_view() {
    let rows: Vec<_> = (0..10_000).map(|id| row(id, 0)).collect();
    let mut tree = Tree::new(&rows).unwrap();
    assert_eq!(titles(&tree, 56.), ["0", "1"]);
    let mut go = |key, times| {
        for _ in 0..times {
            let down = KeyEvent::new(Named(key), KeyState::Down, true, Modifiers::NONE).unwrap();
            tree.event(&Event::Key(down), area(70.), &Fixed).unwrap();
        }
        titles(&tree, 70.)
    };
    assert_eq!(go(Down, 1), ["0", "1", "2"]);
    assert_eq!(go(Down, 1), ["0", "1", "2"]);
    assert_eq!(go(Down, 97), ["97", "98", "99"]);
    assert_eq!(go(Up, 1), ["97", "98", "99"]);
    assert_eq!(go(Up, 1), ["97", "98", "99"]);
    assert_eq!(go(Up, 1), ["96", "97", "98"]);
    let at = Point::new(20., 5.).unwrap();
    let lines = |dy| {
        let (unit, none) = (ScrollUnit::Lines, ScrollPhase::None);
        Event::Wheel(WheelEvent::new(at, 0., dy, unit, none, none).unwrap())
    };
    assert_eq!(tree.event(&lines(-4.), area(56.), &Fixed), Ok(None));
    assert_eq!(titles(&tree, 56.), ["100", "101"]);
    tree.event(&lines(-20_000.), area(56.), &Fixed).unwrap();
    assert_eq!(titles(&tree, 56.), ["9998", "9999"]);
    assert_eq!(titles(&tree, 84.), ["9997", "9998", "9999"]);
    assert_eq!(tree.selected(), Some(Id(96)));
}

#[test]
fn rows_are_drawn_with_indent_chevron_and_state() {
    let mut tree = sample();
    tree.toggle(Id(3)).unwrap();
    let head = "display 1 220.000 300.000\nclip 10.000 0.000 200.000 84.000\n";
    let plain = "fill 10.000 0.000 192.000 28.000 6.000 #DBEAFEFF\n";
    let ring = "fill 10.000 0.000 192.000 28.000 6.000 #0F4A96FF\n\
                fill 12.000 2.000 188.000 24.000 4.000 #DBEAFEFF\n";
    let rows = "line 16.000 12.000 20.000 16.000 1.500 #0B0B0BFF\n\
                line 20.000 16.000 24.000 12.000 1.500 #0B0B0BFF\n\
                clip 30.000 0.000 164.000 28.000\n\
                text 30.000 18.000 system 13.000 #0B0B0BFF \"행 1\"\n\
                pop\n\
                clip 46.000 28.000 148.000 28.000\n\
                text 46.000 46.000 system 13.000 #474747FF \"행 2\"\n\
                pop\n\
                line 34.000 66.000 38.000 70.000 1.500 #0B0B0BFF\n\
                line 38.000 70.000 34.000 74.000 1.500 #0B0B0BFF\n\
                clip 46.000 56.000 148.000 28.000\n\
                text 46.000 74.000 system 13.000 #0B0B0BFF \"행 3\"\n\
                pop\n\
                fill 204.000 2.000 4.000 48.000 2.000 #474747C0\n\
                pop\n";
    let shown = |tree: &Tree| paint(tree, 84.).snapshot();
    assert_eq!(shown(&tree), [head, plain, rows].concat());
    send(&mut tree, &Event::Focus(true));
    assert_eq!(shown(&tree), [head, ring, rows].concat());
    send(&mut tree, &Event::Focus(false));
    assert_eq!(shown(&tree), [head, plain, rows].concat());
}

#[test]
fn a_detail_keeps_its_place_on_the_right_whatever_the_title() {
    let rows = [(1, "⌘K"), (2, "회의"), (3, &*"가".repeat(200)), (4, "")];
    let rows = rows.map(|(id, detail)| Row {
        title: "나".repeat(200),
        detail: detail.to_owned(),
        ..row(id, 0)
    });
    let list = paint(&Tree::new(&rows).unwrap(), 280.);
    let theme = Theme::new(Mode::Light);
    let (text, muted) = (theme.color(Role::Text), theme.color(Role::Muted));
    let mut clip = area(0.);
    let mut seen = vec![];
    for command in list.commands() {
        match command {
            Command::PushClip(area) => clip = *area,
            Command::Text { color, .. } => seen.push((clip.x(), clip.right(), *color)),
            _ => {}
        }
    }
    let expected = [
        (186., 202., text),
        (30., 178., text),
        (186., 202., muted),
        (30., 178., text),
        (102., 202., muted),
        (30., 94., text),
        (30., 202., text),
    ];
    assert_eq!(seen, expected);
}

#[test]
fn rows_end_before_the_bar_when_the_list_overflows() {
    let rows = [1, 2, 3].map(|id| Row {
        title: "나".repeat(200),
        detail: "⌘K".to_owned(),
        ..row(id, 0)
    });
    let tree = Tree::new(&rows).unwrap();
    let rights = |h| -> Vec<f64> {
        let right = |command: &Command| match command {
            Command::Fill { rect, .. } | Command::PushClip(rect) => Some(rect.right()),
            _ => None,
        };
        let list = paint(&tree, h);
        list.commands().iter().filter_map(right).collect()
    };
    let whole = [210., 210., 202., 178., 202., 178., 202., 178.];
    assert_eq!(rights(84.), whole);
    let beside = [210., 202., 194., 170., 194., 170., 208.];
    assert_eq!(rights(56.), beside);
}

#[test]
fn deep_rows_keep_their_titles_inside() {
    let rows: Vec<_> = (0..64).map(|d| row(d, d as usize)).collect();
    let list = paint(&Tree::new(&rows).unwrap(), 280.);
    for command in list.commands() {
        if let Command::Text { origin, .. } = command {
            assert!(origin.x() <= 130., "{origin:?}");
        }
    }
}

#[test]
fn random_folding_agrees_with_checking_every_ancestor() {
    let mut rng = Rng::from_seed(20);
    for _ in 0..300 {
        let mut rows: Vec<Row> = vec![];
        for id in 0..rng.below(10) {
            let deepest = rows.last().map_or(0, |above| above.depth as u64 + 1);
            let enabled = rng.below(4) > 0;
            rows.push(Row {
                enabled,
                ..row(id, rng.below(deepest + 1) as usize)
            });
        }
        let mut tree = Tree::new(&rows).unwrap();
        let mut closed = vec![false; rows.len()];
        for _ in 0..20 {
            let id = rng.below(11);
            if tree.toggle(Id(id)).is_ok() {
                closed[id as usize] = !closed[id as usize];
            }
            let key = rng.pick(&[Up, Down, Left, Right]).copied().unwrap();
            if let Some(Expand(id, open)) = press(&mut tree, Named(key)) {
                closed[id.0 as usize] = !open;
            }
            let shown: Vec<_> = (0..rows.len())
                .filter(|&at| {
                    let mut depth = rows[at].depth;
                    (0..at).rev().all(|above| {
                        let outer = rows[above].depth < depth;
                        depth = depth.min(rows[above].depth);
                        !outer || !closed[above]
                    })
                })
                .map(|at| at.to_string())
                .collect();
            assert_eq!(titles(&tree, 280.), shown);
            match tree.selected() {
                Some(id) => {
                    assert!(rows[id.0 as usize].enabled);
                    assert!(shown.contains(&id.0.to_string()));
                }
                None => assert!(rows.iter().all(|row| !row.enabled)),
            }
        }
    }
}
