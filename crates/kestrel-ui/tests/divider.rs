#![cfg(test)]

use kestrel_ui::{
    Action, Builder, Divider, Error, Event, Fixed, Id, Key, KeyEvent, KeyState, Mode, Modifiers,
    NamedKey::{self, Enter, Left, Right},
    Point, PointerButton, PointerEvent,
    PointerKind::{self, Cancel, Down, Drag, Up},
    Rect, Size, Theme, Widget,
};

fn side() -> Divider {
    Divider::new(Id(4), 240., 180., 360.).unwrap()
}
fn send(d: &mut Divider, event: &Event) -> Option<f64> {
    let area = Rect::new(240., 44., 4., 800.).unwrap();
    d.event(event, area, &Fixed).unwrap().map(|action| {
        let Action::Resize(Id(4), width) = action else {
            unreachable!("{action:?}")
        };
        assert_eq!(width, d.width());
        width
    })
}
fn press(d: &mut Divider, key: NamedKey, repeat: bool) -> Option<f64> {
    let key = KeyEvent::new(Key::Named(key), KeyState::Down, repeat, Modifiers::NONE);
    send(d, &Event::Key(key.unwrap()))
}
fn mouse(d: &mut Divider, kind: PointerKind, x: f64) -> Option<f64> {
    let button = (kind != Cancel).then_some(PointerButton::Left);
    let at = Point::new(x, 100.).unwrap();
    let event = PointerEvent::new(kind, at, button, u32::from(kind == Down)).unwrap();
    send(d, &Event::Pointer(event))
}

#[test]
fn bad_ranges_and_values_are_refused() {
    let nan = f64::NAN;
    for (min, max) in [
        (5., 4.),
        (-1., 4.),
        (nan, 4.),
        (1., nan),
        (0., f64::INFINITY),
    ] {
        let range = Err(Error::Invalid("divider range"));
        assert_eq!(Divider::new(Id(1), 4., min, max), range);
        let mut d = side();
        assert_eq!(d.limit(min, max).map(|_| d), range);
        assert_eq!(d, side());
    }
    for width in [nan, -1., f64::INFINITY] {
        let refused = Divider::new(Id(1), width, 0., 9.);
        assert_eq!(refused, Err(Error::Invalid("divider width")));
        let mut d = side();
        if width != -1. {
            assert_eq!(d.resize(width), Err(Error::Invalid("divider delta")));
        }
        assert_eq!(d, side());
    }
    assert_eq!(Divider::new(Id(1), 4., 4., 4.).unwrap().width(), 4.);
}

#[test]
fn dragging_by_a_step_equals_an_arrow_key() {
    for (d, sign) in [(side(), 1.), (side().before_right_panel(), -1.)] {
        for (key, dx) in [(Right, 8.), (Left, -8.)] {
            let (mut keyed, mut dragged) = (d, d);
            let expected = Some(240. + dx * sign);
            assert_eq!(press(&mut keyed, key, true), expected);
            assert_eq!(mouse(&mut dragged, Down, 241.), None);
            assert_eq!(mouse(&mut dragged, Drag, 241. + dx), expected);
            assert_eq!(mouse(&mut dragged, Up, 241. + dx), None);
            assert_eq!(keyed, dragged);
        }
    }
}

#[test]
fn both_ends_stop_the_divider_and_the_pointer_must_come_back() {
    let mut d = side();
    mouse(&mut d, Down, 100.);
    assert_eq!(mouse(&mut d, Drag, 900.), Some(360.));
    assert_eq!(mouse(&mut d, Drag, 221.), None);
    assert_eq!(mouse(&mut d, Drag, 219.), Some(359.));
    assert_eq!(mouse(&mut d, Drag, -900.), Some(180.));
    assert_eq!(press(&mut d, Left, false), None);
    assert_eq!(d.resize(f64::MAX), Ok(360.));
    assert_eq!(d.limit(180., 500.), Ok(360.));
    assert_eq!(d.resize(-f64::MAX), Ok(180.));
}

#[test]
fn closing_hides_the_panel_and_reopening_restores_it() {
    let mut d = side();
    d.resize(33.).unwrap();
    assert_eq!(press(&mut d, Enter, false), Some(0.));
    assert_eq!(press(&mut d, Enter, true), None);
    assert_eq!(press(&mut d, Right, false), None);
    mouse(&mut d, Down, 0.);
    assert_eq!(mouse(&mut d, Drag, 50.), None);
    assert_eq!(d.resize(50.), Ok(0.));
    assert_eq!(press(&mut d, Enter, false), Some(273.));
    assert_eq!(d.toggle(), 0.);
    assert_eq!(d.limit(180., 200.), Ok(0.));
    assert_eq!(d.toggle(), 200.);
}

#[test]
fn a_kept_width_comes_back_with_its_fold() {
    let mut d = side();
    d.resize(33.).unwrap();
    d.limit(180., 200.).unwrap();
    d.toggle();
    let kept = d.kept();
    assert_eq!(kept, (273., true));
    let mut again = side();
    assert_eq!(again.restore(kept.0, kept.1), Ok(0.));
    assert_eq!(again.toggle(), 273.);
    assert_eq!(again.restore(1e300, false), Ok(360.));
    let before = again;
    for width in [f64::NAN, -1., f64::INFINITY] {
        let refused = Err(Error::Invalid("divider width"));
        assert_eq!(again.restore(width, true), refused);
        assert_eq!(again, before);
    }
}

#[test]
fn a_smaller_window_narrows_the_panel_until_it_grows_again() {
    let mut d = side();
    assert_eq!(d.limit(180., 200.), Ok(200.));
    assert_eq!(d.limit(180., 360.), Ok(240.));
    d.limit(180., 200.).unwrap();
    assert_eq!(press(&mut d, Left, false), Some(192.));
    assert_eq!(d.limit(180., 360.), Ok(192.));
}

#[test]
fn only_a_held_left_button_drags() {
    let mut d = side();
    assert_eq!(mouse(&mut d, Drag, 300.), None);
    for end in [Up, Cancel] {
        mouse(&mut d, Down, 240.);
        assert_eq!(mouse(&mut d, end, 240.), None);
        assert_eq!(mouse(&mut d, Drag, 300.), None);
    }
    mouse(&mut d, Down, 240.);
    send(&mut d, &Event::Focus(false));
    assert_eq!(mouse(&mut d, Drag, 300.), None);
    let at = Point::new(240., 100.).unwrap();
    let right = PointerEvent::new(Down, at, Some(PointerButton::Right), 1).unwrap();
    send(&mut d, &Event::Pointer(right));
    assert_eq!(mouse(&mut d, Drag, 300.), None);
    for (state, modifiers) in [
        (KeyState::Down, Modifiers::COMMAND),
        (KeyState::Up, Modifiers::NONE),
    ] {
        let key = KeyEvent::new(Key::Named(Right), state, false, modifiers).unwrap();
        assert_eq!(send(&mut d, &Event::Key(key)), None);
    }
    assert_eq!(d, side());
}

#[test]
fn the_bar_shows_focus_and_dragging() {
    let shown = |d: &Divider| {
        let mut out = Builder::new(Size::new(500., 900.).unwrap()).unwrap();
        let area = Rect::new(240., 44., 4., 800.).unwrap();
        d.paint(area, &Theme::new(Mode::Light), &Fixed, &mut out)
            .unwrap();
        out.finish().unwrap().snapshot()
    };
    let bar = |color| {
        format!("display 1 500.000 900.000\nfill 240.000 44.000 4.000 800.000 0.000 {color}FF\n")
    };
    let mut d = side();
    assert_eq!(shown(&d), bar("#DDDDDD"));
    mouse(&mut d, Down, 240.);
    assert_eq!(shown(&d), bar("#0F4A96"));
    mouse(&mut d, Up, 240.);
    assert_eq!(shown(&d), bar("#DDDDDD"));
    send(&mut d, &Event::Focus(true));
    assert_eq!(shown(&d), bar("#0F4A96"));
}
