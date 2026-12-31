#![cfg(test)]

use kestrel_ui::{
    Action, Builder, Button, Error, Event, Face, Fixed, Font, Id,
    Key::{self, Char, Named},
    KeyEvent, KeyState, Label, MAX_TEXT_BYTES, Measure, Mode, Modifiers,
    NamedKey::{Enter, Escape, Tab},
    Point, PointerButton,
    PointerButton::{Left, Right},
    PointerEvent,
    PointerKind::{self, Cancel, Down, Drag, Move, Up},
    Rect, Size, Theme, Widget,
};

const INSIDE: f64 = 50.;
const OUTSIDE: f64 = 5.;

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(x, y, w, h).unwrap()
}
fn area() -> Rect {
    rect(10., 20., 100., 24.)
}
fn label(text: &str) -> Label {
    Label::new(text, Font::new(Face::System, 13.).unwrap()).unwrap()
}
fn button(enabled: bool) -> Button {
    Button::new(Id(7), label("저장"), enabled)
}
fn pointer(kind: PointerKind, x: f64, button: Option<PointerButton>) -> Event {
    let at = Point::new(x, 30.).unwrap();
    Event::Pointer(PointerEvent::new(kind, at, button, u32::from(kind == Down)).unwrap())
}
fn key(key: Key, state: KeyState, repeat: bool, modifiers: Modifiers) -> Event {
    Event::Key(KeyEvent::new(key, state, repeat, modifiers).unwrap())
}
fn activations(button: &mut Button, events: &[Event]) -> usize {
    let mut send = |e| button.event(e, area(), &Fixed).unwrap();
    let actions: Vec<_> = events.iter().filter_map(&mut send).collect();
    assert!(actions.iter().all(|a| *a == Action::Activate(Id(7))));
    actions.len()
}
fn snapshot(widget: &dyn Widget, area: Rect, mode: Mode) -> String {
    let mut out = Builder::new(Size::new(200., 100.).unwrap()).unwrap();
    widget
        .paint(area, &Theme::new(mode), &Fixed, &mut out)
        .unwrap();
    out.finish().unwrap().snapshot()
}

#[test]
fn a_press_and_release_inside_activates_once() {
    let mut b = button(true);
    let click = [
        pointer(Down, INSIDE, Some(Left)),
        pointer(Up, INSIDE, Some(Left)),
    ];
    assert_eq!(activations(&mut b, &click), 1);
    assert_eq!(activations(&mut b, &click), 1);
    assert_eq!(activations(&mut b, &click[1..]), 0);
    assert_eq!(b, button(true));
}

#[test]
fn a_release_outside_or_an_interrupted_press_does_nothing() {
    let down = pointer(Down, INSIDE, Some(Left));
    let up = pointer(Up, INSIDE, Some(Left));
    for events in [
        vec![down.clone(), pointer(Up, OUTSIDE, Some(Left))],
        vec![down.clone(), pointer(Cancel, INSIDE, None), up.clone()],
        vec![down.clone(), Event::Focus(false), up.clone()],
        vec![pointer(Down, OUTSIDE, Some(Left)), up.clone()],
        vec![
            pointer(Down, INSIDE, Some(Right)),
            pointer(Up, INSIDE, Some(Right)),
        ],
        vec![pointer(Move, INSIDE, None), up],
    ] {
        let mut b = button(true);
        assert_eq!(activations(&mut b, &events), 0, "{events:?}");
        assert_eq!(b, button(true));
    }
}

#[test]
fn dragging_out_and_back_keeps_the_press() {
    let mut b = button(true);
    let plain = snapshot(&b, area(), Mode::Light);
    let mut shown = vec![];
    for (kind, x) in [(Down, INSIDE), (Drag, OUTSIDE), (Drag, INSIDE)] {
        assert_eq!(activations(&mut b, &[pointer(kind, x, Some(Left))]), 0);
        shown.push(snapshot(&b, area(), Mode::Light) == plain);
    }
    assert_eq!(shown, [false, true, false]);
    let others = [
        pointer(Up, INSIDE, Some(Right)),
        pointer(Drag, OUTSIDE, Some(Right)),
        Event::Focus(true),
        pointer(Up, INSIDE, Some(Left)),
    ];
    assert_eq!(activations(&mut b, &others), 1);
}

#[test]
fn enter_and_space_activate_once_per_press() {
    let (down, up, none) = (KeyState::Down, KeyState::Up, Modifiers::NONE);
    for accepted in [Named(Enter), Char(' ')] {
        let held = [
            key(accepted, down, false, none),
            key(accepted, down, true, none),
            key(accepted, down, true, none),
            key(accepted, up, false, none),
        ];
        assert_eq!(activations(&mut button(true), &held), 1);
        let command = key(accepted, down, false, Modifiers::COMMAND);
        assert_eq!(activations(&mut button(true), &[command]), 0);
    }
    for other in [Named(Escape), Named(Tab), Char('a')] {
        let press = key(other, down, false, none);
        assert_eq!(activations(&mut button(true), &[press]), 0);
    }
}

#[test]
fn a_disabled_button_ignores_everything() {
    let mut b = button(false);
    let events = [
        Event::Focus(true),
        key(Named(Enter), KeyState::Down, false, Modifiers::NONE),
        key(Char(' '), KeyState::Down, false, Modifiers::NONE),
        pointer(Down, INSIDE, Some(Left)),
        pointer(Up, INSIDE, Some(Left)),
    ];
    assert_eq!(activations(&mut b, &events), 0);
    assert_eq!(b, button(false));
}

#[test]
fn a_dimmed_button_looks_disabled_but_still_works() {
    let mut dimmed = button(true);
    let theme = Theme::new(Mode::Light);
    let off = snapshot(&button(false), area(), Mode::Light);
    for (one, dim) in [
        (&dimmed, true),
        (&button(false), true),
        (&button(false), false),
    ] {
        let mut out = Builder::new(Size::new(200., 100.).unwrap()).unwrap();
        one.draw(area(), dim, &theme, &Fixed, &mut out).unwrap();
        assert_eq!(out.finish().unwrap().snapshot(), off);
    }
    let press = [Down, Up].map(|kind| pointer(kind, INSIDE, Some(Left)));
    assert_eq!(activations(&mut dimmed, &press), 1);
}

#[test]
fn the_four_states_are_drawn_apart() {
    let mut pressed = button(true);
    activations(&mut pressed, &[pointer(Down, INSIDE, Some(Left))]);
    let mut focused = button(true);
    activations(&mut focused, &[Event::Focus(true)]);
    let thin = |edge: &str, face: &str, ink: &str| {
        format!(
            "display 1 200.000 100.000\n\
             fill 10.000 20.000 100.000 24.000 6.000 {edge}FF\n\
             fill 11.000 21.000 98.000 22.000 5.000 {face}FF\n\
             clip 15.000 21.000 90.000 22.000\n\
             text 52.000 36.000 system 13.000 {ink}FF \"저장\"\n\
             pop\n"
        )
    };
    let ring = "display 1 200.000 100.000\n\
                fill 10.000 20.000 100.000 24.000 6.000 #0F4A96FF\n\
                fill 12.000 22.000 96.000 20.000 4.000 #F5F5F5FF\n\
                clip 16.000 22.000 88.000 20.000\n\
                text 52.000 36.000 system 13.000 #0B0B0BFF \"저장\"\n\
                pop\n";
    for (b, mode, expected) in [
        (
            &button(true),
            Mode::Light,
            thin("#DDDDDD", "#F5F5F5", "#0B0B0B"),
        ),
        (&pressed, Mode::Light, thin("#DDDDDD", "#DBEAFE", "#0B0B0B")),
        (&focused, Mode::Light, ring.to_owned()),
        (
            &button(false),
            Mode::Light,
            thin("#DDDDDD", "#F5F5F5", "#474747"),
        ),
        (
            &button(true),
            Mode::Dark,
            thin("#303030", "#242424", "#F5F5F5"),
        ),
        (&pressed, Mode::Dark, thin("#303030", "#363636", "#F5F5F5")),
    ] {
        assert_eq!(snapshot(b, area(), mode), expected);
    }
}

#[test]
fn a_label_is_clipped_to_its_area_and_shows_hidden_characters() {
    let mut long = label("가\u{202E}나다라마바사");
    let narrow = rect(10.4, 20., 60., 17.);
    let expected = "display 1 200.000 100.000\n\
                    clip 10.400 20.000 60.000 17.000\n\
                    text 10.000 33.000 system 13.000 #0B0B0BFF \"가<U+20…\"\n\
                    pop\n";
    assert_eq!(snapshot(&long, narrow, Mode::Light), expected);
    let press = pointer(Down, INSIDE, Some(Left));
    assert_eq!(long.event(&press, narrow, &Fixed), Ok(None));
    let font = Font::new(Face::System, 13.).unwrap();
    let limit = Err(Error::Limit("text bytes"));
    assert_eq!(Label::new(&"a".repeat(65_537), font), limit);
}

#[test]
fn a_long_name_on_a_button_keeps_its_tail_and_its_edges() {
    let font = Font::new(Face::System, 13.).unwrap();
    for (name, x, shown) in [
        ("가나", 40., "가나  ▾"),
        ("가나다라마바사아", 16., "가나다라마바사아  ▾"),
        ("가나다라마바사아자", 15., "가나다라마바사…  ▾"),
        ("가나다라마바 아자차", 15., "가나다라마바…  ▾"),
    ] {
        let label = Label::with_tail(name, "  ▾", font).unwrap();
        let shot = snapshot(&Button::new(Id(7), label, true), area(), Mode::Light);
        let clip = "clip 15.000 21.000 90.000 22.000\n";
        let text = format!("text {x:.3} 36.000 system 13.000 #0B0B0BFF \"{shown}\"\n");
        assert!(shot.contains(&format!("{clip}{text}")), "{shot}");
    }
    let label = Label::with_tail("가나다라마바사아자", "  ▾", font).unwrap();
    let button = Button::new(Id(7), label, true);
    let inset = area().w() - 90.;
    for (room, shown) in [
        (31., "가나다라마바사아자  ▾"),
        (32., "…  ▾"),
        (40., "가…  ▾"),
    ] {
        let shot = snapshot(&button, rect(0., 0., room + inset, 30.), Mode::Light);
        assert!(shot.contains(&format!("\"{shown}\"")), "{shot}");
    }
    let longest = "a".repeat(MAX_TEXT_BYTES);
    let joined = longest[4..].to_owned() + "e\u{0301}b";
    let texts = [
        (&*longest, ""),
        (&joined, ""),
        (&longest[1..], "v"),
        ("a", &longest[4..]),
    ];
    for (text, tail) in texts {
        let label = Label::with_tail(text, tail, font).unwrap();
        let whole = Fixed.metrics(font, &format!("{text}{tail}")).unwrap();
        for area in [area(), rect(0., 0., whole.width - 2., 30.)] {
            snapshot(&label, area, Mode::Light);
        }
    }
    for (text, tail) in [(&*longest, "v"), ("a", &longest[2..])] {
        assert!(Label::with_tail(text, tail, font).is_err());
    }
}

#[test]
fn a_tiny_button_still_draws() {
    let mut b = button(true);
    activations(&mut b, &[Event::Focus(true)]);
    for (w, h) in [(0., 0.), (1., 3.), (3., 1.), (8., 5.)] {
        let shown = snapshot(&b, rect(0., 0., w, h), Mode::Light);
        assert_eq!(shown.lines().count(), 6, "{w} {h}");
    }
}
