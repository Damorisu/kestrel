use crate::{Error, Result, display::MAX_TEXT_BYTES, text::is_hidden};
use kestrel_text::segment::{grapheme_indices, word_indices};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Motion {
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    TextStart,
    TextEnd,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    Mark {
        text: String,
        selected: Range<usize>,
        replace: Option<Range<usize>>,
    },
    Insert {
        text: String,
        replace: Option<Range<usize>>,
    },
    Unmark,
    Cancel,
    Select(Range<usize>),
    Extend(usize),
    Left {
        shift: bool,
    },
    Right {
        shift: bool,
    },
    Move {
        to: Motion,
        shift: bool,
    },
    SelectAll,
    Backspace,
    Delete,
    DeleteTo(Motion),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Snapshot {
    text: String,
    anchor: usize,
    cursor: usize,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct EditState {
    text: String,
    anchor: usize,
    cursor: usize,
    marked: Option<Range<usize>>,
    saved: Option<Snapshot>,
}

impl EditState {
    pub fn new(text: &str) -> Result<Self> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(Error::Limit("edit bytes"));
        }
        if text.chars().any(is_hidden) {
            return Err(Error::Invalid("edit text"));
        }
        let end = text.len();
        Ok(Self {
            text: text.to_string(),
            anchor: end,
            cursor: end,
            marked: None,
            saved: None,
        })
    }

    pub fn view(
        text: String,
        anchor: usize,
        cursor: usize,
        marked: Option<Range<usize>>,
    ) -> Result<Self> {
        let ends = [Some(anchor), Some(cursor)];
        let marks = [
            marked.as_ref().map(|m| m.start),
            marked.as_ref().map(|m| m.end),
        ];
        let mut ends = ends.into_iter().chain(marks).flatten();
        if !ends.all(|end| text.is_char_boundary(end)) {
            return Err(Error::Invalid("edit range"));
        }
        Ok(Self {
            anchor,
            cursor,
            marked: marked.filter(|m| m.start < m.end),
            ..Self::new(&text)?
        })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    pub const fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    pub fn apply(&mut self, edit: Edit) -> Result<()> {
        match edit {
            Edit::Mark {
                text,
                selected,
                replace,
            } => self.apply_mark(&text, selected, replace),
            Edit::Insert { text, replace } => self.apply_insert(&text, replace),
            Edit::Unmark => {
                self.clear_mark();
                Ok(())
            }
            Edit::Cancel => {
                if let Some(snapshot) = self.saved.take() {
                    self.text = snapshot.text;
                    self.anchor = snapshot.anchor;
                    self.cursor = snapshot.cursor;
                }
                self.marked = None;
                Ok(())
            }
            Edit::Select(range) => {
                if !is_grapheme_range(&self.text, &range) {
                    return Err(Error::Invalid("selection range"));
                }
                self.clear_mark();
                self.anchor = range.start;
                self.cursor = range.end;
                Ok(())
            }
            Edit::Extend(cursor) => {
                if !is_grapheme_range(&self.text, &(cursor..cursor)) {
                    return Err(Error::Invalid("selection range"));
                }
                self.clear_mark();
                self.cursor = cursor;
                Ok(())
            }
            Edit::Left { shift } => {
                self.apply_move(false, shift);
                Ok(())
            }
            Edit::Right { shift } => {
                self.apply_move(true, shift);
                Ok(())
            }
            Edit::Move { to, shift } => {
                self.clear_mark();
                self.cursor = self.target(to);
                if !shift {
                    self.anchor = self.cursor;
                }
                Ok(())
            }
            Edit::SelectAll => self.apply(Edit::Select(0..self.text.len())),
            Edit::Backspace => self.apply_delete(true),
            Edit::Delete => self.apply_delete(false),
            Edit::DeleteTo(to) => {
                if self.anchor == self.cursor {
                    self.cursor = self.target(to);
                }
                self.apply_insert("", Some(self.selection()))
            }
        }
    }

    fn target(&self, to: Motion) -> usize {
        match to {
            Motion::WordLeft => word_edge(&self.text, self.cursor, false).unwrap_or(0),
            Motion::WordRight => {
                word_edge(&self.text, self.cursor, true).unwrap_or(self.text.len())
            }
            Motion::LineStart | Motion::TextStart => 0,
            Motion::LineEnd | Motion::TextEnd => self.text.len(),
        }
    }

    fn clear_mark(&mut self) {
        self.marked = None;
        self.saved = None;
    }

    fn apply_move(&mut self, forward: bool, shift: bool) {
        self.clear_mark();
        let step = |offset| {
            if forward {
                next_grapheme(&self.text, offset)
            } else {
                prev_grapheme(&self.text, offset)
            }
        };
        if shift {
            self.cursor = step(self.cursor);
            return;
        }
        let target = if self.anchor != self.cursor {
            if forward {
                self.anchor.max(self.cursor)
            } else {
                self.anchor.min(self.cursor)
            }
        } else {
            step(self.cursor)
        };
        self.anchor = target;
        self.cursor = target;
    }

    fn prepare_splice(
        &self,
        inserted: &str,
        replace: Option<Range<usize>>,
    ) -> Result<(Range<usize>, usize)> {
        if inserted.len() > MAX_TEXT_BYTES {
            return Err(Error::Limit("edit bytes"));
        }
        let target = match replace {
            Some(range) => {
                if !is_grapheme_range(&self.text, &range) {
                    return Err(Error::Invalid("replace range"));
                }
                range
            }
            None => self.marked.clone().unwrap_or_else(|| self.selection()),
        };
        let new_len = spliced_len(self.text.len(), &target, inserted.len())?;
        if inserted.chars().any(is_hidden) {
            return Err(Error::Invalid("edit text"));
        }
        Ok((target, new_len))
    }

    fn apply_mark(
        &mut self,
        inserted: &str,
        selected: Range<usize>,
        replace: Option<Range<usize>>,
    ) -> Result<()> {
        let (target, new_len) = self.prepare_splice(inserted, replace)?;
        if !is_grapheme_range(inserted, &selected) {
            return Err(Error::Invalid("selected range"));
        }
        let new_text = splice_text(&self.text, &target, inserted, new_len)?;
        let new_selection = target.start + selected.start..target.start + selected.end;
        let new_marked = if inserted.is_empty() {
            None
        } else {
            Some(target.start..target.start + inserted.len())
        };
        if !is_grapheme_range(&new_text, &new_selection) {
            return Err(Error::Invalid("grapheme boundary"));
        }
        if let Some(ref mark_range) = new_marked
            && !is_grapheme_range(&new_text, mark_range)
        {
            return Err(Error::Invalid("grapheme boundary"));
        }
        let prev_text = std::mem::replace(&mut self.text, new_text);
        if new_marked.is_none() {
            self.saved = None;
        } else if self.marked.is_none() {
            self.saved = Some(Snapshot {
                text: prev_text,
                anchor: self.anchor,
                cursor: self.cursor,
            });
        }
        self.anchor = new_selection.start;
        self.cursor = new_selection.end;
        self.marked = new_marked;
        Ok(())
    }

    fn apply_insert(&mut self, inserted: &str, replace: Option<Range<usize>>) -> Result<()> {
        let (target, new_len) = self.prepare_splice(inserted, replace)?;
        let new_text = splice_text(&self.text, &target, inserted, new_len)?;
        let cursor = target.start + inserted.len();
        if !is_grapheme_range(&new_text, &(cursor..cursor)) {
            return Err(Error::Invalid("grapheme boundary"));
        }
        self.text = new_text;
        self.anchor = cursor;
        self.cursor = cursor;
        self.clear_mark();
        Ok(())
    }

    fn apply_delete(&mut self, backward: bool) -> Result<()> {
        let sel = self.selection();
        let target = if sel.start < sel.end {
            sel
        } else if backward {
            if sel.start == 0 {
                self.clear_mark();
                return Ok(());
            }
            prev_grapheme(&self.text, sel.start)..sel.start
        } else {
            if sel.end == self.text.len() {
                self.clear_mark();
                return Ok(());
            }
            sel.end..next_grapheme(&self.text, sel.end)
        };
        let new_len = spliced_len(self.text.len(), &target, 0)?;
        let new_text = splice_text(&self.text, &target, "", new_len)?;
        let cursor = target.start;
        if !is_grapheme_range(&new_text, &(cursor..cursor)) {
            return Err(Error::Invalid("grapheme boundary"));
        }
        self.text = new_text;
        self.anchor = cursor;
        self.cursor = cursor;
        self.clear_mark();
        Ok(())
    }
}

fn spliced_len(base_len: usize, range: &Range<usize>, inserted_len: usize) -> Result<usize> {
    let removed = range
        .end
        .checked_sub(range.start)
        .ok_or(Error::Invalid("edit range"))?;
    let kept = base_len
        .checked_sub(removed)
        .ok_or(Error::Invalid("edit range"))?;
    kept.checked_add(inserted_len)
        .filter(|&len| len <= MAX_TEXT_BYTES)
        .ok_or(Error::Limit("edit bytes"))
}

fn splice_text(base: &str, range: &Range<usize>, inserted: &str, new_len: usize) -> Result<String> {
    let prefix = base
        .get(..range.start)
        .ok_or(Error::Invalid("edit range"))?;
    let suffix = base.get(range.end..).ok_or(Error::Invalid("edit range"))?;
    let mut out = String::with_capacity(new_len);
    out.push_str(prefix);
    out.push_str(inserted);
    out.push_str(suffix);
    Ok(out)
}

fn is_grapheme_range(text: &str, range: &Range<usize>) -> bool {
    if range.start > range.end || range.end > text.len() {
        return false;
    }
    let mut start_ok = range.start == 0 || range.start == text.len();
    let mut end_ok = range.end == 0 || range.end == text.len();
    if start_ok && end_ok {
        return true;
    }
    if !text.is_char_boundary(range.start) || !text.is_char_boundary(range.end) {
        return false;
    }
    for (offset, _) in grapheme_indices(text) {
        if offset == range.start {
            start_ok = true;
        }
        if offset == range.end {
            end_ok = true;
        }
        if start_ok && end_ok {
            return true;
        }
        if offset > range.end {
            break;
        }
    }
    start_ok && end_ok
}

pub fn word_edge(text: &str, from: usize, forward: bool) -> Option<usize> {
    let mut words = word_indices(text)
        .filter(|(_, word)| word.contains(char::is_alphanumeric))
        .map(|(at, word)| if forward { at + word.len() } else { at });
    if forward {
        words.find(|&edge| edge > from)
    } else {
        words.take_while(|&edge| edge < from).last()
    }
}

fn prev_grapheme(text: &str, offset: usize) -> usize {
    if offset == 0 {
        return 0;
    }
    let mut prev = 0;
    for (start, _) in grapheme_indices(text) {
        if start >= offset {
            return prev;
        }
        prev = start;
    }
    prev
}

fn next_grapheme(text: &str, offset: usize) -> usize {
    if offset >= text.len() {
        return text.len();
    }
    for (start, _) in grapheme_indices(text) {
        if start > offset {
            return start;
        }
    }
    text.len()
}
