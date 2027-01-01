use kestrel_text::segment::grapheme_indices;
use kestrel_ui::{
    Builder, Command, Edit, EditState, Error, Face, Fixed, Font, MAX_CLIP_DEPTH, MAX_TEXT_BYTES,
    Measure, Point, Rect, Rgba, Size, single_line, visible,
};
use std::ops::Range;

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn u8(&mut self) -> Option<u8> {
        let value = *self.bytes.get(self.pos)?;
        self.pos += 1;
        Some(value)
    }

    fn f64(&mut self) -> f64 {
        match self.u8().unwrap_or(0) % 10 {
            0 => -0.0,
            1 => 0.0,
            2 => f64::NAN,
            3 => f64::INFINITY,
            4 => f64::NEG_INFINITY,
            5 => -0.0625,
            6 => 0.1875,
            7 => -1.5,
            8 => f64::MAX,
            _ => {
                let a = i16::from(self.u8().unwrap_or(0)) - 128;
                let b = i16::from(self.u8().unwrap_or(0));
                f64::from(a) + f64::from(b) / 16.0
            }
        }
    }

    fn color(&mut self) -> Rgba {
        Rgba::new(
            self.u8().unwrap_or(0),
            self.u8().unwrap_or(0),
            self.u8().unwrap_or(0),
            self.u8().unwrap_or(255),
        )
    }

    fn face(&mut self) -> Face {
        match self.u8().unwrap_or(0) % 3 {
            0 => Face::System,
            1 => Face::Emphasis,
            _ => Face::Mono,
        }
    }

    fn text(&mut self) -> String {
        let len = usize::from(self.u8().unwrap_or(0) % 32);
        let end = (self.pos + len).min(self.bytes.len());
        let slice = self.bytes.get(self.pos..end).unwrap_or_default();
        self.pos = end;
        String::from_utf8_lossy(slice).into_owned()
    }
}

fn is_hidden(ch: char) -> bool {
    let code = u32::from(ch);
    code <= 0x001F
        || (0x007F..=0x009F).contains(&code)
        || code == 0x061C
        || code == 0x200E
        || code == 0x200F
        || (0x2028..=0x202E).contains(&code)
        || (0x2066..=0x2069).contains(&code)
}

fn valid_number(token: &str) -> bool {
    if token == "-0.000" {
        return false;
    }
    let unsigned = token.strip_prefix('-').unwrap_or(token);
    let Some((whole, frac)) = unsigned.split_once('.') else {
        return false;
    };
    !whole.is_empty()
        && whole.bytes().all(|b| b.is_ascii_digit())
        && frac.len() == 3
        && frac.bytes().all(|b| b.is_ascii_digit())
}

fn valid_color(token: &str) -> bool {
    let Some(hex) = token.strip_prefix('#') else {
        return false;
    };
    hex.len() == 8
        && hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b))
}

fn unquote(quoted: &str) -> Result<String, String> {
    let inner = quoted
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .ok_or_else(|| "missing quotes".to_string())?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                _ => return Err("invalid escape".into()),
            },
            '"' => return Err("unescaped quote".into()),
            other => out.push(other),
        }
    }
    Ok(out)
}

fn check_snapshot(snapshot: &str, commands: &[Command]) -> Result<(), String> {
    if snapshot.starts_with('\u{FEFF}') || snapshot.contains('\r') || !snapshot.ends_with('\n') {
        return Err("invalid snapshot framing".into());
    }
    let mut lines = snapshot.split('\n');
    let header = lines.next().ok_or("missing header")?;
    let header_parts: Vec<_> = header.split(' ').collect();
    match header_parts.as_slice() {
        ["display", "1", w, h] if valid_number(w) && valid_number(h) => {}
        _ => return Err(format!("bad header: {header}")),
    }
    for command in commands {
        let line = lines.next().ok_or("missing command line")?;
        match command {
            Command::Picture { .. } => {
                let parts: Vec<_> = line.split(' ').collect();
                if !matches!(parts.as_slice(),["picture",x,y,w,h] if [x,y,w,h].into_iter().all(|s|valid_number(s)))
                {
                    return Err(format!("bad picture line: {line}"));
                }
            }
            Command::Fill { .. } => {
                let parts: Vec<_> = line.split(' ').collect();
                match parts.as_slice() {
                    ["fill", x, y, w, h, r, c]
                        if [x, y, w, h, r].into_iter().all(|s| valid_number(s))
                            && valid_color(c) => {}
                    _ => return Err(format!("bad fill line: {line}")),
                }
            }
            Command::Polygon { points, .. } => {
                let parts: Vec<_> = line.split(' ').collect();
                match parts.as_slice() {
                    ["polygon", color, coords @ ..]
                        if valid_color(color)
                            && (3..=16).contains(&points.len())
                            && coords.len() == 2 * points.len()
                            && coords.iter().all(|n| valid_number(n)) => {}
                    _ => return Err(format!("bad polygon line: {line}")),
                }
            }
            Command::Line { .. } => {
                let parts: Vec<_> = line.split(' ').collect();
                match parts.as_slice() {
                    ["line", x1, y1, x2, y2, w, c]
                        if [x1, y1, x2, y2, w].into_iter().all(|s| valid_number(s))
                            && valid_color(c) => {}
                    _ => return Err(format!("bad line line: {line}")),
                }
            }
            Command::Text { text, .. } => {
                let mut rest = line;
                let mut prefix = Vec::with_capacity(6);
                for _ in 0..6 {
                    let (field, tail) = rest.split_once(' ').ok_or("short text line")?;
                    prefix.push(field);
                    rest = tail;
                }
                match prefix.as_slice() {
                    ["text", x, base, face, pt, color]
                        if valid_number(x)
                            && valid_number(base)
                            && matches!(*face, "system" | "emphasis" | "mono")
                            && valid_number(pt)
                            && valid_color(color) => {}
                    _ => return Err(format!("bad text header: {line}")),
                }
                let decoded = unquote(rest)?;
                if decoded != *text || decoded.chars().any(is_hidden) {
                    return Err("decoded text mismatch or hidden char".into());
                }
            }
            Command::PushClip(_) => {
                let parts: Vec<_> = line.split(' ').collect();
                match parts.as_slice() {
                    ["clip", x, y, w, h] if [x, y, w, h].into_iter().all(|s| valid_number(s)) => {}
                    _ => return Err(format!("bad clip line: {line}")),
                }
            }
            Command::PopClip => {
                if line != "pop" {
                    return Err(format!("bad pop line: {line}"));
                }
            }
        }
    }
    if lines.next() != Some("") || lines.next().is_some() {
        return Err("trailing snapshot lines".into());
    }
    Ok(())
}

fn check_text_and_measure(bytes: &[u8]) -> Result<(), String> {
    let text = String::from_utf8_lossy(bytes);
    let cleaned = visible(&text).map_err(|e| format!("visible failed: {e}"))?;
    if cleaned.len() > MAX_TEXT_BYTES || cleaned.chars().any(is_hidden) {
        return Err("visible output violates invariant".into());
    }
    if visible(&cleaned).map_err(|e| e.to_string())? != cleaned {
        return Err("visible not idempotent".into());
    }

    let font = Font::new(Face::System, 13.0).map_err(|e| e.to_string())?;
    let origin = Point::new(0.0, 12.0).map_err(|e| e.to_string())?;
    let color = Rgba::rgb(0, 0, 0);
    let size = Size::new(100.0, 100.0).map_err(|e| e.to_string())?;
    let mut raw_builder = Builder::new(size).map_err(|e| e.to_string())?;
    let raw_push = raw_builder.push(Command::Text {
        origin,
        font,
        color,
        text: text.as_ref().to_string(),
    });
    if text.chars().any(is_hidden) {
        if !matches!(raw_push, Err(Error::Invalid(_))) {
            return Err("raw hidden text accepted".into());
        }
        if raw_builder.finish().is_ok() {
            return Err("finish succeeded after hidden text failure".into());
        }
    } else if raw_push.is_err() || raw_builder.finish().is_err() {
        return Err("clean text rejected".into());
    }

    let sample = bytes.get(..bytes.len().min(128)).unwrap_or_default();
    let short = String::from_utf8_lossy(sample);
    let metrics = Fixed
        .metrics(font, &short)
        .map_err(|e| format!("metrics: {e}"))?;
    let boundaries: Vec<usize> = grapheme_indices(&short)
        .map(|(offset, _)| offset)
        .chain(std::iter::once(short.len()))
        .collect();
    if metrics.width != (boundaries.len() - 1) as f64 * 8.0 {
        return Err("width mismatch".into());
    }
    for offset in 0..=short.len() + 1 {
        let result = Fixed.x(font, &short, offset);
        if boundaries.contains(&offset) {
            let x = result.map_err(|e| format!("valid boundary rejected: {e}"))?;
            let back = Fixed
                .hit(font, &short, x)
                .map_err(|e| format!("hit failed: {e}"))?;
            if back != offset {
                return Err("hit(x(offset)) mismatch".into());
            }
        } else if !matches!(result, Err(Error::Invalid(_))) {
            return Err("invalid offset accepted".into());
        }
    }
    let mut probe = Cursor::new(bytes);
    for _ in 0..8 {
        let x = probe.f64();
        let hit = Fixed.hit(font, &short, x);
        if x.is_finite() {
            let offset = hit.map_err(|e| format!("finite hit failed: {e}"))?;
            if !boundaries.contains(&offset) {
                return Err("hit landed off grapheme boundary".into());
            }
        } else if !matches!(hit, Err(Error::Invalid(_))) {
            return Err("non-finite hit accepted".into());
        }
    }
    Ok(())
}

#[test]
#[ignore]
fn fuzz_display_list() {
    kestrel_base::fuzz::run(
        "display_list",
        &[
            b"",
            b"\x00\x01\x02\x03\x04\x05\x06\x07\x08\x09",
            "\"\\\u{202E}\u{0000}\u{007F}\u{0080}\u{061C}\u{2066}\u{1100}\u{1161}\u{11A8}e\u{0301}"
                .as_bytes(),
            &[4u8; 80],
            &[1, 1, 6, 3, 1, 1, 6, 1, 1, 6],
            &[1, 1, 6, 2],
            &[1, 1, 6, 17],
            &[1, 1, 6, 3, 2, 3, 4, 1],
            b"\x03\x01\x01\x01\x00\x05hello\x04\x00\x01\x02\x05",
        ],
        |bytes| {
            check_text_and_measure(bytes)?;

            let mut cur = Cursor::new(bytes);
            let w = cur.f64();
            let h = cur.f64();
            let size = Size::new(w, h).unwrap_or_else(|_| Size::new(320.0, 200.0).unwrap());
            let mut builder = Builder::new(size).unwrap();
            let mut clean = Builder::new(size).unwrap();
            let mut count = 0usize;
            let mut depth = 0usize;
            let mut failed = false;

            while let Some(op) = cur.u8() {
                if count >= 256 {
                    break;
                }
                let kind = op % 7;
                let (cmd, expected_ok) = match kind {
                    0 => {
                        let rect = Rect::new(cur.f64(), cur.f64(), cur.f64(), cur.f64())
                            .unwrap_or_else(|_| Rect::new(0.0, 0.0, 10.0, 10.0).unwrap());
                        let radius = cur.f64();
                        let max_r = rect.w().min(rect.h()) * 0.5;
                        let ok = radius.is_finite() && radius >= 0.0 && radius <= max_r;
                        (
                            Command::Fill {
                                rect,
                                radius,
                                color: cur.color(),
                            },
                            ok,
                        )
                    }
                    1 => {
                        let from = Point::new(cur.f64(), cur.f64())
                            .unwrap_or_else(|_| Point::new(0.0, 0.0).unwrap());
                        let to = Point::new(cur.f64(), cur.f64())
                            .unwrap_or_else(|_| Point::new(1.0, 1.0).unwrap());
                        let width = cur.f64();
                        let ok = width.is_finite() && width > 0.0;
                        (
                            Command::Line {
                                from,
                                to,
                                width,
                                color: cur.color(),
                            },
                            ok,
                        )
                    }
                    2 | 3 => {
                        let origin = Point::new(cur.f64(), cur.f64())
                            .unwrap_or_else(|_| Point::new(0.0, 12.0).unwrap());
                        let face = cur.face();
                        let pt = 1.0 + f64::from(cur.u8().unwrap_or(12));
                        let font = Font::new(face, pt).unwrap();
                        let raw = cur.text();
                        let text = if kind == 2 {
                            visible(&raw).unwrap()
                        } else {
                            raw
                        };
                        let ok = !text.chars().any(is_hidden);
                        (
                            Command::Text {
                                origin,
                                font,
                                color: cur.color(),
                                text,
                            },
                            ok,
                        )
                    }
                    4 => {
                        let rect = Rect::new(cur.f64(), cur.f64(), cur.f64(), cur.f64())
                            .unwrap_or_else(|_| Rect::new(0.0, 0.0, 20.0, 20.0).unwrap());
                        let ok = depth < MAX_CLIP_DEPTH;
                        (Command::PushClip(rect), ok)
                    }
                    6 => {
                        let len = cur.u8().unwrap_or(0) % 20;
                        let mut points = Vec::new();
                        let mut finite = true;
                        for _ in 0..len {
                            let (x, y) = (cur.f64(), cur.f64());
                            let point = Point::new(x, y);
                            if point.is_ok() != (x.is_finite() && y.is_finite()) {
                                return Err("polygon point diverged from model".into());
                            }
                            match point {
                                Ok(point) => points.push(point),
                                Err(_) => finite = false,
                            }
                        }
                        if !finite {
                            continue;
                        }
                        (
                            Command::Polygon {
                                points,
                                color: cur.color(),
                            },
                            (3..=16).contains(&len),
                        )
                    }
                    _ => {
                        let ok = depth > 0;
                        (Command::PopClip, ok)
                    }
                };

                let result = builder.push(cmd.clone());
                if result.is_ok() != expected_ok {
                    return Err("push result diverged from model".into());
                }
                if result.is_ok() {
                    count += 1;
                    match &cmd {
                        Command::PushClip(_) => depth += 1,
                        Command::PopClip => depth -= 1,
                        _ => {}
                    }
                    clean.push(cmd).map_err(|e| format!("clean push: {e}"))?;
                } else {
                    failed = true;
                }
            }

            for _ in 0..depth {
                builder
                    .push(Command::PopClip)
                    .map_err(|_| "clip depth corrupted after failed push".to_string())?;
                clean
                    .push(Command::PopClip)
                    .map_err(|e| format!("clean pop: {e}"))?;
                count += 1;
            }
            if failed {
                if builder.finish().is_ok() {
                    return Err("finish succeeded after failed push".into());
                }
            } else {
                let list = builder
                    .finish()
                    .map_err(|e| format!("finish failed unexpectedly: {e}"))?;
                if list.commands().len() != count {
                    return Err("command count mismatch".into());
                }
            }

            let clean_list = clean
                .finish()
                .map_err(|e| format!("clean finish failed: {e}"))?;
            let snap = clean_list.snapshot();
            check_snapshot(&snap, clean_list.commands())
        },
    )
    .unwrap();
}

const EDIT_PIECES: &[&str] = &[
    "",
    "a",
    "xy",
    "ㅎ",
    "하",
    "한",
    "한글",
    "\u{1100}",
    "\u{1161}",
    "\u{11A8}",
    "\u{1100}\u{1161}\u{11A8}",
    "e\u{0301}",
    "\u{0301}",
    "\u{1F469}\u{200D}\u{1F4BB}",
    "\u{200D}",
    "\u{1F1F0}",
    "\u{1F1F7}",
    "\u{1F1F0}\u{1F1F7}",
    "\u{200B}",
    "\u{2028}",
    "\u{2029}",
    "\u{202E}",
    "\0",
    "\n",
];

fn edit_piece(cur: &mut Cursor<'_>) -> String {
    let tag = cur.u8().unwrap_or(0);
    if tag < 192 {
        let idx = usize::from(tag) % EDIT_PIECES.len();
        (*EDIT_PIECES.get(idx).unwrap_or(&"")).to_string()
    } else if tag < 252 {
        cur.text()
    } else {
        "a".repeat(MAX_TEXT_BYTES + 1)
    }
}

fn edit_boundaries(text: &str) -> Vec<usize> {
    grapheme_indices(text)
        .map(|(offset, _)| offset)
        .chain(std::iter::once(text.len()))
        .collect()
}

fn pick_range(cur: &mut Cursor<'_>, text: &str) -> Range<usize> {
    let mode = cur.u8().unwrap_or(0) % 3;
    if mode == 1 || text.len() > 256 {
        let max = text.len().saturating_add(3);
        let a = usize::from(cur.u8().unwrap_or(0)) % (max + 1);
        let b = usize::from(cur.u8().unwrap_or(0)) % (max + 1);
        a..b
    } else if mode == 0 {
        let bounds = edit_boundaries(text);
        let a = *bounds
            .get(usize::from(cur.u8().unwrap_or(0)) % bounds.len())
            .unwrap_or(&0);
        let b = *bounds
            .get(usize::from(cur.u8().unwrap_or(0)) % bounds.len())
            .unwrap_or(&0);
        a.min(b)..a.max(b)
    } else {
        let bounds = edit_boundaries(text);
        let a = *bounds
            .get(usize::from(cur.u8().unwrap_or(0)) % bounds.len())
            .unwrap_or(&0);
        let delta = usize::from(cur.u8().unwrap_or(0) % 5);
        a..a.saturating_add(delta)
    }
}

fn check_edit_invariants(state: &EditState) -> Result<(), String> {
    let text = state.text();
    if text.len() > MAX_TEXT_BYTES {
        return Err("edit text exceeds limit".into());
    }
    if text.chars().any(is_hidden) {
        return Err("edit text contains hidden char".into());
    }
    let sel = state.selection();
    if sel.start > sel.end || sel.end > text.len() {
        return Err("selection out of bounds or inverted".into());
    }
    let mark = state.marked();
    if let Some(ref m) = mark
        && (m.start >= m.end || m.end > text.len())
    {
        return Err("marked range empty, inverted, or out of bounds".into());
    }
    let mut sel_start_ok = sel.start == 0 || sel.start == text.len();
    let mut sel_end_ok = sel.end == 0 || sel.end == text.len();
    let mut mark_start_ok = mark
        .as_ref()
        .is_none_or(|m| m.start == 0 || m.start == text.len());
    let mut mark_end_ok = mark
        .as_ref()
        .is_none_or(|m| m.end == 0 || m.end == text.len());
    if !(sel_start_ok && sel_end_ok && mark_start_ok && mark_end_ok) {
        for (offset, _) in grapheme_indices(text) {
            if offset == sel.start {
                sel_start_ok = true;
            }
            if offset == sel.end {
                sel_end_ok = true;
            }
            if let Some(ref m) = mark {
                if offset == m.start {
                    mark_start_ok = true;
                }
                if offset == m.end {
                    mark_end_ok = true;
                }
            }
            if sel_start_ok && sel_end_ok && mark_start_ok && mark_end_ok {
                break;
            }
        }
    }
    if !sel_start_ok || !sel_end_ok {
        return Err("selection off grapheme boundary".into());
    }
    if !mark_start_ok || !mark_end_ok {
        return Err("marked range off grapheme boundary".into());
    }
    Ok(())
}

#[test]
#[ignore]
fn fuzz_edit_state() {
    kestrel_base::fuzz::run(
        "edit_state",
        &[
            b"",
            b"\x00\x03\x00\x01\x00\x04\x00\x05\x00\x02\x05",
            b"\x01\x04\x03\x00\x02\x06\x07\x08\x09\x0a\x0b",
            b"\x0a\x00\x0b\x00\x0c\x01\x0d\x01\x0e\x02\x0f\x03",
            b"\x10\x11\x12\x13\x14\x15\x16\x17\x00\x00\x01\x02\x03\x04\x05\x06\x07\x08",
        ],
        |bytes| {
            let raw_init = String::from_utf8_lossy(bytes);
            let line = raw_init
                .trim_end_matches(['\r', '\n'])
                .replace("\r\n", " ")
                .replace(['\r', '\n', '\t'], " ");
            let expected = (!line.chars().any(is_hidden)).then_some(line);
            if single_line(&raw_init).ok() != expected {
                return Err("pasted text was not turned into one line".into());
            }
            let init_res = EditState::new(&raw_init);
            if raw_init.chars().any(is_hidden) {
                if !matches!(init_res, Err(Error::Invalid(_))) {
                    return Err("hidden EditState::new did not return Invalid".into());
                }
            } else {
                let s = init_res.map_err(|e| format!("valid EditState::new failed: {e}"))?;
                check_edit_invariants(&s)?;
                if s.selection() != (raw_init.len()..raw_init.len()) || s.marked().is_some() {
                    return Err("initial cursor or marked wrong".into());
                }
            }

            let mut cur = Cursor::new(bytes);
            let seed_text = edit_piece(&mut cur);
            let mut state = EditState::new(&seed_text).unwrap_or_default();
            check_edit_invariants(&state)?;

            for _ in 0..128 {
                let Some(op) = cur.u8() else {
                    break;
                };
                let edit = match op % 12 {
                    0 | 1 => {
                        let text = edit_piece(&mut cur);
                        let selected = pick_range(&mut cur, &text);
                        let replace = if cur.u8().unwrap_or(0).is_multiple_of(2) {
                            None
                        } else {
                            Some(pick_range(&mut cur, state.text()))
                        };
                        Edit::Mark {
                            text,
                            selected,
                            replace,
                        }
                    }
                    2 | 3 => {
                        let text = edit_piece(&mut cur);
                        let replace = if cur.u8().unwrap_or(0).is_multiple_of(2) {
                            None
                        } else {
                            Some(pick_range(&mut cur, state.text()))
                        };
                        Edit::Insert { text, replace }
                    }
                    4 => Edit::Unmark,
                    5 => Edit::Cancel,
                    6 => Edit::Select(pick_range(&mut cur, state.text())),
                    7 => Edit::Left {
                        shift: cur.u8().unwrap_or(0) % 2 == 1,
                    },
                    8 => Edit::Right {
                        shift: cur.u8().unwrap_or(0) % 2 == 1,
                    },
                    9 => Edit::Backspace,
                    10 => Edit::Extend(pick_range(&mut cur, state.text()).end),
                    _ => Edit::Delete,
                };

                let before = state.clone();
                let res = state.apply(edit);
                if res.is_err() && state != before {
                    return Err("failed edit mutated state".into());
                }
                check_edit_invariants(&state)?;
            }
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn picture_damage_is_clipped() {
    let rect = Rect::new(10., 20., 60., 40.).unwrap();
    let list = |picture| {
        let mut b = Builder::new(Size::new(50., 80.).unwrap()).unwrap();
        b.push(Command::Picture { rect, picture }).unwrap();
        b.finish().unwrap()
    };
    let p = kestrel_ui::Picture(std::rc::Rc::new(1));
    let first = list(p.clone());
    assert!(first.changes(&list(p)).list().is_empty());
    let second = list(kestrel_ui::Picture(std::rc::Rc::new(2)));
    assert_eq!(
        first.changes(&second).list(),
        &[Rect::new(10., 20., 40., 40.).unwrap()]
    );
    assert!(first.snapshot().contains("picture "));
}
