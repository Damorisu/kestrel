#![cfg(test)]

use kestrel_base::rng::Rng;
use kestrel_edit::Editor;
use kestrel_ui::{
    Action, Builder, Command, DisplayList, Edit, Event, Fixed, Id, Key, KeyEvent, KeyState,
    Measure, Mode, Modifiers, Motion, NamedKey, Point, PointerButton, PointerEvent, PointerKind,
    Rect, ScrollPhase, ScrollUnit, Size, Theme, WheelEvent, Widget,
};

const EDITED: Option<Action> = Some(Action::Edit(Id(7)));

fn area() -> Rect {
    Rect::new(0.0, 0.0, 224.0, 240.0).unwrap()
}

fn editor(text: &str) -> Editor {
    let mut editor = Editor::new(Id(7), text.to_owned()).unwrap();
    send(&mut editor, Event::Focus(true));
    editor
}

fn send(editor: &mut Editor, event: Event) -> Option<Action> {
    editor.event(&event, area(), &Fixed).unwrap()
}

fn edit(editor: &mut Editor, edit: Edit) -> Option<Action> {
    send(editor, Event::Edit(edit))
}

fn insert(text: &str) -> Edit {
    Edit::Insert {
        text: text.to_owned(),
        replace: None,
    }
}

fn mark(text: &str) -> Edit {
    Edit::Mark {
        text: text.to_owned(),
        selected: text.len()..text.len(),
        replace: None,
    }
}

fn key(editor: &mut Editor, named: NamedKey, modifiers: Modifiers) -> Option<Action> {
    let event = KeyEvent::new(Key::Named(named), KeyState::Down, false, modifiers).unwrap();
    send(editor, Event::Key(event))
}

fn go(editor: &mut Editor, to: Motion, shift: bool) {
    edit(editor, Edit::Move { to, shift });
}

fn click(editor: &mut Editor, x: f64, y: f64, clicks: u32) {
    let at = Point::new(x, y).unwrap();
    let left = Some(PointerButton::Left);
    let down = PointerEvent::new(PointerKind::Down, at, left, clicks).unwrap();
    send(editor, Event::Pointer(down));
}

fn drag(editor: &mut Editor, x: f64, y: f64) {
    let at = Point::new(x, y).unwrap();
    let drag = PointerEvent::new(PointerKind::Drag, at, Some(PointerButton::Left), 1).unwrap();
    send(editor, Event::Pointer(drag));
}

fn painted(editor: &Editor) -> DisplayList {
    let mut out = Builder::new(Size::new(224.0, 240.0).unwrap()).unwrap();
    let theme = Theme::new(Mode::Light);
    editor.paint(area(), &theme, &Fixed, &mut out).unwrap();
    out.finish().unwrap()
}

fn texts(editor: &Editor) -> Vec<(f64, String)> {
    let list = painted(editor);
    let found = list.commands().iter().filter_map(|command| match command {
        Command::Text { origin, text, .. } => Some((origin.y(), text.clone())),
        _ => None,
    });
    found.collect()
}

fn caret(editor: &Editor) -> (f64, f64) {
    let list = painted(editor);
    let mut carets = list.commands().iter().filter_map(|command| match command {
        Command::Fill { rect, .. } if rect.w() == 2.0 => Some((rect.x() - 32.0, rect.y() - 2.0)),
        _ => None,
    });
    carets.next_back().unwrap()
}

#[test]
fn hangul_composes_inside_a_line_and_undoes_by_word() {
    let mut note = editor("첫 줄\n둘째 줄\n");
    go(&mut note, Motion::TextStart, false);
    key(&mut note, NamedKey::Down, Modifiers::NONE);
    go(&mut note, Motion::LineEnd, false);
    for step in ["ㅎ", "하", "한"] {
        assert_eq!(edit(&mut note, mark(step)), EDITED);
        let state = note.state().unwrap();
        assert_eq!(state.text(), format!("둘째 줄{step}"));
        assert_eq!(state.marked(), Some(10..10 + step.len()));
    }
    edit(&mut note, insert("한"));
    edit(&mut note, mark("글"));
    edit(&mut note, Edit::Unmark);
    edit(&mut note, insert(" "));
    edit(&mut note, insert("끝"));
    assert_eq!(note.text(), "첫 줄\n둘째 줄한글 끝\n");
    note.undo().unwrap();
    assert_eq!(note.text(), "첫 줄\n둘째 줄한글 \n");
    note.undo().unwrap();
    assert_eq!(note.text(), "첫 줄\n둘째 줄\n");
    assert!(!note.can_undo());
    note.redo().unwrap();
    note.redo().unwrap();
    assert_eq!(note.text(), "첫 줄\n둘째 줄한글 끝\n");
    assert!(!note.can_redo());
}

fn retype(editor: &mut Editor, steps: &[(&str, &str)]) {
    for (old, new) in steps {
        let state = editor.state().unwrap();
        let end = state.cursor();
        assert!(state.text()[..end].ends_with(old));
        let text = (*new).to_owned();
        let replace = Some(end - old.len()..end).filter(|range| !range.is_empty());
        edit(editor, Edit::Insert { text, replace });
    }
}

#[test]
fn hangul_that_replaces_its_last_syllable_undoes_by_word() {
    let mut note = editor("값 ");
    go(&mut note, Motion::TextEnd, false);
    let hello = [
        ("", "ㅇ"),
        ("ㅇ", "아"),
        ("아", "안"),
        ("", "ㄴ"),
        ("ㄴ", "녀"),
        ("녀", "녕"),
    ];
    let rest = [
        ("", "ㅎ"),
        ("ㅎ", "하"),
        ("하", "핫"),
        ("핫", "하"),
        ("", "세"),
        ("세", "셍"),
        ("셍", "세"),
        ("", "요"),
    ];
    retype(&mut note, &hello);
    edit(&mut note, insert(" "));
    retype(&mut note, &rest);
    assert_eq!(note.text(), "값 안녕 하세요");
    note.undo().unwrap();
    assert_eq!(note.text(), "값 안녕 ");
    note.undo().unwrap();
    assert_eq!(note.text(), "값 ");
    assert!(!note.can_undo());
    note.redo().unwrap();
    note.redo().unwrap();
    assert_eq!(note.text(), "값 안녕 하세요");

    click(&mut note, 32.0, 30.0, 2);
    assert_eq!(note.selected(), Some("값"));
    retype(
        &mut note,
        &[("", "ㅅ"), ("ㅅ", "수"), ("", "ㅊ"), ("ㅊ", "치")],
    );
    assert_eq!(note.text(), "수치 안녕 하세요");
    note.undo().unwrap();
    assert_eq!(note.text(), "값 안녕 하세요");
    assert_eq!(note.selected(), Some("값"));
}

#[test]
fn a_conversion_and_an_indent_are_steps_of_their_own() {
    let mut note = editor("");
    retype(
        &mut note,
        &[("", "ㅎ"), ("ㅎ", "하"), ("하", "한"), ("한", "漢")],
    );
    note.undo().unwrap();
    assert_eq!(note.text(), "한");
    note.undo().unwrap();
    assert_eq!(note.text(), "");
    edit(&mut note, insert("- 하나"));
    key(&mut note, NamedKey::Tab, Modifiers::NONE);
    edit(&mut note, insert("둘"));
    assert_eq!(note.text(), "\t- 하나둘");
    note.undo().unwrap();
    assert_eq!(note.text(), "\t- 하나");
    note.undo().unwrap();
    assert_eq!(note.text(), "- 하나");
}

#[test]
fn a_cancelled_composition_restores_the_selection_it_replaced() {
    let mut note = editor("가나다 라마바");
    go(&mut note, Motion::WordRight, true);
    edit(&mut note, mark("ㅎ"));
    assert_eq!(note.text(), "ㅎ 라마바");
    edit(&mut note, Edit::Cancel);
    assert_eq!(note.text(), "가나다 라마바");
    assert_eq!(note.selected(), Some("가나다"));
    assert!(!note.can_undo());
    edit(&mut note, mark("하"));
    send(&mut note, Event::Focus(false));
    assert_eq!(note.text(), "하 라마바");
    assert_eq!(note.state().unwrap().marked(), None);
    note.undo().unwrap();
    assert_eq!(note.selected(), Some("가나다"));
}

#[test]
fn lists_continue_indent_and_end() {
    let mut note = editor("- [x] 하나");
    go(&mut note, Motion::TextEnd, false);
    key(&mut note, NamedKey::Enter, Modifiers::NONE);
    edit(&mut note, insert("둘"));
    key(&mut note, NamedKey::Tab, Modifiers::NONE);
    assert_eq!(note.text(), "- [x] 하나\n\t- [ ] 둘");
    key(&mut note, NamedKey::Enter, Modifiers::NONE);
    key(&mut note, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(note.text(), "- [x] 하나\n\t- [ ] 둘\n");
    edit(&mut note, Edit::SelectAll);
    key(&mut note, NamedKey::Tab, Modifiers::NONE);
    assert_eq!(note.text(), "\t- [x] 하나\n\t\t- [ ] 둘\n");
    key(&mut note, NamedKey::Tab, Modifiers::SHIFT);
    assert_eq!(note.text(), "- [x] 하나\n\t- [ ] 둘\n");
    let mut code = editor("```\n- 코드");
    go(&mut code, Motion::TextEnd, false);
    key(&mut code, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(code.text(), "```\n- 코드\n");
}

#[test]
fn indenting_keeps_to_the_chosen_lines_and_keeps_them_chosen() {
    let mut note = editor("- 하나\r\n- 둘\r\n- 셋");
    click(&mut note, 0.0, 0.0, 3);
    for expected in ["\t- 하나\r\n", "\t\t- 하나\r\n"] {
        key(&mut note, NamedKey::Tab, Modifiers::NONE);
        assert_eq!(note.selected(), Some(expected));
        assert_eq!(note.text(), format!("{expected}- 둘\r\n- 셋"));
    }
    click(&mut note, 0.0, 0.0, 1);
    go(&mut note, Motion::LineEnd, false);
    go(&mut note, Motion::WordLeft, true);
    key(&mut note, NamedKey::Tab, Modifiers::SHIFT);
    assert_eq!(note.selected(), Some("하나"));
    assert_eq!(note.text(), "\t- 하나\r\n- 둘\r\n- 셋");
}

#[test]
fn line_ends_stay_in_the_style_of_the_note() {
    let mut note = editor("a\r\nb\r\n");
    go(&mut note, Motion::LineEnd, false);
    edit(&mut note, insert("1\n2\r\n3"));
    key(&mut note, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(note.text(), "a1\r\n2\r\n3\r\n\r\nb\r\n");
    edit(&mut note, Edit::Backspace);
    edit(&mut note, Edit::Delete);
    assert_eq!(note.text(), "a1\r\n2\r\n3b\r\n");
    go(&mut note, Motion::LineStart, false);
    edit(&mut note, Edit::Left { shift: false });
    assert_eq!(note.selection().end, "a1\r\n2".len());
}

#[test]
fn the_caret_follows_wrapped_rows() {
    let mut note = editor("one two three four five six\nshort");
    let rows: Vec<_> = texts(&note).into_iter().map(|(_, text)| text).collect();
    assert_eq!(rows, ["one two three four ", "five six", "short"]);
    go(&mut note, Motion::LineEnd, false);
    assert_eq!(caret(&note), (19.0 * 8.0, 24.0));
    edit(&mut note, Edit::Right { shift: false });
    assert_eq!(caret(&note), (8.0, 48.0));
    go(&mut note, Motion::LineStart, false);
    assert_eq!(caret(&note), (0.0, 48.0));
    key(&mut note, NamedKey::Up, Modifiers::NONE);
    go(&mut note, Motion::LineEnd, false);
    key(&mut note, NamedKey::Down, Modifiers::NONE);
    assert_eq!(caret(&note), (8.0 * 8.0, 48.0));
    key(&mut note, NamedKey::Down, Modifiers::NONE);
    assert_eq!(caret(&note), (5.0 * 8.0, 72.0));
    key(&mut note, NamedKey::Up, Modifiers::NONE);
    key(&mut note, NamedKey::Up, Modifiers::NONE);
    assert_eq!(caret(&note), (19.0 * 8.0, 24.0));
    key(&mut note, NamedKey::Up, Modifiers::NONE);
    assert_eq!(note.selection(), 0..0);
    go(&mut note, Motion::TextStart, false);
    key(&mut note, NamedKey::PageDown, Modifiers::SHIFT);
    assert_eq!(note.selected(), Some("one two three four five six\n"));
    key(&mut note, NamedKey::Down, Modifiers::SHIFT);
    assert_eq!(note.selected(), Some(note.text()));
}

#[test]
fn pointers_place_select_and_drag() {
    let mut note = editor("one two three four five six\nshort");
    click(&mut note, 32.0 + 33.0, 30.0, 1);
    assert_eq!(note.selection(), 4..4);
    drag(&mut note, 32.0 + 8.0 * 4.0, 60.0);
    assert_eq!(note.selected(), Some("two three four five"));
    click(&mut note, 32.0 + 50.0, 30.0, 2);
    assert_eq!(note.selected(), Some("two"));
    click(&mut note, 32.0, 54.0, 3);
    assert_eq!(note.selected(), Some("one two three four five six\n"));
    click(&mut note, 220.0, 239.0, 1);
    assert_eq!(note.selection(), 33..33);
}

#[test]
fn the_view_scrolls_to_the_caret_and_with_the_wheel() {
    let text = "줄\n".repeat(50);
    let mut note = editor(&text);
    go(&mut note, Motion::TextEnd, false);
    let (_, y) = caret(&note);
    assert!((0.0..240.0).contains(&y), "{y}");
    let point = Point::new(10.0, 10.0).unwrap();
    let phase = ScrollPhase::None;
    let wheel = WheelEvent::new(point, 0.0, 1.0e6, ScrollUnit::Points, phase, phase).unwrap();
    send(&mut note, Event::Wheel(wheel));
    assert_eq!(texts(&note)[0].0, texts(&editor(&text))[0].0);
}

#[test]
fn the_input_view_lines_up_with_the_painted_row() {
    let mut note = editor("one two three four five six");
    go(&mut note, Motion::TextEnd, false);
    edit(&mut note, mark("하"));
    let view = note.view(area(), &Fixed).unwrap().unwrap();
    let state = note.state().unwrap();
    let marked = state.marked().unwrap().start;
    let x = Fixed.x(view.font, state.text(), marked).unwrap();
    let x = x - view.offset + view.text.x();
    assert_eq!((x, view.text.y()), (32.0 + 8.0 * 8.0, 48.0));
}

#[test]
fn hidden_characters_show_as_marks_and_keep_input_offsets() {
    let mut note = editor("가\t\u{202E}나\u{85}다");
    go(&mut note, Motion::TextEnd, false);
    let state = note.state().unwrap();
    assert_eq!(state.text().len(), note.text().len());
    assert_eq!(state.text(), "가 \u{3000}나\u{A0}다");
    let shown: Vec<_> = texts(&note).into_iter().map(|(_, text)| text).collect();
    assert_eq!(shown, ["가", "<U+202E>", "나", "<U+0085>", "다"]);
}

#[test]
fn a_lone_return_at_the_end_belongs_to_its_line() {
    let mut note = editor("가\r");
    go(&mut note, Motion::TextEnd, false);
    let shown: Vec<_> = texts(&note).into_iter().map(|(_, text)| text).collect();
    assert_eq!(shown, ["가", "<U+000D>"]);
    assert!(note.view(area(), &Fixed).unwrap().is_some());
    note.reload("가\r\n").unwrap();
    assert_eq!(note.selection(), 5..5);
}

#[test]
fn reloading_keeps_the_caret_next_to_the_same_text() {
    let mut note = editor("가나다\n라마바\n사아자");
    key(&mut note, NamedKey::Down, Modifiers::NONE);
    edit(&mut note, Edit::Right { shift: false });
    note.reload("새 줄\n가나다\n라마바\n사아자").unwrap();
    assert_eq!(note.text(), "새 줄\n가나다\n라마바\n사아자");
    let at = note.selection().start;
    assert_eq!(&note.text()[at..at + 3], "마");
    note.undo().unwrap();
    assert_eq!(note.text(), "가나다\n라마바\n사아자");
    let at = note.selection().start;
    assert_eq!(&note.text()[at..at + 3], "마");
}

#[test]
fn limits_leave_the_note_unchanged() {
    assert!(Editor::new(Id(7), "a".repeat((4 << 20) + 1)).is_err());
    let mut note = Editor::new(Id(7), "a\n".repeat(2 << 20)).unwrap();
    let refused = note.event(&Event::Edit(insert("b")), area(), &Fixed);
    assert!(refused.is_err());
    assert_eq!(note.text().len(), 4 << 20);
    assert!(!note.can_undo());
    let refused = note.event(&Event::Edit(mark("b")), area(), &Fixed);
    assert!(refused.is_err());
    assert_eq!(note.state().unwrap().marked(), None);
}

#[test]
fn random_edits_match_a_plain_string_and_a_fresh_layout() {
    let words = [
        "가",
        "나다 ",
        "\n",
        "- 항목",
        "```\n",
        "# ",
        "\t",
        "word ",
        "漢字",
        "e\u{301}",
        "\r\n",
        "\r",
        "\u{301}",
        "\u{200E}",
        "👩\u{200D}💻",
        "긴낱말이계속이어진다",
    ];
    for seed in 0..60 {
        let mut rng = Rng::from_seed(seed);
        let mut note = editor("처음 글\n둘째 줄\n");
        let mut model = note.text().to_owned();
        let mut states = vec![model.clone()];
        for _ in 0..60 {
            let selection = note.selection();
            match rng.below(13) {
                0..=3 => {
                    let word = *rng.pick(&words).unwrap();
                    edit(&mut note, insert(word));
                    let typed = word.replace("\r\n", "\n").replace('\r', "\n");
                    model.replace_range(selection, &typed);
                }
                4 if rng.chance(1, 2) => {
                    for (old, new) in [("", "ㅎ"), ("ㅎ", "하"), ("하", "한")] {
                        let chosen = note.selection();
                        if !model[..chosen.end].ends_with(old) {
                            break;
                        }
                        let from = if old.is_empty() {
                            chosen.start
                        } else {
                            chosen.end - old.len()
                        };
                        retype(&mut note, &[(old, new)]);
                        model.replace_range(from..chosen.end, new);
                        states.push(model.clone());
                    }
                }
                4 => {
                    edit(&mut note, mark("ㅎ"));
                    edit(&mut note, mark("한"));
                    edit(&mut note, insert("한"));
                    model.replace_range(selection, "한");
                }
                5 if !selection.is_empty() => {
                    edit(&mut note, Edit::Backspace);
                    model.replace_range(selection, "");
                }
                6 => {
                    note.undo().unwrap();
                    assert!(states.contains(&note.text().to_owned()));
                    model = note.text().to_owned();
                }
                7 => {
                    note.redo().unwrap();
                    assert!(states.contains(&note.text().to_owned()));
                    model = note.text().to_owned();
                }
                8 => {
                    let places = model.char_indices().map(|(at, _)| at);
                    let places: Vec<_> = places.chain([model.len()]).collect();
                    let at = *rng.pick(&places).unwrap();
                    model.insert_str(at, rng.pick(&words).unwrap());
                    note.reload(&model).unwrap();
                }
                n => {
                    let to = [
                        Motion::WordLeft,
                        Motion::WordRight,
                        Motion::TextStart,
                        Motion::LineEnd,
                    ][n as usize % 4];
                    go(&mut note, to, rng.chance(1, 2));
                }
            }
            assert_eq!(note.text(), model);
            assert!(note.state().is_ok() && note.view(area(), &Fixed).is_ok());
            states.push(model.clone());
            let mut fresh = Editor::new(Id(7), model.clone()).unwrap();
            send(&mut fresh, Event::Focus(true));
            let at_top = |note: &Editor| {
                let list = painted(note);
                let mut texts: Vec<_> = list
                    .commands()
                    .iter()
                    .filter_map(|command| match command {
                        Command::Text { origin, text, .. } => Some((origin.x(), text.clone())),
                        _ => None,
                    })
                    .collect();
                texts.truncate(3);
                texts
            };
            let point = Point::new(10.0, 10.0).unwrap();
            let phase = ScrollPhase::None;
            let up = WheelEvent::new(point, 0.0, 1.0e6, ScrollUnit::Points, phase, phase).unwrap();
            send(&mut note, Event::Wheel(up));
            assert_eq!(at_top(&note), at_top(&fresh));
        }
        while note.can_undo() {
            note.undo().unwrap();
        }
        assert_eq!(note.text(), "처음 글\n둘째 줄\n");
    }
}
