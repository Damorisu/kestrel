use crate::{Error, Result, measure::is_grapheme_boundary};
use kestrel_sys::apple::{
    InputReply as Reply, InputRequest as Request, NS_NOT_FOUND, Point as SysPoint, Range16,
    Rect as SysRect, Size,
};
use kestrel_text::utf16;
use kestrel_ui::{
    Edit, EditState, Event, Font, Key, KeyEvent, KeyState, Measure, Modifiers, NamedKey as N,
    Point, Rect,
};
use std::ops::Range;

pub struct EditorSnapshot {
    state: EditState,
    font: Font,
    area: Rect,
    baseline: f64,
    scroll: f64,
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
        })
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
fn query(text: &str, r: Range16) -> Result<Range<usize>> {
    bytes(text, r)?
        .filter(|range| {
            is_grapheme_boundary(text, range.start) && is_grapheme_boundary(text, range.end)
        })
        .ok_or(INVALID)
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
            Request::Command(name) => {
                event = command(&name, text.len(), editor.marked())?;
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
                    replace: bytes(text, replacement)?,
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
        if let Some(Event::Edit(edit)) = &event {
            state.clone().apply(edit.clone())?;
        }
        Ok((reply, event))
    }
}
fn command(name: &str, end: usize, marked: bool) -> Result<Option<Event>> {
    let edit = match name {
        "deleteBackward:" | "deleteBackwardByDecomposingPreviousCharacter:" => Edit::Backspace,
        "deleteForward:" => Edit::Delete,
        "moveLeft:" | "moveBackward:" => Edit::Left { shift: false },
        "moveRight:" | "moveForward:" => Edit::Right { shift: false },
        "moveLeftAndModifySelection:" | "moveBackwardAndModifySelection:" => {
            Edit::Left { shift: true }
        }
        "moveRightAndModifySelection:" | "moveForwardAndModifySelection:" => {
            Edit::Right { shift: true }
        }
        "moveToBeginningOfLine:"
        | "moveToLeftEndOfLine:"
        | "moveToBeginningOfParagraph:"
        | "moveToBeginningOfDocument:" => Edit::Select(0..0),
        "moveToEndOfLine:"
        | "moveToRightEndOfLine:"
        | "moveToEndOfParagraph:"
        | "moveToEndOfDocument:" => Edit::Select(end..end),
        "moveToBeginningOfLineAndModifySelection:"
        | "moveToLeftEndOfLineAndModifySelection:"
        | "moveToBeginningOfParagraphAndModifySelection:"
        | "moveToBeginningOfDocumentAndModifySelection:" => Edit::Extend(0),
        "moveToEndOfLineAndModifySelection:"
        | "moveToRightEndOfLineAndModifySelection:"
        | "moveToEndOfParagraphAndModifySelection:"
        | "moveToEndOfDocumentAndModifySelection:" => Edit::Extend(end),
        "selectAll:" => Edit::Select(0..end),
        "cancelOperation:" if marked => Edit::Cancel,
        _ => {
            let key = match name {
                "cancelOperation:" => N::Escape,
                "insertNewline:" => N::Enter,
                "insertTab:" | "insertBacktab:" => N::Tab,
                "moveUp:" => N::Up,
                "moveDown:" => N::Down,
                "pageUp:" | "scrollPageUp:" => N::PageUp,
                "pageDown:" | "scrollPageDown:" => N::PageDown,
                "scrollToBeginningOfDocument:" => N::Home,
                "scrollToEndOfDocument:" => N::End,
                _ => return Ok(None),
            };
            let mods = if name == "insertBacktab:" {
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
            Ime::handle(
                &snapshot(&s)?,
                Request::Command("insertNewline:".into()),
                &Fixed
            )?
            .1,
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
                "moveToBeginningOfLine: moveToLeftEndOfLine: moveToBeginningOfParagraph: moveToBeginningOfDocument:",
                Edit::Select(0..0),
            ),
            (
                "moveToEndOfLine: moveToRightEndOfLine: moveToEndOfParagraph: moveToEndOfDocument:",
                Edit::Select(3..3),
            ),
            (
                "moveToBeginningOfLineAndModifySelection: moveToLeftEndOfLineAndModifySelection:",
                Edit::Extend(0),
            ),
            (
                "moveToBeginningOfParagraphAndModifySelection:",
                Edit::Extend(0),
            ),
            (
                "moveToBeginningOfDocumentAndModifySelection:",
                Edit::Extend(0),
            ),
            (
                "moveToEndOfLineAndModifySelection: moveToRightEndOfLineAndModifySelection:",
                Edit::Extend(3),
            ),
            (
                "moveToEndOfParagraphAndModifySelection: moveToEndOfDocumentAndModifySelection:",
                Edit::Extend(3),
            ),
            ("selectAll:", Edit::Select(0..3)),
            ("cancelOperation:", Edit::Cancel),
        ] {
            for name in names.split_whitespace() {
                assert_eq!(command(name, 3, true)?, Some(Event::Edit(edit.clone())));
            }
        }
        for (name, key, modifiers) in [
            ("cancelOperation:", N::Escape, Modifiers::NONE),
            ("insertNewline:", N::Enter, Modifiers::NONE),
            ("insertTab:", N::Tab, Modifiers::NONE),
            ("insertBacktab:", N::Tab, Modifiers::SHIFT),
            ("moveUp:", N::Up, Modifiers::NONE),
            ("moveDown:", N::Down, Modifiers::NONE),
            ("pageUp:", N::PageUp, Modifiers::NONE),
            ("scrollPageUp:", N::PageUp, Modifiers::NONE),
            ("pageDown:", N::PageDown, Modifiers::NONE),
            ("scrollPageDown:", N::PageDown, Modifiers::NONE),
            ("scrollToBeginningOfDocument:", N::Home, Modifiers::NONE),
            ("scrollToEndOfDocument:", N::End, Modifiers::NONE),
        ] {
            assert_eq!(
                command(name, 3, false)?,
                Some(Event::Key(KeyEvent::new(
                    Key::Named(key),
                    KeyState::Down,
                    false,
                    modifiers
                )?))
            );
        }
        for name in ["noop:", "unknown:"] {
            assert_eq!(command(name, 3, false)?, None);
        }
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
        apply(&mut s, Request::Command("moveLeft:".into()))?;
        assert_eq!(s.selection(), 7..7);
        assert!(s.marked().is_none());
        apply(&mut s, mark("가"))?;
        apply(&mut s, Request::Command("deleteBackward:".into()))?;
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
