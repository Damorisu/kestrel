#![cfg(test)]

use kestrel_base::rng::Rng;
use kestrel_ui::{
    Capture, Error, Event, Id, Modifiers, Point,
    PointerButton::{self, *},
    PointerEvent,
    PointerKind::{self, *},
    Rect, ScrollPhase, ScrollUnit, Target, Targets, WheelEvent,
};

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(x, y, w, h).unwrap()
}
fn at(x: f64) -> Point {
    Point::new(x, 5.).unwrap()
}
fn target(id: u64, x: f64, w: f64) -> Target {
    Target {
        id: Id(id),
        area: rect(x, 0., w, 10.),
        clip: rect(0., 0., 100., 10.),
        enabled: true,
        focusable: true,
    }
}
fn targets(items: &[Target]) -> Targets {
    Targets::new(items).unwrap()
}
fn pointer(kind: PointerKind, x: f64, button: Option<PointerButton>) -> Event {
    let clicks = u32::from(kind == Down);
    Event::Pointer(PointerEvent::new(kind, at(x), button, clicks).unwrap())
}
fn pair() -> Targets {
    targets(&[target(1, 0., 20.), target(2, 20., 20.)])
}

#[test]
fn the_topmost_enabled_target_inside_its_clip_is_hit() {
    let mut top = target(2, 10., 20.);
    let below = target(1, 0., 30.);
    let hit = |top: Target, x| targets(&[below, top]).hit(at(x));
    assert_eq!(hit(top, 10.), Some(Id(2)));
    assert_eq!(hit(top, 9.9), Some(Id(1)));
    assert_eq!(hit(top, 30.), None);
    top.clip = rect(20., 0., 80., 10.);
    assert_eq!(hit(top, 19.), Some(Id(1)));
    assert_eq!(hit(top, 20.), Some(Id(2)));
    top.enabled = false;
    assert_eq!(hit(top, 20.), Some(Id(1)));
}

#[test]
fn an_empty_list_has_nothing_to_hit_or_focus() {
    let empty = targets(&[]);
    assert_eq!(empty.hit(at(0.)), None);
    for reverse in [false, true] {
        assert_eq!(empty.step(None, reverse), None);
        assert_eq!(empty.step(Some(Id(1)), reverse), None);
    }
}

#[test]
fn focus_wraps_both_ways_and_skips_closed_targets() {
    let mut items: Vec<_> = (1..=6).map(|id| target(id, 0., 10.)).collect();
    items[1].enabled = false;
    items[3].focusable = false;
    items[4].area = rect(0., 0., 0., 10.);
    items[5].clip = rect(50., 0., 0., 0.);
    let targets = targets(&items);
    for (from, next, previous) in [
        (None, 1, 6),
        (Some(1), 3, 6),
        (Some(3), 6, 1),
        (Some(6), 1, 3),
        (Some(2), 3, 1),
        (Some(4), 6, 3),
        (Some(99), 1, 6),
    ] {
        let from = from.map(Id);
        assert_eq!(targets.step(from, false), Some(Id(next)), "{from:?}");
        assert_eq!(targets.step(from, true), Some(Id(previous)), "{from:?}");
    }
}

#[test]
fn a_single_open_target_keeps_the_focus() {
    let mut flat = target(2, 0., 10.);
    flat.area = rect(0., 0., 10., 0.);
    let targets = targets(&[target(1, 0., 10.), flat]);
    for reverse in [false, true] {
        assert_eq!(targets.step(Some(Id(1)), reverse), Some(Id(1)));
        assert_eq!(targets.step(Some(Id(2)), reverse), Some(Id(1)));
    }
}

#[test]
fn ids_are_unique_and_the_count_is_bounded() {
    let twice = [target(1, 0., 10.), target(1, 10., 10.)];
    let duplicate = Err(Error::Invalid("duplicate target id"));
    assert_eq!(Targets::new(&twice), duplicate);
    let mut many: Vec<_> = (0..100_000).map(|id| target(id, 0., 10.)).collect();
    assert_eq!(targets(&many).hit(at(0.)), Some(Id(99_999)));
    many.push(target(100_000, 0., 10.));
    assert_eq!(Targets::new(&many), Err(Error::Limit("targets")));
}

#[test]
fn a_press_owns_the_pointer_until_released_outside() {
    let (targets, mut capture) = (pair(), Capture::default());
    let mut route = |event| capture.route(&targets, &event);
    assert_eq!(route(pointer(Move, 25., None)), Some(Id(2)));
    assert_eq!(route(pointer(Down, 5., Some(Left))), Some(Id(1)));
    assert_eq!(route(pointer(Drag, 25., Some(Left))), Some(Id(1)));
    assert_eq!(route(pointer(Move, 25., None)), Some(Id(1)));
    assert_eq!(route(pointer(Up, 95., Some(Left))), Some(Id(1)));
    assert_eq!(route(pointer(Up, 5., Some(Left))), None);
    assert_eq!(route(pointer(Move, 25., None)), Some(Id(2)));
}

#[test]
fn cancel_and_focus_loss_reach_the_owner_and_release_it() {
    for end in [pointer(Cancel, 95., None), Event::Focus(false)] {
        let (targets, mut capture) = (pair(), Capture::default());
        capture.route(&targets, &pointer(Down, 5., Some(Left)));
        assert_eq!(capture.route(&targets, &Event::Focus(true)), None);
        assert_eq!(capture.route(&targets, &end), Some(Id(1)));
        assert_eq!(capture, Capture::default());
        assert_eq!(capture.route(&targets, &end), None);
    }
}

#[test]
fn another_button_neither_moves_nor_releases_the_owner() {
    let (targets, mut capture) = (pair(), Capture::default());
    let mut route = |event| capture.route(&targets, &event);
    route(pointer(Down, 5., Some(Left)));
    assert_eq!(route(pointer(Down, 25., Some(Right))), Some(Id(1)));
    assert_eq!(route(pointer(Up, 25., Some(Right))), Some(Id(1)));
    assert_eq!(route(pointer(Drag, 25., Some(Left))), Some(Id(1)));
    assert_eq!(route(pointer(Down, 25., Some(Left))), Some(Id(2)));
}

#[test]
fn a_press_on_nothing_and_a_removed_owner_receive_no_drag() {
    let (targets, mut capture) = (pair(), Capture::default());
    assert_eq!(
        capture.route(&targets, &pointer(Down, 95., Some(Left))),
        None
    );
    assert_eq!(
        capture.route(&targets, &pointer(Drag, 5., Some(Left))),
        None
    );
    capture.route(&targets, &pointer(Down, 5., Some(Left)));
    let rest = self::targets(&[target(2, 0., 40.)]);
    assert_eq!(capture.route(&rest, &pointer(Drag, 5., Some(Left))), None);
    assert_eq!(capture, Capture::default());
}

#[test]
fn the_wheel_follows_the_pointer_and_keys_have_no_target() {
    let (targets, mut capture) = (pair(), Capture::default());
    capture.route(&targets, &pointer(Down, 5., Some(Left)));
    let (none, unit) = (ScrollPhase::None, ScrollUnit::Points);
    let wheel = WheelEvent::new(at(25.), 0., 1., unit, none, none).unwrap();
    assert_eq!(capture.route(&targets, &Event::Wheel(wheel)), Some(Id(2)));
    for event in [Event::Modifiers(Modifiers::NONE), Event::Command(1)] {
        assert_eq!(capture.route(&targets, &event), None);
    }
    let drag = pointer(Drag, 25., Some(Left));
    assert_eq!(capture.route(&targets, &drag), Some(Id(1)));
}

#[test]
fn random_lists_agree_with_a_plain_search() {
    let mut rng = Rng::from_seed(17);
    for _ in 0..2_000 {
        let items: Vec<_> = (0..rng.below(9))
            .map(|id| Target {
                id: Id(id),
                area: rect(rng.below(20) as f64, 0., rng.below(6) as f64, 10.),
                clip: rect(rng.below(10) as f64, 0., rng.below(20) as f64, 10.),
                enabled: rng.below(4) > 0,
                focusable: rng.below(4) > 0,
            })
            .collect();
        let list = targets(&items);
        for x in 0..30 {
            let mut expected = None;
            for t in &items {
                let inside = |r: Rect| r.x() <= f64::from(x) && f64::from(x) < r.x() + r.w();
                if t.enabled && inside(t.area) && inside(t.clip) {
                    expected = Some(t.id);
                }
            }
            assert_eq!(list.hit(at(f64::from(x))), expected);
        }
        let open: Vec<_> = items
            .iter()
            .filter(|t| t.enabled && t.focusable && t.area.w() != 0.)
            .map(|t| t.id)
            .collect();
        for reverse in [false, true] {
            let mut order = open.clone();
            if reverse {
                order.reverse();
            }
            let mut focus = None;
            for expected in order.iter().chain(&order) {
                focus = list.step(focus, reverse);
                assert_eq!(focus, Some(*expected));
            }
            assert_eq!(list.step(focus, reverse), order.first().copied());
        }
    }
}
