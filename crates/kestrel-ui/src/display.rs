use crate::{Error, Font, Point, Rect, Result, Rgba, Size, text::is_hidden};
use std::fmt::Write as _;

pub const MAX_COMMANDS: usize = 100_000;
pub const MAX_CLIP_DEPTH: usize = 64;
pub const MAX_TEXT_BYTES: usize = 65_536;
pub const MAX_TOTAL_TEXT_BYTES: usize = 4_194_304;

#[derive(Debug, Clone)]
pub struct Picture(pub std::rc::Rc<dyn std::any::Any>);

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        std::rc::Rc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Picture {
        rect: Rect,
        picture: Picture,
    },
    Polygon {
        points: Vec<Point>,
        color: Rgba,
    },
    Fill {
        rect: Rect,
        radius: f64,
        color: Rgba,
    },
    Line {
        from: Point,
        to: Point,
        width: f64,
        color: Rgba,
    },
    Text {
        origin: Point,
        font: Font,
        color: Rgba,
        text: String,
    },
    PushClip(Rect),
    PopClip,
}

#[derive(Debug)]
pub struct Builder {
    size: Size,
    commands: Vec<Command>,
    clips: Vec<Rect>,
    text_bytes: usize,
    failed: Option<Error>,
    reserve: bool,
}

impl Builder {
    pub fn new(size: Size) -> Result<Self> {
        Ok(Self {
            size,
            commands: Vec::new(),
            clips: Vec::new(),
            text_bytes: 0,
            failed: None,
            reserve: true,
        })
    }

    pub fn for_export(size: Size) -> Result<Self> {
        Ok(Self {
            reserve: false,
            ..Self::new(size)?
        })
    }

    pub const fn is_crowded(&self) -> bool {
        self.reserve
            && (self.commands.len() > MAX_COMMANDS / 2
                || self.text_bytes > MAX_TOTAL_TEXT_BYTES / 2)
    }

    pub fn push(&mut self, command: Command) -> Result<()> {
        match self.try_push(command) {
            Ok(()) => Ok(()),
            Err(err) => {
                self.failed.get_or_insert(err);
                Err(err)
            }
        }
    }

    fn try_push(&mut self, command: Command) -> Result<()> {
        if self.commands.len() >= MAX_COMMANDS {
            return Err(Error::Limit("commands"));
        }
        match command {
            Command::Picture { .. } => self.commands.push(command),
            Command::Polygon { ref points, .. } => {
                if !(3..=16).contains(&points.len()) {
                    return Err(Error::Invalid("polygon points"));
                }
                self.commands.push(command);
            }
            Command::Fill {
                rect,
                radius,
                color,
            } => {
                let max_radius = rect.w().min(rect.h()) * 0.5;
                if !radius.is_finite() || radius < 0.0 || radius > max_radius {
                    return Err(Error::Invalid("radius"));
                }
                self.commands.push(Command::Fill {
                    rect,
                    radius,
                    color,
                });
            }
            Command::Line {
                from,
                to,
                width,
                color,
            } => {
                if !width.is_finite() || width <= 0.0 {
                    return Err(Error::Invalid("line width"));
                }
                self.commands.push(Command::Line {
                    from,
                    to,
                    width,
                    color,
                });
            }
            Command::Text {
                origin,
                font,
                color,
                text,
            } => {
                if text.len() > MAX_TEXT_BYTES {
                    return Err(Error::Limit("text bytes"));
                }
                let next_total = self
                    .text_bytes
                    .checked_add(text.len())
                    .filter(|&total| total <= MAX_TOTAL_TEXT_BYTES)
                    .ok_or(Error::Limit("total text bytes"))?;
                if text.chars().any(is_hidden) {
                    return Err(Error::Invalid("text control"));
                }
                self.text_bytes = next_total;
                self.commands.push(Command::Text {
                    origin,
                    font,
                    color,
                    text,
                });
            }
            Command::PushClip(rect) => {
                if self.clips.len() >= MAX_CLIP_DEPTH {
                    return Err(Error::Limit("clip depth"));
                }
                let effective = match self.clips.last() {
                    Some(&current) => current.intersect(rect).unwrap_or(Rect::ZERO),
                    None => rect,
                };
                self.clips.push(effective);
                self.commands.push(Command::PushClip(effective));
            }
            Command::PopClip => {
                if self.clips.pop().is_none() {
                    return Err(Error::Invalid("empty clip stack"));
                }
                self.commands.push(Command::PopClip);
            }
        }
        Ok(())
    }

    pub fn finish(self) -> Result<DisplayList> {
        if let Some(err) = self.failed {
            return Err(err);
        }
        if !self.clips.is_empty() {
            return Err(Error::Invalid("unclosed clip"));
        }
        Ok(DisplayList {
            size: self.size,
            commands: self.commands,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DisplayList {
    size: Size,
    commands: Vec<Command>,
}

impl DisplayList {
    pub const fn size(&self) -> Size {
        self.size
    }

    pub fn commands(&self) -> &[Command] {
        &self.commands
    }

    pub fn snapshot(&self) -> String {
        let mut out = String::new();
        out.push_str("display 1 ");
        push_number(&mut out, self.size.w());
        out.push(' ');
        push_number(&mut out, self.size.h());
        out.push('\n');
        for command in &self.commands {
            match command {
                Command::Fill {
                    rect,
                    radius,
                    color,
                } => {
                    out.push_str("fill ");
                    push_rect(&mut out, *rect);
                    out.push(' ');
                    push_number(&mut out, *radius);
                    out.push(' ');
                    push_color(&mut out, *color);
                    out.push('\n');
                }
                Command::Picture { rect, .. } => {
                    out.push_str("picture ");
                    push_rect(&mut out, *rect);
                    out.push('\n');
                }
                Command::Polygon { points, color } => {
                    out.push_str("polygon ");
                    push_color(&mut out, *color);
                    for p in points {
                        out.push(' ');
                        push_number(&mut out, p.x());
                        out.push(' ');
                        push_number(&mut out, p.y());
                    }
                    out.push('\n');
                }
                Command::Line {
                    from,
                    to,
                    width,
                    color,
                } => {
                    out.push_str("line ");
                    push_number(&mut out, from.x());
                    out.push(' ');
                    push_number(&mut out, from.y());
                    out.push(' ');
                    push_number(&mut out, to.x());
                    out.push(' ');
                    push_number(&mut out, to.y());
                    out.push(' ');
                    push_number(&mut out, *width);
                    out.push(' ');
                    push_color(&mut out, *color);
                    out.push('\n');
                }
                Command::Text {
                    origin,
                    font,
                    color,
                    text,
                } => {
                    out.push_str("text ");
                    push_number(&mut out, origin.x());
                    out.push(' ');
                    push_number(&mut out, origin.y());
                    out.push(' ');
                    out.push_str(font.face().as_str());
                    out.push(' ');
                    push_number(&mut out, font.pt());
                    out.push(' ');
                    push_color(&mut out, *color);
                    out.push(' ');
                    push_quoted(&mut out, text);
                    out.push('\n');
                }
                Command::PushClip(rect) => {
                    out.push_str("clip ");
                    push_rect(&mut out, *rect);
                    out.push('\n');
                }
                Command::PopClip => {
                    out.push_str("pop\n");
                }
            }
        }
        out
    }
}

fn push_rect(out: &mut String, rect: Rect) {
    push_number(out, rect.x());
    out.push(' ');
    push_number(out, rect.y());
    out.push(' ');
    push_number(out, rect.w());
    out.push(' ');
    push_number(out, rect.h());
}

fn push_color(out: &mut String, color: Rgba) {
    let _ = write!(out, "{color}");
}

pub(crate) fn push_number(out: &mut String, value: f64) {
    let start = out.len();
    let _ = write!(out, "{value:.3}");
    if out.get(start..) == Some("-0.000") {
        out.truncate(start);
        out.push_str("0.000");
    }
}

fn push_quoted(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        if matches!(ch, '"' | '\\') {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
}
