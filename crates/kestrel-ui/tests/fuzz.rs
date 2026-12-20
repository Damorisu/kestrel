use kestrel_text::segment::grapheme_indices;
use kestrel_ui::{
    Builder, Command, Error, Face, Fixed, Font, MAX_CLIP_DEPTH, MAX_TEXT_BYTES, Measure, Point,
    Rect, Rgba, Size, visible,
};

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
            Command::Fill { .. } => {
                let parts: Vec<_> = line.split(' ').collect();
                match parts.as_slice() {
                    ["fill", x, y, w, h, r, c]
                        if [x, y, w, h, r].into_iter().all(|s| valid_number(s))
                            && valid_color(c) => {}
                    _ => return Err(format!("bad fill line: {line}")),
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
                let kind = op % 6;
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
