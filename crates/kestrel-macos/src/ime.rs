use crate::{Error, Result, measure::is_grapheme_boundary};
use kestrel_sys::apple::{
    InputReply as Reply, InputRequest as Request, NS_NOT_FOUND, Point as SysPoint, Range16,
    Rect as SysRect, Size,
};
use kestrel_text::utf16;
use kestrel_ui::{
    Edit, EditState, Event, Font, Key, KeyEvent, KeyState, Measure, Modifiers, Motion,
    NamedKey as N, Point, Rect,
};
use std::ops::Range;

pub struct EditorSnapshot {
    state: EditState,
    font: Font,
    area: Rect,
    baseline: f64,
    scroll: f64,
    multiline: bool,
}
impl EditorSnapshot {
    pub fn new(
        state: &EditState,
        font: Font,
        area: Rect,
        baseline: f64,
        scroll: f64,
    ) -> Result<Self> {
        if !baseline.is_finite() || !scroll.is_finite() {
            return Err(Error::Invalid("editor geometry"));
        }
        Ok(Self {
            state: state.clone(),
            font,
            area,
            baseline,
            scroll,
            multiline: false,
        })
    }
    pub fn lines(mut self) -> Self {
        self.multiline = true;
        self
    }
    pub(crate) const fn multiline(&self) -> bool {
        self.multiline
    }
    pub(crate) fn marked(&self) -> bool {
        self.state.marked().is_some()
    }
    pub(crate) fn selected(&self) -> Option<String> {
        let selected = self.state.text().get(self.state.selection())?;
        (!selected.is_empty()).then(|| selected.to_owned())
    }
}

const INVALID: Error = Error::Invalid("input range");
pub(crate) const MISSING: Range16 = Range16 {
    location: NS_NOT_FOUND,
    length: 0,
};

fn units(text: &str, byte: usize) -> Result<usize> {
    utf16::from_utf8_offset(text, byte).ok_or(INVALID)
}
fn native(text: &str, r: Range<usize>) -> Result<Range16> {
    let location = units(text, r.start)?;
    Ok(Range16 {
        location,
        length: units(text, r.end)?.checked_sub(location).ok_or(INVALID)?,
    })
}
fn bytes(text: &str, r: Range16) -> Result<Option<Range<usize>>> {
    r.location.checked_add(r.length).ok_or(INVALID)?;
    if r.location == NS_NOT_FOUND {
        return Ok(None);
    }
    utf16::range_to_utf8(text, r.location, r.length)
        .map(Some)
        .ok_or(INVALID)
}
fn boundaries(text: &str, r: Range16) -> Result<Option<Range<usize>>> {
    match bytes(text, r)? {
        Some(range)
            if is_grapheme_boundary(text, range.start) && is_grapheme_boundary(text, range.end) =>
        {
            Ok(Some(range))
        }
        Some(_) => Err(INVALID),
        None => Ok(None),
    }
}
fn query(text: &str, r: Range16) -> Result<Range<usize>> {
    boundaries(text, r)?.ok_or(INVALID)
}

pub struct Ime;
impl Ime {
    pub fn handle(
        editor: &EditorSnapshot,
        request: Request,
        measure: &dyn Measure,
    ) -> Result<(Reply, Option<Event>)> {
        let state = &editor.state;
        let text = state.text();
        let mut event = None;
        let reply = match request {
            Request::SelectedRange => Reply::SelectedRange(native(text, state.selection())?),
            Request::MarkedRange => Reply::MarkedRange(
                state
                    .marked()
                    .map(|r| native(text, r))
                    .transpose()?
                    .unwrap_or(MISSING),
            ),
            Request::HasMarkedText => Reply::HasMarkedText(editor.marked()),
            Request::ValidAttributes => Reply::None,
            Request::Substring(mut r) => {
                let Some(end) = r.location.checked_add(r.length) else {
                    return Ok((Reply::None, None));
                };
                let Some(length) = end.min(utf16::len(text)).checked_sub(r.location) else {
                    return Ok((Reply::None, None));
                };
                r.length = length;
                match query(text, r).ok().and_then(|range| text.get(range)) {
                    Some(s) => Reply::Substring {
                        text: s.to_owned(),
                        actual: r,
                    },
                    None => Reply::None,
                }
            }
            Request::FirstRect(r) => {
                let start = query(text, r)?.start;
                let m = measure.metrics(editor.font, text)?;
                let x = measure.x(editor.font, text, start)? - editor.scroll + editor.area.x();
                let y = editor.baseline - m.ascent;
                let height = m.ascent + m.descent + m.leading;
                Rect::new(x, y, 1., height)?;
                Reply::FirstRect {
                    screen: SysRect {
                        origin: SysPoint { x, y },
                        size: Size { width: 1., height },
                    },
                    actual: Range16 {
                        location: r.location,
                        length: 0,
                    },
                }
            }
            Request::CharacterIndex(p) => {
                let index = if editor.area.contains(Point::new(p.x, p.y)?) {
                    let x = p.x - editor.area.x() + editor.scroll;
                    units(text, measure.hit(editor.font, text, x)?)?
                } else {
                    NS_NOT_FOUND
                };
                Reply::CharacterIndex(index)
            }
            Request::Command { name, .. } => {
                event = command(&name, editor.marked())?;
                Reply::None
            }
            Request::Unmark => {
                event = Some(Event::Edit(Edit::Unmark));
                Reply::None
            }
            Request::Insert {
                text: value,
                replacement,
            } => {
                event = Some(Event::Edit(Edit::Insert {
                    text: value,
                    replace: boundaries(text, replacement)?,
                }));
                Reply::None
            }
            Request::SetMarked {
                text: value,
                selected,
                replacement,
            } => {
                let selected = bytes(&value, selected)?.unwrap_or(value.len()..value.len());
                event = Some(Event::Edit(Edit::Mark {
                    text: value,
                    selected,
                    replace: bytes(text, replacement)?,
                }));
                Reply::None
            }
        };
        let skip = editor.multiline && matches!(event, Some(Event::Edit(Edit::Insert { .. })));
        if !skip && let Some(Event::Edit(edit)) = &event {
            state.clone().apply(edit.clone())?;
        }
        Ok((reply, event))
    }
}
fn command(name: &str, marked: bool) -> Result<Option<Event>> {
    let (base, shift) = match name.strip_suffix("AndModifySelection:") {
        Some(prefix) => (prefix, true),
        None => match name.strip_suffix(':') {
            Some(prefix) => (prefix, false),
            None => return Ok(None),
        },
    };
    let edit = match (base, shift) {
        ("moveLeft" | "moveBackward", shift) => Edit::Left { shift },
        ("moveRight" | "moveForward", shift) => Edit::Right { shift },
        ("moveToBeginningOfLine" | "moveToLeftEndOfLine" | "moveToBeginningOfParagraph", shift) => {
            Edit::Move {
                to: Motion::LineStart,
                shift,
            }
        }
        ("moveToEndOfLine" | "moveToRightEndOfLine" | "moveToEndOfParagraph", shift) => {
            Edit::Move {
                to: Motion::LineEnd,
                shift,
            }
        }
        ("moveToBeginningOfDocument", shift) => Edit::Move {
            to: Motion::TextStart,
            shift,
        },
        ("moveToEndOfDocument", shift) => Edit::Move {
            to: Motion::TextEnd,
            shift,
        },
        ("moveWordLeft" | "moveWordBackward", shift) => Edit::Move {
            to: Motion::WordLeft,
            shift,
        },
        ("moveWordRight" | "moveWordForward", shift) => Edit::Move {
            to: Motion::WordRight,
            shift,
        },
        ("deleteBackward" | "deleteBackwardByDecomposingPreviousCharacter", false) => {
            Edit::Backspace
        }
        ("deleteForward", false) => Edit::Delete,
        ("deleteWordBackward", false) => Edit::DeleteTo(Motion::WordLeft),
        ("deleteWordForward", false) => Edit::DeleteTo(Motion::WordRight),
        ("deleteToBeginningOfLine" | "deleteToBeginningOfParagraph", false) => {
            Edit::DeleteTo(Motion::LineStart)
        }
        ("deleteToEndOfLine" | "deleteToEndOfParagraph", false) => Edit::DeleteTo(Motion::LineEnd),
        ("selectAll", false) => Edit::SelectAll,
        ("cancelOperation", false) if marked => Edit::Cancel,
        _ => {
            let (key, shift) = match (base, shift) {
                ("cancelOperation", false) => (N::Escape, false),
                ("insertNewline", false) => (N::Enter, false),
                ("insertTab", false) => (N::Tab, false),
                ("insertBacktab", false) => (N::Tab, true),
                ("moveUp", shift) => (N::Up, shift),
                ("moveDown", shift) => (N::Down, shift),
                ("pageUp", shift) => (N::PageUp, shift),
                ("pageDown", shift) => (N::PageDown, shift),
                ("scrollPageUp", false) => (N::PageUp, false),
                ("scrollPageDown", false) => (N::PageDown, false),
                ("scrollToBeginningOfDocument", false) => (N::Home, false),
                ("scrollToEndOfDocument", false) => (N::End, false),
                _ => return Ok(None),
            };
            let mods = if shift {
                Modifiers::SHIFT
            } else {
                Modifiers::NONE
            };
            return Ok(Some(Event::Key(KeyEvent::new(
                Key::Named(key),
                KeyState::Down,
                false,
                mods,
            )?)));
        }
    };
    Ok(Some(Event::Edit(edit)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kestrel_ui::{Face, Fixed};

    fn snapshot(s: &EditState) -> Result<EditorSnapshot> {
        EditorSnapshot::new(
            s,
            Font::new(Face::System, 14.)?,
            Rect::new(10., 0., 200., 22.)?,
            14.,
            4.,
        )
    }
    fn apply(s: &mut EditState, r: Request) -> Result<()> {
        let (_, event) = Ime::handle(&snapshot(s)?, r, &Fixed)?;
        let Some(Event::Edit(edit)) = event else {
            return Err(INVALID);
        };
        Ok(s.apply(edit)?)
    }
    fn mark(text: &str) -> Request {
        Request::SetMarked {
            text: text.into(),
            selected: MISSING,
            replacement: MISSING,
        }
    }
    fn pressed(name: &str) -> Request {
        let name = name.to_owned();
        let by_hand = true;
        Request::Command { name, by_hand }
    }
    fn range(location: usize, length: usize) -> Range16 {
        Range16 { location, length }
    }
    #[test]
    fn hangul_commit_and_explicit_replacement() -> Result<()> {
        let mut s = EditState::new("𐐀")?;
        apply(&mut s, mark("ㅎ"))?;
        apply(&mut s, mark("하"))?;
        apply(&mut s, mark("한"))?;
        let e = snapshot(&s)?;
        assert!(
            Ime::handle(&e, Request::MarkedRange, &Fixed)?.0 == Reply::MarkedRange(range(2, 1))
        );
        assert!(
            Ime::handle(&e, Request::SelectedRange, &Fixed)?.0 == Reply::SelectedRange(range(3, 0))
        );
        apply(
            &mut s,
            Request::Insert {
                text: "한".into(),
                replacement: MISSING,
            },
        )?;
        assert_eq!(s.text(), "𐐀한");
        assert!(s.marked().is_none());
        assert_eq!(
            Ime::handle(&snapshot(&s)?, pressed("insertNewline:"), &Fixed)?.1,
            Some(Event::Key(KeyEvent::new(
                Key::Named(N::Enter),
                KeyState::Down,
                false,
                Modifiers::NONE
            )?))
        );
        apply(&mut s, mark("글"))?;
        apply(
            &mut s,
            Request::Insert {
                text: "나".into(),
                replacement: range(0, 2),
            },
        )?;
        assert_eq!(s.text(), "나한글");
        Ok(())
    }
    #[test]
    fn invalid_ranges_are_atomic_and_queries_clip() -> Result<()> {
        let mut s = EditState::new("𐐀a\u{301}")?;
        apply(&mut s, mark("가"))?;
        let original = s.clone();
        for replacement in [
            range(1, 0),
            range(3, 0),
            range(6, 0),
            range(2, usize::MAX),
            range(usize::MAX, 0),
        ] {
            let rejected = apply(
                &mut s,
                Request::Insert {
                    text: "synthetic-line".into(),
                    replacement,
                },
            );
            assert!(rejected.is_err_and(|e| !e.to_string().contains("synthetic")));
            assert_eq!(s, original);
        }
        assert!(
            apply(
                &mut s,
                Request::SetMarked {
                    text: "𐐀".into(),
                    selected: range(1, 0),
                    replacement: MISSING
                }
            )
            .is_err()
        );
        assert_eq!(s, original);
        let e = snapshot(&s)?;
        for r in [range(1, 0), range(3, 0), range(6, 0), range(2, usize::MAX)] {
            assert!(Ime::handle(&e, Request::Substring(r), &Fixed)?.0 == Reply::None);
            assert!(Ime::handle(&e, Request::FirstRect(r), &Fixed).is_err());
        }
        assert!(
            Ime::handle(&e, Request::Substring(range(4, 99)), &Fixed)?.0
                == Reply::Substring {
                    text: "가".into(),
                    actual: range(4, 1)
                }
        );
        assert!(
            Ime::handle(&e, Request::CharacterIndex(SysPoint::default()), &Fixed)?.0
                == Reply::CharacterIndex(NS_NOT_FOUND)
        );
        Ok(())
    }
    #[test]
    fn selector_table() -> Result<()> {
        for (names, edit) in [
            (
                "deleteBackward: deleteBackwardByDecomposingPreviousCharacter:",
                Edit::Backspace,
            ),
            ("deleteForward:", Edit::Delete),
            ("moveLeft: moveBackward:", Edit::Left { shift: false }),
            ("moveRight: moveForward:", Edit::Right { shift: false }),
            (
                "moveLeftAndModifySelection: moveBackwardAndModifySelection:",
                Edit::Left { shift: true },
            ),
            (
                "moveRightAndModifySelection: moveForwardAndModifySelection:",
                Edit::Right { shift: true },
            ),
            (
                "moveToBeginningOfLine: moveToLeftEndOfLine: moveToBeginningOfParagraph:",
                Edit::Move {
                    to: Motion::LineStart,
                    shift: false,
                },
            ),
            (
                "moveToEndOfLine: moveToRightEndOfLine: moveToEndOfParagraph:",
                Edit::Move {
                    to: Motion::LineEnd,
                    shift: false,
                },
            ),
            (
                "moveToBeginningOfDocument:",
                Edit::Move {
                    to: Motion::TextStart,
                    shift: false,
                },
            ),
            (
                "moveToEndOfDocument:",
                Edit::Move {
                    to: Motion::TextEnd,
                    shift: false,
                },
            ),
            (
                "moveWordLeft: moveWordBackward:",
                Edit::Move {
                    to: Motion::WordLeft,
                    shift: false,
                },
            ),
            (
                "moveWordRight: moveWordForward:",
                Edit::Move {
                    to: Motion::WordRight,
                    shift: false,
                },
            ),
            (
                "moveToBeginningOfLineAndModifySelection: moveToLeftEndOfLineAndModifySelection: moveToBeginningOfParagraphAndModifySelection:",
                Edit::Move {
                    to: Motion::LineStart,
                    shift: true,
                },
            ),
            (
                "moveToEndOfLineAndModifySelection: moveToRightEndOfLineAndModifySelection: moveToEndOfParagraphAndModifySelection:",
                Edit::Move {
                    to: Motion::LineEnd,
                    shift: true,
                },
            ),
            (
                "moveToBeginningOfDocumentAndModifySelection:",
                Edit::Move {
                    to: Motion::TextStart,
                    shift: true,
                },
            ),
            (
                "moveToEndOfDocumentAndModifySelection:",
                Edit::Move {
                    to: Motion::TextEnd,
                    shift: true,
                },
            ),
            (
                "moveWordLeftAndModifySelection: moveWordBackwardAndModifySelection:",
                Edit::Move {
                    to: Motion::WordLeft,
                    shift: true,
                },
            ),
            (
                "moveWordRightAndModifySelection: moveWordForwardAndModifySelection:",
                Edit::Move {
                    to: Motion::WordRight,
                    shift: true,
                },
            ),
            ("deleteWordBackward:", Edit::DeleteTo(Motion::WordLeft)),
            ("deleteWordForward:", Edit::DeleteTo(Motion::WordRight)),
            (
                "deleteToBeginningOfLine: deleteToBeginningOfParagraph:",
                Edit::DeleteTo(Motion::LineStart),
            ),
            (
                "deleteToEndOfLine: deleteToEndOfParagraph:",
                Edit::DeleteTo(Motion::LineEnd),
            ),
            ("selectAll:", Edit::SelectAll),
            ("cancelOperation:", Edit::Cancel),
        ] {
            for name in names.split_whitespace() {
                assert_eq!(
                    command(name, true)?,
                    Some(Event::Edit(edit.clone())),
                    "{name}"
                );
            }
        }
        for (name, key, modifiers) in [
            ("cancelOperation:", N::Escape, Modifiers::NONE),
            ("insertNewline:", N::Enter, Modifiers::NONE),
            ("insertTab:", N::Tab, Modifiers::NONE),
            ("insertBacktab:", N::Tab, Modifiers::SHIFT),
            ("moveUp:", N::Up, Modifiers::NONE),
            ("moveDown:", N::Down, Modifiers::NONE),
            ("moveUpAndModifySelection:", N::Up, Modifiers::SHIFT),
            ("moveDownAndModifySelection:", N::Down, Modifiers::SHIFT),
            ("pageUp:", N::PageUp, Modifiers::NONE),
            ("scrollPageUp:", N::PageUp, Modifiers::NONE),
            ("pageDown:", N::PageDown, Modifiers::NONE),
            ("scrollPageDown:", N::PageDown, Modifiers::NONE),
            ("pageUpAndModifySelection:", N::PageUp, Modifiers::SHIFT),
            ("pageDownAndModifySelection:", N::PageDown, Modifiers::SHIFT),
            ("scrollToBeginningOfDocument:", N::Home, Modifiers::NONE),
            ("scrollToEndOfDocument:", N::End, Modifiers::NONE),
        ] {
            assert_eq!(
                command(name, false)?,
                Some(Event::Key(KeyEvent::new(
                    Key::Named(key),
                    KeyState::Down,
                    false,
                    modifiers
                )?)),
                "{name}"
            );
        }
        for name in [
            "noop:",
            "unknown:",
            "moveLeft",
            "selectAllAndModifySelection:",
            "deleteWordBackwardAndModifySelection:",
            "insertNewlineAndModifySelection:",
            "scrollPageUpAndModifySelection:",
        ] {
            assert_eq!(command(name, false)?, None, "{name}");
        }
        Ok(())
    }

    #[test]
    fn multiline_snapshot_skips_insert_dry_run_but_keeps_range_and_mark_checks() -> Result<()> {
        let s = EditState::new("𐐀a\u{301}")?;
        let multi = snapshot(&s)?.lines();
        assert_eq!(
            Ime::handle(
                &multi,
                Request::Insert {
                    text: "첫 줄\n둘째 줄\t끝".into(),
                    replacement: range(0, 2),
                },
                &Fixed
            )?
            .1,
            Some(Event::Edit(Edit::Insert {
                text: "첫 줄\n둘째 줄\t끝".into(),
                replace: Some(0..4),
            }))
        );
        for bad in [range(1, 0), range(3, 0), range(5, 0), range(2, usize::MAX)] {
            assert!(
                Ime::handle(
                    &multi,
                    Request::Insert {
                        text: "ok\nline".into(),
                        replacement: bad,
                    },
                    &Fixed
                )
                .is_err()
            );
        }
        assert!(
            Ime::handle(
                &multi,
                Request::SetMarked {
                    text: "a\nb".into(),
                    selected: MISSING,
                    replacement: MISSING,
                },
                &Fixed
            )
            .is_err()
        );
        assert!(
            Ime::handle(
                &multi,
                Request::SetMarked {
                    text: "𐐀".into(),
                    selected: range(1, 0),
                    replacement: MISSING,
                },
                &Fixed
            )
            .is_err()
        );
        assert!(
            Ime::handle(
                &multi,
                Request::SetMarked {
                    text: "한".into(),
                    selected: MISSING,
                    replacement: MISSING,
                },
                &Fixed
            )
            .is_ok()
        );
        Ok(())
    }

    #[test]
    fn consecutive_marks_and_edit_commands() -> Result<()> {
        let mut s = EditState::new("𐐀")?;
        for t in ["ㅎ", "하", "한"] {
            apply(&mut s, mark(t))?;
        }
        apply(
            &mut s,
            Request::Insert {
                text: "한".into(),
                replacement: MISSING,
            },
        )?;
        apply(&mut s, mark("ㄱ"))?;
        assert_eq!(s.text(), "𐐀한ㄱ");
        assert_eq!(s.marked(), Some(7..10));
        apply(&mut s, pressed("moveLeft:"))?;
        assert_eq!(s.selection(), 7..7);
        assert!(s.marked().is_none());
        apply(&mut s, mark("가"))?;
        apply(&mut s, pressed("deleteBackward:"))?;
        assert_eq!(s.text(), "𐐀한ㄱ");
        assert!(s.marked().is_none());
        Ok(())
    }
    #[test]
    fn relative_selection_and_limit() -> Result<()> {
        let mut s = EditState::new("a")?;
        apply(
            &mut s,
            Request::SetMarked {
                text: "𐐀한".into(),
                selected: range(2, 1),
                replacement: MISSING,
            },
        )?;
        assert_eq!(s.selection(), 5..8);
        apply(&mut s, Request::Unmark)?;
        apply(
            &mut s,
            Request::Insert {
                text: "x".repeat(65536 - 5),
                replacement: MISSING,
            },
        )?;
        assert_eq!(s.text().len(), 65536);
        let e = snapshot(&s)?;
        assert!(Ime::handle(&e, mark("x"), &Fixed).is_err());
        assert!(
            Ime::handle(
                &e,
                Request::Insert {
                    text: "x".into(),
                    replacement: MISSING
                },
                &Fixed
            )
            .is_err()
        );
        Ok(())
    }
}
