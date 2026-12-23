#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    Break,
    Continue(String),
    End(usize),
}

fn marker(line: &str) -> Option<(&str, String, &str)> {
    let rest = line.trim_start_matches([' ', '\t']);
    let indent = line.strip_suffix(rest)?;
    let after = |marker: String, rest| Some((indent, marker, rest));
    if let Some(rest) = ["- ", "* ", "+ "].iter().find_map(|m| rest.strip_prefix(m)) {
        let bullet = line.get(indent.len()..indent.len() + 2)?.to_owned();
        for done in ["[ ] ", "[x] ", "[X] "] {
            if let Some(rest) = rest.strip_prefix(done) {
                return after(bullet + "[ ] ", rest);
            }
        }
        return after(bullet, rest);
    }
    if let Some(rest) = rest.strip_prefix("> ") {
        return after("> ".to_owned(), rest);
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let (number, rest) = rest.split_at_checked(digits)?;
    let number: u32 = number.parse().ok().filter(|_| digits < 10)?;
    let tail = [". ", ") "]
        .into_iter()
        .find(|tail| rest.starts_with(tail))?;
    after(format!("{}{tail}", number + 1), rest.strip_prefix(tail)?)
}

pub fn next(before: &str, after: &str) -> Next {
    match marker(before) {
        Some((_, _, "")) if after.is_empty() => Next::End(before.len()),
        Some((indent, marker, text)) if !text.is_empty() => {
            Next::Continue(format!("{indent}{marker}"))
        }
        _ => Next::Break,
    }
}

pub fn is_item(line: &str) -> bool {
    marker(line).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_continue_and_empty_items_end() {
        let go = |text: &str| Next::Continue(text.to_owned());
        for (before, after, expected) in [
            ("- 하나", "", go("- ")),
            ("  * 둘", " 뒤", go("  * ")),
            ("- [x] 끝낸 일", "", go("- [ ] ")),
            ("9. 아홉", "", go("10. ")),
            ("\t2) 둘", "", go("\t3) ")),
            ("> 인용", "", go("> ")),
            ("- ", "", Next::End(2)),
            ("  - [ ] ", "", Next::End(8)),
            ("- ", "남은 글", Next::Break),
            ("보통 글", "", Next::Break),
            ("-붙은 글", "", Next::Break),
            ("2026.12", "", Next::Break),
            ("1234567890. 큰 수", "", Next::Break),
            ("", "", Next::Break),
        ] {
            assert_eq!(next(before, after), expected, "{before:?}");
        }
    }
}
