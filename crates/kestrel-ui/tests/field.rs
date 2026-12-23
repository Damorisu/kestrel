#![cfg(test)]

use kestrel_ui::{
    Action, Builder, Command, DisplayList, Edit, EditState, Error, Event, Face, Field, Fixed, Font,
    Id, Measure, Metrics, Mode, Point,
    PointerButton::{self, Right},
    PointerEvent,
    PointerKind::{Cancel, Down, Drag, Up},
    Rect, Result, Size, Theme, Widget, single_line,
};
use std::ops::Range;

const LIMIT: usize = 65_536;
const EDITED: Option<Action> = Some(Action::Edit(Id(7)));

struct ShortMirrored;
impl Measure for ShortMirrored {
    fn metrics(&self, font: Font, text: &str) -> Result<Metrics> {
        if text.len() > 3 {
            return Err(Error::Measure("short"));
        }
        Fixed.metrics(font, text)
    }
    fn x(&self, font: Font, text: &str, offset: usize) -> Result<f64> {
        Ok(self.metrics(font, text)?.width - Fixed.x(font, text, offset)?)
    }
    fn hit(&self, font: Font, text: &str, x: f64) -> Result<usize> {
        Fixed.hit(font, text, x)
    }
}

fn area(w: f64) -> Rect {
    Rect::new(10., 20., w, 30.).unwrap()
}
fn field(text: &str) -> Field {
    let mut field = Field::new(Id(7), EditState::new(text).unwrap());
    send(&mut field, 116., Event::Focus(true));
    field
}
fn send(field: &mut Field, w: f64, event: Event) -> Option<Action> {
    field.event(&event, area(w), &Fixed).unwrap()
}
fn edit(field: &mut Field, edit: Edit) -> Option<Action> {
    send(field, 116., Event::Edit(edit))
}
fn insert(text: &str) -> Edit {
    Edit::Insert {
        text: text.into(),
        replace: None,
    }
}
fn mark(text: &str, selected: Range<usize>) -> Edit {
    Edit::Mark {
        text: text.into(),
        selected,
        replace: None,
    }
}
fn point(field: &mut Field, w: f64, kind: kestrel_ui::PointerKind, x: f64) -> Option<Action> {
    let button = (kind != Cancel).then_some(PointerButton::Left);
    let clicks = u32::from(kind != Cancel);
    let at = Point::new(x, 30.).unwrap();
    let pointer = PointerEvent::new(kind, at, button, clicks).unwrap();
    send(field, w, Event::Pointer(pointer))
}
fn paint(field: &Field, w: f64) -> DisplayList {
    let mut out = Builder::new(Size::new(400., 60.).unwrap()).unwrap();
    let theme = Theme::new(Mode::Light);
    field.paint(area(w), &theme, &Fixed, &mut out).unwrap();
    out.finish().unwrap()
}
fn inside(field: &Field) -> String {
    let all = paint(field, 116.).snapshot();
    let start = all.find("clip 18.000 20.000 100.000 30.000\n").unwrap();
    all[start..].split_once('\n').unwrap().1.to_owned()
}
fn caret(field: &Field, w: f64) -> Rect {
    field.caret(area(w), &Fixed).unwrap()
}

#[test]
fn pasted_text_becomes_one_line() {
    for (pasted, line) in [
        ("가\r\n나\t다\n", "가 나 다"),
        ("", ""),
        ("\r\n\n\r", ""),
        ("a\rb\nc", "a b c"),
        ("a\n\rb\r\r\nc", "a  b  c"),
        ("\r\n a \t\r\n\r\n", "  a  "),
    ] {
        assert_eq!(single_line(pasted).as_deref(), Ok(line), "{pasted:?}");
    }
    for bad in [
        "a\0",
        "\0\n",
        "가\u{202e}나",
        "a\u{2028}b",
        "a\u{b}",
        "\u{85}",
    ] {
        assert_eq!(
            single_line(bad),
            Err(Error::Invalid("edit text")),
            "{bad:?}"
        );
    }
}

#[test]
fn paste_limits_are_exact() {
    let full = "가".repeat(LIMIT / 3) + "a";
    assert_eq!(full.len(), LIMIT);
    let ends = full.clone() + &"\n".repeat(4_194_304 - LIMIT);
    assert_eq!(single_line(&ends), Ok(full.clone()));
    assert_eq!(
        single_line(&(ends + "\n")),
        Err(Error::Limit("paste bytes"))
    );
    assert_eq!(single_line(&(full + "a")), Err(Error::Limit("edit bytes")));
}

#[test]
fn a_refused_paste_changes_nothing() {
    let mut f = field("가나");
    edit(&mut f, mark("다", 0..0));
    let (before, drawn) = (f.clone(), inside(&f));
    let refused = |f: &mut Field, edit| f.event(&Event::Edit(edit), area(116.), &Fixed);
    let long = "a".repeat(LIMIT - 5);
    let over = refused(&mut f, insert(&long));
    assert_eq!(over, Err(Error::Limit("edit bytes")));
    let hidden = refused(&mut f, insert("\u{202e}"));
    assert_eq!(hidden, Err(Error::Invalid("edit text")));
    assert_eq!(f, before);
    assert_eq!(inside(&f), drawn);
    assert_eq!(
        drawn,
        "text 18.000 39.000 system 13.000 #0B0B0BFF \"가나다\"\n\
         line 34.000 41.000 42.000 41.000 1.000 #0F4A96FF\n\
         fill 34.000 27.000 2.000 16.000 0.000 #0F4A96FF\n\
         pop\n"
    );
    assert_eq!(edit(&mut f, insert(&long[1..])), EDITED);
    assert_eq!(f.state().text().len(), LIMIT);
}

#[test]
fn text_that_cannot_be_measured_is_refused() {
    let mut f = field("abc");
    let before = f.clone();
    let long = f.event(&Event::Edit(insert("d")), area(116.), &ShortMirrored);
    assert_eq!(long, Err(Error::Measure("short")));
    assert_eq!(f, before);
}

#[test]
fn right_to_left_text_is_marked_from_its_left_end() {
    let mut f = field("a");
    edit(&mut f, mark("bc", 0..1));
    let mut out = Builder::new(Size::new(400., 60.).unwrap()).unwrap();
    let theme = Theme::new(Mode::Light);
    f.paint(area(116.), &theme, &ShortMirrored, &mut out)
        .unwrap();
    let drawn = out.finish().unwrap().snapshot();
    let marked = "fill 26.000 27.000 8.000 16.000 0.000 #DBEAFEFF\n\
                  text 18.000 39.000 system 13.000 #0B0B0BFF \"abc\"\n\
                  line 18.000 41.000 34.000 41.000 1.000 #0F4A96FF\n\
                  pop\n";
    assert!(drawn.ends_with(marked), "{drawn}");
}

#[test]
fn the_composition_is_underlined_until_it_is_committed() {
    let mut f = field("a나b");
    edit(&mut f, Edit::Left { shift: false });
    for (text, selected, drawn) in [
        (
            "ㅎ",
            3..3,
            "text 18.000 39.000 system 13.000 #0B0B0BFF \"a나ㅎb\"\n\
             line 34.000 41.000 42.000 41.000 1.000 #0F4A96FF\n\
             fill 42.000 27.000 2.000 16.000 0.000 #0F4A96FF\n\
             pop\n",
        ),
        (
            "한자",
            0..3,
            "fill 34.000 27.000 8.000 16.000 0.000 #DBEAFEFF\n\
             text 18.000 39.000 system 13.000 #0B0B0BFF \"a나한자b\"\n\
             line 34.000 41.000 50.000 41.000 1.000 #0F4A96FF\n\
             pop\n",
        ),
    ] {
        assert_eq!(edit(&mut f, mark(text, selected)), EDITED);
        assert_eq!(inside(&f), drawn);
    }
    assert_eq!(edit(&mut f, Edit::Unmark), None);
    assert!(!inside(&f).contains("line"));
    edit(&mut f, mark("다", 3..3));
    send(&mut f, 116., Event::Focus(false));
    assert_eq!(f.state().marked(), None);
    assert_eq!(
        inside(&f),
        "text 18.000 39.000 system 13.000 #0B0B0BFF \"a나다자b\"\npop\n"
    );
}

#[test]
fn shift_and_dragging_select_the_same_text() {
    let mut keyed = field("가나다라");
    let mut dragged = keyed.clone();
    edit(&mut keyed, Edit::Select(3..3));
    point(&mut dragged, 116., Down, 26.);
    assert_eq!(keyed.state(), dragged.state());
    for (shift, x, selection, cursor) in [
        (Edit::Right { shift: true }, 34., 3..6, 6),
        (Edit::Right { shift: true }, 44., 3..9, 9),
        (Edit::Left { shift: true }, 34., 3..6, 6),
        (Edit::Left { shift: true }, 26., 3..3, 3),
        (Edit::Left { shift: true }, -500., 0..3, 0),
        (Edit::Extend(12), 900., 3..12, 12),
    ] {
        edit(&mut keyed, shift);
        assert_eq!(point(&mut dragged, 116., Drag, x), None);
        assert_eq!(keyed.state(), dragged.state());
        assert_eq!(dragged.state().selection(), selection);
        assert_eq!(dragged.state().cursor(), cursor);
    }
    assert_eq!(
        inside(&dragged),
        "fill 26.000 27.000 24.000 16.000 0.000 #DBEAFEFF\n\
         text 18.000 39.000 system 13.000 #0B0B0BFF \"가나다라\"\n\
         pop\n"
    );
    for end in [Up, Cancel] {
        point(&mut dragged, 116., Down, 26.);
        point(&mut dragged, 116., end, 26.);
        point(&mut dragged, 116., Drag, 50.);
        assert_eq!(dragged.state().selection(), 3..3);
    }
    point(&mut dragged, 116., Down, 26.);
    send(&mut dragged, 116., Event::Focus(false));
    point(&mut dragged, 116., Drag, 50.);
    assert_eq!(dragged.state().selection(), 3..3);
}

#[test]
fn other_pointer_input_changes_nothing() {
    let mut f = field("가나");
    let before = f.clone();
    for (x, y, button) in [
        (9., 30., PointerButton::Left),
        (126., 30., PointerButton::Left),
        (20., 50., PointerButton::Left),
        (20., 30., Right),
    ] {
        let at = Point::new(x, y).unwrap();
        for kind in [Down, Drag] {
            let pointer = PointerEvent::new(kind, at, Some(button), 1).unwrap();
            assert_eq!(send(&mut f, 116., Event::Pointer(pointer)), None);
        }
    }
    assert_eq!(f, before);
}

#[test]
fn a_narrow_field_keeps_the_cursor_visible_and_clicks_find_it_again() {
    let text = "0123456789가나다";
    let mut f = Field::new(Id(7), EditState::new(text).unwrap());
    let end = caret(&f, 56.);
    assert_eq!((end.x(), end.right()), (56., 58.));
    assert_eq!(point(&mut f, 56., Down, end.x()), None);
    assert_eq!(f.state().cursor(), text.len());
    point(&mut f, 56., Up, end.x());
    for (steps, x) in [(1, 48.), (3, 24.), (1, 18.), (8, 18.)] {
        for _ in 0..steps {
            send(&mut f, 56., Event::Edit(Edit::Left { shift: false }));
        }
        assert_eq!(caret(&f, 56.).x(), x);
        let at = f.state().cursor();
        point(&mut f, 56., Down, x);
        assert_eq!((f.state().cursor(), caret(&f, 56.).x()), (at, x));
    }
    assert_eq!(f.state().cursor(), 0);
    for x in [900., 900.] {
        point(&mut f, 56., Drag, x);
    }
    assert_eq!(caret(&f, 56.).x(), 56.);
    let view = f.view(area(56.), &Fixed).unwrap();
    assert_eq!((view.baseline, view.offset), (39., 66.));
    assert_eq!(view.text, Rect::new(18., 20., 40., 30.).unwrap());
    assert_eq!(view.font, Font::new(Face::System, 13.).unwrap());
}

#[test]
fn deleting_from_the_end_brings_the_hidden_start_back() {
    let mut f = field("0123456789abc");
    assert_eq!(caret(&f, 116.).x(), 116.);
    for _ in 0..3 {
        assert_eq!(edit(&mut f, Edit::Backspace), EDITED);
    }
    assert_eq!(caret(&f, 116.).x(), 98.);
    assert_eq!(f.view(area(116.), &Fixed).unwrap().offset, 0.);
    assert!(
        paint(&f, 8.)
            .commands()
            .contains(&Command::PushClip(Rect::new(14., 20., 0., 30.).unwrap()))
    );
}

#[test]
fn the_focused_field_is_ringed_and_shows_the_cursor() {
    let f = Field::new(Id(7), EditState::default());
    let mut f = f.with_hint("찾기").unwrap();
    let edge = "display 1 400.000 60.000\n\
                fill 10.000 20.000 116.000 30.000 6.000 #0F4A96FF\n\
                fill 11.000 21.000 114.000 28.000 5.000 #FFFFFFFF\n\
                clip 18.000 20.000 100.000 30.000\n\
                text 22.000 39.000 system 13.000 #474747FF \"찾기\"\n\
                pop\n";
    assert_eq!(paint(&f, 116.).snapshot(), edge);
    assert_eq!(send(&mut f, 116., Event::Focus(true)), None);
    let ring = "display 1 400.000 60.000\n\
                fill 10.000 20.000 116.000 30.000 6.000 #0F4A96FF\n\
                fill 12.000 22.000 112.000 26.000 4.000 #FFFFFFFF\n\
                clip 18.000 20.000 100.000 30.000\n\
                text 22.000 39.000 system 13.000 #474747FF \"찾기\"\n\
                fill 18.000 27.000 2.000 16.000 0.000 #0F4A96FF\n\
                pop\n";
    assert_eq!(paint(&f, 116.).snapshot(), ring);
    edit(&mut f, insert("가"));
    let written = paint(&f, 116.).snapshot();
    assert!(written.contains("#0B0B0BFF \"가\"") && !written.contains("찾기"));
}
