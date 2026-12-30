#![cfg(test)]

use kestrel_base::rng::Rng;
use kestrel_ui::{
    Builder, Command, Error, Key, KeyEvent, KeyState, Mode, Modifiers, NamedKey, Point, Rect, Rgba,
    Role, Scroll,
    ScrollPhase::{self, *},
    ScrollUnit::{self, *},
    Size, Theme, WheelEvent, contrast,
};

fn at(x: f64, y: f64) -> Point {
    Point::new(x, y).unwrap()
}
fn size(w: f64, h: f64) -> Size {
    Size::new(w, h).unwrap()
}
fn scroll(content: f64, viewport: f64) -> Scroll {
    Scroll::new(size(content, content), size(viewport, viewport))
}
fn turn(dx: f64, dy: f64, unit: ScrollUnit, momentum: ScrollPhase) -> WheelEvent {
    WheelEvent::new(at(0., 0.), dx, dy, unit, None, momentum).unwrap()
}

fn bars(scroll: &Scroll, mode: Mode) -> Vec<(Rect, Rgba)> {
    let mut out = Builder::new(size(200., 200.)).unwrap();
    let area = Rect::new(10., 20., 100., 100.).unwrap();
    scroll.paint(area, &Theme::new(mode), &mut out).unwrap();
    let list = out.finish().unwrap();
    let bar = |command: &Command| match command {
        Command::Fill { rect, color, .. } => (*rect, *color),
        _ => panic!("{command:?}"),
    };
    list.commands().iter().map(bar).collect()
}

#[test]
fn a_thin_bar_shows_where_the_view_is() {
    let rect = |x, y, w, h| Rect::new(x, y, w, h).unwrap();
    let places = |s: &Scroll| -> Vec<Rect> {
        let bars = bars(s, Mode::Light).into_iter();
        bars.map(|(place, _)| place).collect()
    };
    let mut s = Scroll::new(size(200., 1000.), size(100., 100.));
    assert_eq!(
        places(&s),
        [rect(104., 22., 4., 24.), rect(12., 114., 48., 4.)]
    );
    s.move_by(50., 450.).unwrap();
    assert_eq!(
        places(&s),
        [rect(104., 58., 4., 24.), rect(36., 114., 48., 4.)]
    );
    s.move_by(f64::MAX, f64::MAX).unwrap();
    assert_eq!(
        places(&s),
        [rect(104., 94., 4., 24.), rect(60., 114., 48., 4.)]
    );
    for (content, view) in [(100., 100.), (0., 0.), (1000., 27.)] {
        assert_eq!(places(&scroll(content, view)), []);
    }
}

#[test]
fn the_bar_stands_out_on_everything_it_covers() {
    for mode in [Mode::Light, Mode::Dark] {
        let (_, bar) = bars(&scroll(200., 100.), mode)[0];
        for role in [Role::Background, Role::Panel, Role::Track, Role::Selection] {
            let back = Theme::new(mode).color(role);
            let mix = |over: u8, under: u8| {
                let share = f64::from(bar.a) / 255.;
                (f64::from(over) * share + f64::from(under) * (1. - share)).round() as u8
            };
            let seen = Rgba::rgb(mix(bar.r, back.r), mix(bar.g, back.g), mix(bar.b, back.b));
            assert!(contrast(seen, back) >= 3., "{mode:?} {role:?} {seen}");
        }
    }
}

#[test]
fn partly_visible_rows_are_included() {
    let mut s = scroll(200., 40.);
    for (step, rows) in [
        (0., 0..2),
        (5., 0..3),
        (15., 1..3),
        (15., 1..4),
        (500., 8..10),
    ] {
        s.move_by(0., step).unwrap();
        assert_eq!(s.rows(20., 10), Ok(rows), "{step}");
    }
    assert_eq!(s.rows(20., 9), Ok(8..9));
    assert_eq!(s.rows(20., 3), Ok(3..3));
    assert_eq!(s.rows(f64::MIN_POSITIVE, 7), Ok(7..7));
    s.resize(size(200., 200.), size(40., 0.)).unwrap();
    assert_eq!(s.rows(50., 10).unwrap().len(), 0);
}

#[test]
fn plain_keys_move_by_a_row_a_page_or_to_an_end() {
    let press = |key, state, modifiers| KeyEvent::new(key, state, false, modifiers).unwrap();
    let mut s = scroll(1000., 100.);
    for (key, y) in [
        (Key::Named(NamedKey::Down), 20.),
        (Key::Named(NamedKey::PageDown), 100.),
        (Key::Char(' '), 180.),
        (Key::Named(NamedKey::Up), 160.),
        (Key::Named(NamedKey::PageUp), 80.),
        (Key::Named(NamedKey::End), 900.),
        (Key::Char('a'), 900.),
        (Key::Named(NamedKey::Home), 0.),
    ] {
        let down = press(key, KeyState::Down, Modifiers::NONE);
        assert_eq!(s.key(&down, 20.), Ok(at(0., y)), "{key:?}");
    }
    for (state, modifiers) in [
        (KeyState::Up, Modifiers::NONE),
        (KeyState::Down, Modifiers::SHIFT),
    ] {
        let other = press(Key::Named(NamedKey::Down), state, modifiers);
        assert_eq!(s.key(&other, 20.), Ok(at(0., 0.)));
    }
}

#[test]
fn both_axes_stop_at_their_ends() {
    let mut s = Scroll::new(size(300., 200.), size(100., 150.));
    assert_eq!(s.move_by(-1., -1.), Ok(at(0., 0.)));
    assert_eq!(s.move_by(30., 20.), Ok(at(30., 20.)));
    assert_eq!(s.move_by(f64::MAX, f64::MAX), Ok(at(200., 50.)));
    assert_eq!(s.move_by(1., 1.), Ok(at(200., 50.)));
    assert_eq!(s.move_by(-f64::MAX, 0.), Ok(at(0., 50.)));
    let mut small = scroll(10., 40.);
    assert_eq!(small.move_by(5., 5.), Ok(at(0., 0.)));
}

#[test]
fn a_smaller_document_or_a_larger_window_pulls_the_position_back() {
    let mut s = scroll(200., 40.);
    s.move_by(160., 160.).unwrap();
    assert_eq!(
        s.resize(size(200., 100.), size(40., 40.)),
        Ok(at(160., 60.))
    );
    assert_eq!(
        s.resize(size(200., 100.), size(90., 70.)),
        Ok(at(110., 30.))
    );
    assert_eq!(
        s.resize(size(900., 900.), size(40., 40.)),
        Ok(at(110., 30.))
    );
    assert_eq!(s.resize(size(20., 20.), size(40., 40.)), Ok(at(0., 0.)));
    assert_eq!(s.position(), at(0., 0.));
}

#[test]
fn precise_deltas_are_points_and_wheel_lines_are_rows() {
    let mut s = scroll(1_000., 100.);
    assert_eq!(
        s.wheel(&turn(-3., -7.5, Points, None), 20.),
        Ok(at(3., 7.5))
    );
    assert_eq!(
        s.wheel(&turn(-1., -2., Lines, None), 20.),
        Ok(at(23., 47.5))
    );
    assert_eq!(s.wheel(&turn(1., 1., Lines, None), 20.), Ok(at(3., 27.5)));
    let far = turn(f64::MAX, -f64::MAX, Lines, None);
    assert_eq!(s.wheel(&far, f64::MAX), Ok(at(0., 900.)));
}

#[test]
fn nothing_moves_after_the_inertia_ends() {
    let mut s = scroll(1_000., 100.);
    s.wheel(&turn(0., -40., Points, Changed), 20.).unwrap();
    for _ in 0..3 {
        assert_eq!(s.wheel(&turn(0., 0., Points, Ended), 20.), Ok(at(0., 40.)));
    }
    assert_eq!(s.position(), at(0., 40.));
}

#[test]
fn revealing_moves_only_as_far_as_needed() {
    let mut s = scroll(1_000., 100.);
    let part = |x, y, w, h| Rect::new(x, y, w, h).unwrap();
    for (part, x, y) in [
        (part(20., 0., 10., 100.), 0., 0.),
        (part(95., 250., 10., 20.), 5., 170.),
        (part(5., 170., 100., 100.), 5., 170.),
        (part(4., 169., 1., 1.), 4., 169.),
        (part(300., 400., 101., 500.), 300., 400.),
        (part(5_000., 5_000., 1., 1.), 900., 900.),
    ] {
        assert_eq!(s.reveal(part), Ok(at(x, y)));
    }
}

#[test]
fn refused_values_leave_the_position_alone() {
    let mut s = scroll(200., 40.);
    s.move_by(5., 5.).unwrap();
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(s.move_by(bad, 0.), Err(Error::Invalid("scroll delta")));
        assert_eq!(s.move_by(0., bad), Err(Error::Invalid("scroll delta")));
    }
    for bad in [f64::NAN, f64::INFINITY, 0., -20.] {
        let height = Err(Error::Invalid("row height"));
        assert_eq!(s.rows(bad, 1), height);
        for unit in [Points, Lines] {
            let moved = s.wheel(&turn(0., 1., unit, None), bad);
            assert_eq!(moved.map(|_| 0..0), height);
        }
    }
    assert_eq!(s.rows(20., 100_000), Ok(0..3));
    assert_eq!(s.rows(20., 100_001), Err(Error::Limit("rows")));
    assert_eq!(s.position(), at(5., 5.));
}

#[test]
fn random_positions_agree_with_checking_every_row() {
    let mut rng = Rng::from_seed(19);
    let mut quarters = |n| rng.below(n) as f64 / 4.;
    for _ in 0..5_000 {
        let (viewport, height) = (quarters(200), quarters(80) + 0.25);
        let count = quarters(160) as usize;
        let content = count as f64 * height;
        let mut s = scroll(content, viewport);
        let y = s.move_by(0., quarters(4_000)).unwrap().y();
        assert!(y >= 0. && y <= (content - viewport).max(0.));
        let seen: Vec<_> = (0..count)
            .filter(|&row| {
                let top = row as f64 * height;
                top < y + viewport && top + height > y && viewport > 0.
            })
            .collect();
        let rows = s.rows(height, count).unwrap();
        assert_eq!(rows.clone().collect::<Vec<_>>(), seen, "{y} {rows:?}");
    }
}
