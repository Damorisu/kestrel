use kestrel_proto::{Act, MAX_DETAIL, MAX_WRITING};

pub(crate) fn cut(text: &str, longest: usize) -> (&str, bool) {
    let end = text.floor_char_boundary(longest);
    (text.get(..end).unwrap_or_default(), end < text.len())
}

pub fn picture(c: char) -> char {
    match c {
        '\n' | '\t' => c,
        '\0'..='\u{1f}' => char::from_u32(0x2400 + u32::from(c)).unwrap_or(' '),
        '\u{7f}' => '␡',
        '\u{80}'..='\u{9f}' => char::REPLACEMENT_CHARACTER,
        _ => c,
    }
}

pub fn visible_chars(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    const ESCAPE: char = '\u{1b}';
    let mut chars = text.char_indices().peekable();
    std::iter::from_fn(move || {
        loop {
            let (at, c) = chars.next()?;
            let end = at + c.len_utf8();
            match c {
                ESCAPE => match chars.next_if(|(_, c)| matches!(c, '[' | ']')) {
                    Some((_, '[')) => {
                        while chars.next().is_some_and(|(_, c)| !('@'..='~').contains(&c)) {}
                    }
                    Some(_) => {
                        while let Some((_, c)) = chars.next() {
                            if c == '\u{7}'
                                || c == ESCAPE && chars.next_if(|(_, c)| *c == '\\').is_some()
                            {
                                break;
                            }
                        }
                    }
                    None => {}
                },
                '\r' if matches!(chars.peek(), Some((_, '\n'))) => {}
                '\r' => return Some((end, '\n')),
                _ => return Some((end, picture(c))),
            }
        }
    })
}

pub fn is_key_line(line: &str) -> bool {
    let line = line.trim();
    let coded = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'=');
    !line.is_empty() && line.bytes().all(coded)
}

pub fn prefix(text: &str, longest: usize) -> &str {
    let (text, long) = cut(text, longest);
    if !long {
        return text;
    }
    let mut line = String::new();
    let mut start = 0;
    let mut body = None;
    let mut end = 0;
    for (at, c) in visible_chars(text) {
        if c.is_whitespace() {
            end = at;
        }
        if c == '\n' {
            if is_key_line(&line) {
                body.get_or_insert(start);
            } else {
                body = None;
            }
            line.clear();
            start = at;
        } else {
            line.push(c);
        }
    }
    if let Some(first) = body {
        end = first;
    } else if is_key_line(&line) {
        end = start;
    }
    text.get(..end).unwrap_or_default()
}

pub fn bounded(mut act: Act) -> Act {
    let limit = |text: &mut String, max| {
        if text.len() > max {
            *text = middle(text, max);
        }
    };
    match &mut act {
        Act::Told(text) | Act::Said(text) | Act::Thought(text) => limit(text, MAX_WRITING),
        Act::Trouble(text) | Act::Called { what: text, .. } => limit(text, MAX_DETAIL),
        Act::Returned { text, .. } => limit(text, crate::MAX_OUTPUT),
        Act::Changed { path, patch, .. } => {
            limit(path, MAX_DETAIL);
            limit(patch, MAX_WRITING);
        }
        Act::Asked(_) | Act::Settled { .. } | Act::Turned { .. } => {}
    }
    act
}

pub(crate) fn middle(text: &str, longest: usize) -> String {
    if text.len() <= longest {
        return text.to_owned();
    }
    let room = longest.saturating_sub(64);
    let (head, _) = cut(text, room / 2);
    let head = head.rfind('\n').and_then(|at| head.get(..at));
    let head = head.unwrap_or(cut(text, room / 2).0);
    let from = text.ceil_char_boundary(text.len().saturating_sub(room / 2));
    let tail = text.get(from..).unwrap_or_default();
    let tail = tail.split_once('\n').map_or(tail, |(_, tail)| tail);
    let gone = text.get(head.len()..text.len() - tail.len());
    let gone = gone.map(|gone| gone.strip_prefix('\n').unwrap_or(gone));
    let lines = gone.map_or(0, |gone| gone.lines().count());
    format!("{head}\n… {lines}줄 줄임 …\n{tail}")
}

pub(crate) fn marked(mark: char, text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let lines = text.strip_suffix('\n').unwrap_or(text).split('\n');
    lines.map(|line| format!("{mark}{line}\n")).collect()
}

pub(crate) const OVERWRITES: &str = "이미 있으면 덮어씀\n";
const AROUND: usize = 3;

const NO_NEWLINE: &str = "\\ 끝에 줄바꿈 없음\n";

pub(crate) fn whole(mark: char, text: &str) -> String {
    let ends = text.is_empty() || text.ends_with('\n');
    marked(mark, text) + if ends { "" } else { NO_NEWLINE }
}

pub(crate) fn exchanged(old: &str, new: &str) -> String {
    let side = if old.ends_with('\n') == new.ends_with('\n') {
        marked
    } else {
        whole
    };
    side('-', old) + &side('+', new)
}

pub(crate) fn difference(old: &str, new: &str) -> (u64, u64, String) {
    let different = old.ends_with('\n') != new.ends_with('\n');
    let old: Vec<_> = old.split_inclusive('\n').collect();
    let new: Vec<_> = new.split_inclusive('\n').collect();
    let head = old.iter().zip(&new).take_while(|(old, new)| old == new);
    let head = head.count();
    let (gone, come) = (old.get(head..), new.get(head..));
    let (gone, come) = (gone.unwrap_or_default(), come.unwrap_or_default());
    let tail = gone.iter().rev().zip(come.iter().rev());
    let tail = tail.take_while(|(old, new)| old == new).count();
    let (gone, after) = gone.split_at(gone.len() - tail);
    let (come, _) = come.split_at(come.len() - tail);
    if gone.is_empty() && come.is_empty() {
        return (0, 0, String::new());
    }
    let from = head.saturating_sub(AROUND);
    let before = old.get(from..head).unwrap_or_default();
    let after = after.get(..AROUND.min(after.len())).unwrap_or_default();
    let near = before.len() + after.len();
    let mut patch = String::new();
    if !old.is_empty() {
        let first = |changed: usize| if changed + near == 0 { 0 } else { from + 1 };
        patch = format!(
            "@@ -{},{} +{},{} @@\n",
            first(gone.len()),
            gone.len() + near,
            first(come.len()),
            come.len() + near
        );
    }
    for (mark, lines) in [(' ', before), ('-', gone), ('+', come), (' ', after)] {
        for line in lines {
            patch.push(mark);
            patch.push_str(line);
            if !line.ends_with('\n') {
                patch.push('\n');
                if different {
                    patch.push_str(NO_NEWLINE);
                }
            }
        }
    }
    patch.truncate(patch.trim_end_matches('\n').len());
    (come.len() as u64, gone.len() as u64, patch)
}

#[test]
fn final_newline_counts() {
    assert_eq!(
        difference("a\n", "a"),
        (1, 1, "@@ -1,1 +1,1 @@\n-a\n+a\n\\ 끝에 줄바꿈 없음".into())
    );
    assert!(
        difference("a", "b\n")
            .2
            .contains("-a\n\\ 끝에 줄바꿈 없음\n+b")
    );
    assert!(!difference("a", "b").2.contains("줄바꿈"));
}
