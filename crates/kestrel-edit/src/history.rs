use std::collections::VecDeque;

const MAX_BYTES: usize = 16 << 20;
const MAX_CHANGES: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub anchor: usize,
    pub cursor: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub at: usize,
    pub removed: String,
    pub inserted: String,
    pub before: Place,
    pub after: Place,
}

impl Change {
    fn len(&self) -> usize {
        self.removed.len() + self.inserted.len()
    }

    fn absorb(&mut self, next: &Self) -> bool {
        let end = self.at + self.inserted.len();
        let typing = self.removed.is_empty() || !self.inserted.is_empty();
        let composed = is_hangul(&next.removed) && is_hangul(&next.inserted);
        let typed = next.removed.is_empty() || composed;
        let erased = self.inserted.is_empty() && next.inserted.is_empty();
        if typing && typed && next.at >= self.at && next.at + next.removed.len() == end {
            let ended = self.inserted.ends_with(char::is_whitespace);
            let starts = !next.inserted.starts_with(char::is_whitespace);
            if next.inserted.contains('\n') || ended && starts {
                return false;
            }
            self.inserted.truncate(next.at - self.at);
            self.inserted.push_str(&next.inserted);
        } else if erased && next.at + next.removed.len() == self.at {
            self.removed.insert_str(0, &next.removed);
            self.at = next.at;
        } else if erased && next.at == self.at {
            self.removed.push_str(&next.removed);
        } else {
            return false;
        }
        self.after = next.after;
        true
    }
}

fn is_hangul(text: &str) -> bool {
    let hangul = |c: char| matches!(c, '\u{1100}'..='\u{11FF}' | '\u{3131}'..='\u{318E}' | '\u{A960}'..='\u{A97C}' | '\u{AC00}'..='\u{D7FB}');
    !text.is_empty() && text.chars().all(hangul)
}

#[derive(Debug, Default)]
pub struct History {
    done: VecDeque<Change>,
    undone: Vec<Change>,
    bytes: usize,
    open: bool,
}

impl History {
    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn record(&mut self, change: Change) {
        self.bytes -= self.undone.drain(..).map(|c| c.len()).sum::<usize>();
        let joined = self
            .done
            .back_mut()
            .filter(|_| self.open)
            .is_some_and(|last| {
                let before = last.len();
                let joined = last.absorb(&change);
                self.bytes = self.bytes - before + last.len();
                joined
            });
        if !joined {
            self.bytes += change.len();
            self.done.push_back(change);
        }
        self.open = true;
        while self.bytes > MAX_BYTES || self.done.len() > MAX_CHANGES {
            let Some(oldest) = self.done.pop_front() else {
                break;
            };
            self.bytes -= oldest.len();
        }
    }

    pub fn step(&mut self, back: bool) -> Option<Change> {
        self.open = false;
        if back {
            let change = self.done.pop_back()?;
            self.undone.push(change.clone());
            Some(change)
        } else {
            let change = self.undone.pop()?;
            self.done.push_back(change.clone());
            Some(change)
        }
    }

    pub fn can(&self, back: bool) -> bool {
        if back {
            !self.done.is_empty()
        } else {
            !self.undone.is_empty()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kept_size_matches_the_steps_after_joining() {
        let mut history = History::default();
        let place = |at| Place {
            anchor: at,
            cursor: at,
        };
        let mut at = 0;
        for turn in 0..60 {
            let steps = [
                ("", "ㅎ"),
                ("ㅎ", "하"),
                ("하", "한"),
                ("한", ""),
                ("", "a"),
                ("", " "),
            ];
            for (removed, inserted) in steps {
                let from = at - removed.len();
                history.record(Change {
                    at: from,
                    removed: removed.to_owned(),
                    inserted: inserted.to_owned(),
                    before: place(at),
                    after: place(from + inserted.len()),
                });
                at = from + inserted.len();
            }
            if turn % 7 == 0 {
                at = history.step(true).unwrap().before.cursor;
            }
            let steps = history.done.iter().chain(&history.undone);
            assert_eq!(history.bytes, steps.map(Change::len).sum::<usize>());
        }
    }
}
