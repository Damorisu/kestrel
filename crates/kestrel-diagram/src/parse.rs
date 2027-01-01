use super::{
    Access, Diagram, Dir, Edge, Event, Kind, MAX_BYTES, MAX_DEPTH, MAX_EDGES, MAX_NODES, Node,
    ROOT, Result, Shape, Stroke, Tip, Trouble, Why,
};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
const LINE_COST: usize = 64;

fn tail(s: &str, n: usize) -> &str {
    s.get(n..).unwrap_or_default()
}
fn head(s: &str, n: usize) -> &str {
    s.get(..n).unwrap_or_default()
}
fn entity(s: &str) -> Option<char> {
    match s {
        "quot" => Some('"'),
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "semi" => Some(';'),
        "colon" => Some(':'),
        "num" => Some('#'),
        "lpar" => Some('('),
        "rpar" => Some(')'),
        _ => char::from_u32(if let Some(x) = s.strip_prefix('x') {
            u32::from_str_radix(x, 16).ok()?
        } else {
            s.parse().ok()?
        }),
    }
}
fn label(s: &str) -> String {
    let mut s = s.trim();
    s = s
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(s);
    let mut md = String::new();
    if let Some(inner) = s.strip_prefix('`').and_then(|s| s.strip_suffix('`')) {
        md.push_str(inner);
        for mark in ["**", "__", "*", "_"] {
            let mut out = String::new();
            let mut rest = md.as_str();
            while let Some((before, r)) = rest.split_once(mark) {
                let Some((body, after)) = r.split_once(mark) else {
                    break;
                };
                out.push_str(before);
                out.push_str(body);
                rest = after;
            }
            out.push_str(rest);
            md = out;
        }
        s = &md;
    }
    let mut out = String::new();
    while let Some(mut c) = s.chars().next() {
        if c == '<'
            && let Some(tag) = ["<br>", "<br/>", "<br />"]
                .iter()
                .find(|t| head(s, t.len()).eq_ignore_ascii_case(t))
        {
            out.push('\n');
            s = tail(s, tag.len());
            continue;
        }
        if let Some(r) = s.strip_prefix("\\n") {
            out.push('\n');
            s = r;
            continue;
        }
        s = tail(s, c.len_utf8());
        if matches!(c, '#' | '&')
            && let Some(n) = s.bytes().take(16).position(|b| b == b';')
            && let Some(v) = entity(head(s, n).trim_start_matches('#'))
        {
            c = v;
            s = tail(s, n + 1);
        }
        if c == '\t' {
            out.push(' ')
        } else if kestrel_ui::is_hidden(c) || matches!(c, '\u{fffe}' | '\u{ffff}') {
            let _ = write!(out, "<U+{:04X}>", u32::from(c));
        } else {
            out.push(c)
        }
    }
    out
}
fn direction(s: &str) -> Result<Dir> {
    match s {
        "TB" | "TD" | "v" => Ok(Dir::Down),
        "BT" | "^" => Ok(Dir::Up),
        "LR" | ">" => Ok(Dir::Right),
        "RL" | "<" => Ok(Dir::Left),
        _ => Err(Why::Syntax),
    }
}
fn words(s: &str) -> (&str, &str) {
    s.split_once(char::is_whitespace)
        .map_or((s, ""), |(a, b)| (a, b.trim()))
}
fn split(s: &str, separator: Option<char>, joins: bool) -> impl Iterator<Item = &str> {
    let mut quote = false;
    let mut code = None;
    let mut end = 0;
    let mut depth = 0_usize;
    let mut piped = false;
    s.split(move |c: char| {
        let start = end;
        end += c.len_utf8();
        match c {
            '"' => quote = !quote,
            '[' | '(' | '{' if !quote => depth += 1,
            ']' | ')' | '}' if !quote => depth = depth.saturating_sub(1),
            '|' if !quote => piped = !piped,
            _ => {}
        }
        if matches!(c, '&' | '#') {
            code = Some((c, end))
        } else if Some(c) == separator {
            let is_text = !joins || depth > 0 || piped;
            let coded = code.take().is_some_and(|(mark, from)| {
                let name = s.get(from..start).unwrap_or_default();
                let is_named = name.parse::<u32>().is_err() && entity(name).is_some();
                c == ';' && (mark == '#' || is_text || is_named)
            });
            return !quote && !coded;
        } else if !c.is_ascii_alphanumeric() {
            code = None
        }
        false
    })
}
struct Parser<'a> {
    diagram: Diagram,
    ids: HashMap<&'a str, usize>,
    stack: Vec<(usize, usize)>,
    frames: Vec<&'a str>,
    period: Option<usize>,
    section: usize,
    number: Option<(i64, i64)>,
    fixed: HashSet<usize>,
    links: HashSet<&'a str>,
    expanded: usize,
    bands: usize,
}
fn described(s: &str) -> Option<&str> {
    let text = s.strip_prefix("accDescr")?;
    text.trim_start().strip_prefix('{')
}
pub fn read(text: &str) -> std::result::Result<Diagram, Trouble> {
    if text.len() > MAX_BYTES {
        return Err(Trouble {
            line: Some(1 + text.bytes().take(MAX_BYTES).filter(|b| *b == b'\n').count()),
            why: Why::TooLong,
        });
    }
    let mut p = Parser {
        diagram: Diagram {
            kind: Kind::Flowchart,
            title: None,
            nodes: vec![],
            edges: vec![],
            events: vec![],
            dir: Dir::Down,
        },
        ids: HashMap::new(),
        stack: vec![],
        frames: vec![],
        period: None,
        section: ROOT,
        number: None,
        fixed: HashSet::new(),
        links: HashSet::new(),
        expanded: 0,
        bands: 0,
    };
    let mut header = false;
    let mut started = false;
    let mut skip: Option<(&str, usize)> = None;
    let mut line = 1;
    for (i, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        line = i + 1;
        let err = |why| Trouble {
            line: Some(line),
            why,
        };
        let mut s = raw.trim();
        if let Some((end, _)) = skip {
            let Some((_, rest)) = s.split_once(end) else {
                continue;
            };
            s = rest.trim_start();
            s = match s.strip_prefix(';') {
                Some(more) => more.trim_start(),
                None if s.is_empty() => s,
                None => return Err(err(Why::Syntax)),
            };
            skip = None
        }
        if s.is_empty() {
            continue;
        }
        if header {
            if s == "---" {
                header = false
            } else if let Some(t) = raw.strip_prefix("title:") {
                p.diagram.title = Some(label(t))
            }
            continue;
        }
        if s.starts_with("%%") {
            let opened = s.matches('{').count() > s.matches('}').count();
            if s.starts_with("%%{") && !s.contains("}%%") && opened {
                skip = Some(("}%%", line))
            }
            continue;
        }
        if !started && s == "---" {
            header = true;
            continue;
        }
        let indent = raw.chars().take_while(|c| c.is_whitespace()).count();
        let separate = if started {
            matches!(p.diagram.kind, Kind::Flowchart | Kind::Sequence)
        } else {
            !matches!(words(s).0, "mindmap" | "timeline")
        };
        let joins = if started {
            p.diagram.kind == Kind::Flowchart
        } else {
            !s.starts_with("sequenceDiagram")
        };
        let mut left = Some(s);
        while let Some(s) = left.take() {
            let mut next = 0;
            for part in split(s, separate.then_some(';'), joins) {
                let from = next;
                next += part.len() + 1;
                if let Some(text) = described(part.trim_start()) {
                    let start = from + part.len() - text.len();
                    let Some((_, rest)) = tail(s, start).split_once('}') else {
                        skip = Some(("}", line));
                        break;
                    };
                    let rest = rest.trim_start();
                    left = rest.strip_prefix(';').filter(|_| separate);
                    if left.is_none() && !rest.is_empty() {
                        return Err(err(Why::Syntax));
                    }
                    break;
                }
                let s = part.trim();
                if s.is_empty() {
                    continue;
                }
                let (key, arg) = words(s);
                if !started {
                    started = true;
                    p.diagram.kind = match key {
                        "flowchart" | "graph" => Kind::Flowchart,
                        "sequenceDiagram" => Kind::Sequence,
                        "mindmap" => Kind::Mindmap,
                        "timeline" => Kind::Timeline,
                        _ => return Err(err(Why::Unsupported)),
                    };
                    if p.diagram.kind == Kind::Timeline {
                        p.diagram.dir = Dir::Right
                    }
                    if !arg.is_empty() {
                        if p.diagram.kind != Kind::Flowchart
                            && !(p.diagram.kind == Kind::Timeline && matches!(arg, "TD" | "LR"))
                        {
                            return Err(err(Why::Syntax));
                        }
                        p.diagram.dir = direction(arg).map_err(err)?
                    }
                    continue;
                }
                if matches!(key, "accTitle" | "accDescr")
                    || p.diagram.kind == Kind::Flowchart
                        && matches!(key, "style" | "classDef" | "class" | "linkStyle" | "click")
                    || ["accTitle:", "accDescr:", ":::", "::icon("]
                        .iter()
                        .any(|k| s.starts_with(k))
                {
                    continue;
                }
                match p.diagram.kind {
                    Kind::Flowchart => p.flow(s, key, arg),
                    Kind::Sequence => p.sequence(s, key, arg),
                    Kind::Mindmap => p.mind(s, indent),
                    Kind::Timeline => p.time(s, key, arg),
                }
                .map_err(err)?;
            }
        }
    }
    let open = !p.frames.is_empty() || p.diagram.kind == Kind::Flowchart && !p.stack.is_empty();
    if open || skip.is_some() {
        return Err(Trouble {
            line: Some(skip.map_or(line, |(_, from)| from)),
            why: Why::Syntax,
        });
    }
    if p.diagram.nodes.iter().all(|n| n.shape == Shape::Band) {
        return Err(Trouble {
            line: Some(line),
            why: Why::Empty,
        });
    }
    Ok(p.diagram)
}
impl<'a> Parser<'a> {
    fn parent(&self) -> usize {
        self.stack.last().map_or(ROOT, |t| t.1)
    }
    fn add(&mut self, text: String, shape: Shape, parent: usize) -> Result<usize> {
        let id = self.diagram.nodes.len();
        if shape == Shape::Band {
            self.bands += 1;
        } else if id - self.bands >= MAX_NODES {
            return Err(Why::TooMany);
        }
        self.diagram.nodes.push(Node {
            text,
            shape,
            parent,
            dir: None,
        });
        Ok(id)
    }
    fn named(&mut self, key: &'a str, desc: Option<(Shape, String)>) -> Result<usize> {
        if key.is_empty() || key == "end" {
            return Err(Why::Syntax);
        }
        if let Some(&id) = self.ids.get(key) {
            let parent = self.parent();
            let n = self.diagram.nodes.edit(id)?;
            if n.parent == ROOT && !self.fixed.contains(&id) && n.shape != Shape::Group {
                n.parent = parent;
            }
            if let Some((shape, text)) = desc {
                if n.shape == Shape::Group {
                    return Err(Why::Syntax);
                }
                n.shape = shape;
                n.text = text;
            }
            return Ok(id);
        }
        let (shape, text) = desc.unwrap_or_else(|| (Shape::Box, label(key)));
        let id = self.add(text, shape, self.parent())?;
        self.ids.insert(key, id);
        Ok(id)
    }
    fn edge(
        &mut self,
        a: usize,
        b: usize,
        text: &str,
        span: usize,
        stroke: Stroke,
    ) -> Result<usize> {
        let id = self.diagram.edges.len();
        if id >= MAX_EDGES {
            return Err(Why::TooMany);
        }
        self.expanded += text.len() + LINE_COST * (1 + text.matches('\n').count());
        if self.expanded > MAX_BYTES * 8 {
            return Err(Why::Tangled);
        }
        self.diagram.edges.push(Edge {
            a,
            b,
            text: text.into(),
            span,
            stroke,
        });
        Ok(id)
    }
    fn mind(&mut self, source: &str, indent: usize) -> Result<()> {
        while self.stack.last().is_some_and(|t| t.0 >= indent) {
            self.stack.pop();
        }
        if self.stack.is_empty() && !self.diagram.nodes.is_empty() {
            return Err(Why::Syntax);
        }
        if self.stack.len() >= 32 {
            return Err(Why::TooDeep);
        }
        let start = source.find(['[', '(', ')', '{']).unwrap_or(source.len());
        let rest = tail(source, start);
        let is_text = head(source, start).contains(char::is_whitespace);
        let (shape, text) = if rest.is_empty() || is_text {
            (Shape::Box, label(source))
        } else if rest.starts_with(')') {
            let (opening, closing) = if rest.starts_with("))") {
                ("))", "((")
            } else {
                (")", "(")
            };
            (
                Shape::Round,
                label(
                    rest.strip_prefix(opening)
                        .and_then(|s| s.strip_suffix(closing))
                        .ok_or(Why::Syntax)?,
                ),
            )
        } else {
            let (shape, content, remaining) = shape(rest)?;
            if !remaining.is_empty()
                || !matches!(
                    shape,
                    Shape::Box | Shape::Round | Shape::Circle | Shape::Hex
                )
            {
                return Err(Why::Syntax);
            }
            (shape, content)
        };
        let id = self.add(text, shape, self.parent())?;
        self.stack.push((indent, id));
        Ok(())
    }
    fn time(&mut self, s: &str, key: &str, arg: &str) -> Result<()> {
        match key {
            "title" => self.diagram.title = Some(label(arg)),
            "section" => {
                if self.section != ROOT && self.period.is_none() {
                    self.diagram.nodes.edit(self.section)?.text = label(arg)
                } else {
                    self.section = self.add(label(arg), Shape::Band, ROOT)?;
                }
                self.period = None
            }
            _ => {
                let mut rest = s;
                loop {
                    let n = rest
                        .match_indices(':')
                        .find(|(n, _)| tail(rest, n + 1).starts_with(char::is_whitespace))
                        .map_or(rest.len(), |x| x.0);
                    let t = head(rest, n).trim();
                    if rest.len() == s.len() {
                        if !t.is_empty() {
                            self.period = Some(self.add(label(t), Shape::Box, self.section)?)
                        } else if self.period.is_none() {
                            return Err(Why::Syntax);
                        }
                    } else {
                        if t.is_empty() {
                            return Err(Why::Syntax);
                        }
                        self.add(label(t), Shape::Round, self.period.ok_or(Why::Syntax)?)?;
                    }
                    if n == rest.len() {
                        break;
                    }
                    rest = tail(rest, n + 1).trim_start();
                }
            }
        }
        Ok(())
    }

    fn sequence(&mut self, s: &'a str, key: &'a str, arg: &'a str) -> Result<()> {
        let ev = match key {
            "participant" | "actor" => {
                let (name, meta) = match arg.split_once("@{") {
                    Some((name, meta)) => (name.trim(), meta.strip_suffix('}').ok_or(Why::Syntax)?),
                    None => (arg, ""),
                };
                let (id, rest) = words(name);
                let alias = match rest {
                    "" => attr(meta, "alias").unwrap_or(id),
                    rest => rest.strip_prefix("as ").ok_or(Why::Syntax)?,
                };
                self.named(
                    id,
                    Some((
                        if key == "actor" {
                            Shape::Round
                        } else {
                            Shape::Box
                        },
                        label(alias),
                    )),
                )?;
                return Ok(());
            }
            "title" | "title:" => {
                self.diagram.title = Some(label(arg));
                return Ok(());
            }
            "autonumber" => {
                let mut nums = arg.split_whitespace();
                let mut next = || {
                    nums.next()
                        .map_or(Ok(1), |t| t.parse().map_err(|_| Why::Syntax))
                };
                self.number = if arg == "off" {
                    None
                } else {
                    Some((next()?, next()?))
                };
                if arg != "off" && nums.next().is_some() {
                    return Err(Why::Syntax);
                }
                return Ok(());
            }
            "activate" | "deactivate" => Event::Active(self.named(arg, None)?, key == "activate"),
            "box" | "create" | "destroy" => return Err(Why::Unsupported),
            "loop" | "alt" | "opt" | "par" | "critical" | "break" | "rect" => {
                if self.frames.len() >= MAX_DEPTH {
                    return Err(Why::TooDeep);
                }
                self.frames.push(key);
                if key == "rect" {
                    return Ok(());
                }
                Event::Frame(label(s))
            }
            "else" | "and" | "option" => {
                if !matches!(
                    (self.frames.last().copied(), key),
                    (Some("alt"), "else") | (Some("par"), "and") | (Some("critical"), "option")
                ) {
                    return Err(Why::Syntax);
                }
                Event::Branch(label(s))
            }
            "end" => {
                if !arg.is_empty() {
                    return Err(Why::Syntax);
                }
                if self.frames.pop().ok_or(Why::Syntax)? == "rect" {
                    return Ok(());
                }
                Event::Close
            }
            _ => {
                let (prefix, t) = s.split_once(':').ok_or(Why::Unsupported)?;
                if prefix == "title" {
                    self.diagram.title = Some(label(t));
                    return Ok(());
                }
                if key.eq_ignore_ascii_case("note") {
                    let pos = tail(prefix, key.len()).trim();
                    let (side, names) = ["left of ", "right of ", "over "]
                        .into_iter()
                        .zip([-1, 1, 0])
                        .find_map(|(k, v)| {
                            head(pos, k.len())
                                .eq_ignore_ascii_case(k)
                                .then_some((v, tail(pos, k.len())))
                        })
                        .ok_or(Why::Syntax)?;
                    let (a, b) = names.split_once(',').unwrap_or((names, names));
                    if b.contains(',') || side != 0 && names.contains(',') {
                        return Err(Why::Syntax);
                    }
                    let a = self.named(a.trim(), None)?;
                    let b = self.named(b.trim(), None)?;
                    Event::Note(self.edge(a, b, &label(t), 1, Stroke::default())?, side)
                } else {
                    let n = prefix
                        .char_indices()
                        .find(|(i, c)| {
                            matches!(c, '-' | '<')
                                && tail(prefix, *i + 1).starts_with(['<', '-', '>', 'x', ')'])
                        })
                        .map(|(i, _)| i)
                        .ok_or(Why::Unsupported)?;
                    let rest = tail(prefix, n);
                    let arrow = [
                        "<<-->>", "<<->>", "-->>", "->>", "-->", "->", "--x", "-x", "--)", "-)",
                    ]
                    .into_iter()
                    .find(|k| rest.starts_with(k))
                    .ok_or(Why::Unsupported)?;
                    let dest = tail(rest, arrow.len()).trim();
                    let sign = dest.chars().next().filter(|c| matches!(c, '+' | '-'));
                    let dest = tail(dest, usize::from(sign.is_some())).trim();
                    if dest.contains(['<', '>', '/', '\\', '|'])
                        || head(prefix, n).contains(['|', '/', '\\'])
                    {
                        return Err(Why::Unsupported);
                    }
                    let a = self.named(head(prefix, n).trim(), None)?;
                    let b = self.named(dest, None)?;
                    let mut text = label(t);
                    if let Some((num, step)) = &mut self.number {
                        text = format!("{num}. {text}");
                        *num = num.saturating_add(*step)
                    }
                    let stroke = Stroke {
                        start: if arrow.starts_with('<') {
                            Tip::Arrow
                        } else {
                            Tip::None
                        },
                        end: if arrow.ends_with(">>") {
                            Tip::Arrow
                        } else if arrow.ends_with('x') {
                            Tip::Cross
                        } else if arrow.ends_with(')') {
                            Tip::Open
                        } else {
                            Tip::None
                        },
                        dash: arrow.contains("--"),
                        ..Stroke::default()
                    };
                    let i = self.edge(a, b, &text, 1, stroke)?;
                    self.diagram.events.push(Event::Message(i));
                    if let Some(c) = sign {
                        Event::Active(if c == '+' { b } else { a }, c == '+')
                    } else {
                        return Ok(());
                    }
                }
            }
        };
        self.diagram.events.push(ev);
        Ok(())
    }
    fn flow(&mut self, s: &'a str, key: &str, arg: &'a str) -> Result<()> {
        match key {
            "subgraph" => {
                if self.stack.len() >= MAX_DEPTH {
                    return Err(Why::TooDeep);
                }
                let (name, title) = if let Some((name, t)) = arg.split_once('[') {
                    (name.trim(), t.strip_suffix(']').ok_or(Why::Syntax)?)
                } else if arg.contains(char::is_whitespace) {
                    ("", arg)
                } else {
                    (arg, arg)
                };
                let id = if name.is_empty() {
                    self.add(label(title), Shape::Group, self.parent())?
                } else {
                    if let Some(&old) = self.ids.get(name)
                        && self.diagram.nodes.at(old)?.parent != ROOT
                        && self.diagram.nodes.at(old)?.parent != self.parent()
                    {
                        return Err(Why::Syntax);
                    }
                    self.named(name, Some((Shape::Group, label(title))))?
                };
                self.stack.push((0, id));
            }
            "end" => {
                if !arg.is_empty() {
                    return Err(Why::Syntax);
                }
                self.stack.pop().ok_or(Why::Syntax)?;
            }
            "direction" => {
                let dir = direction(arg)?;
                let id = self.parent();
                if id == ROOT {
                    self.diagram.dir = dir
                } else {
                    self.diagram.nodes.edit(id)?.dir = Some(dir)
                }
            }
            _ => {
                if let Some((id, meta)) = s.split_once("@{")
                    && self.is_link(id.trim(), meta)
                {
                    let (.., rest) = shape(tail(s, id.len()))?;
                    return rest.trim().is_empty().then_some(()).ok_or(Why::Syntax);
                }
                let (mut left, mut rest) = self.list(s)?;
                if rest.is_empty() && self.stack.is_empty() {
                    self.fixed.extend(left.iter().copied());
                }
                while !rest.is_empty() {
                    if !rest.starts_with(['-', '=', '~', '<'])
                        && let Some((id, r)) = rest.split_once('@')
                        && id.chars().all(|c| c.is_alphanumeric() || c == '_')
                    {
                        self.links.insert(id);
                        rest = r.trim_start();
                    }
                    let (stroke, span, text, r) = link(rest)?;
                    let (right, r) = self.list(r)?;
                    for &a in &left {
                        for &b in &right {
                            self.edge(a, b, &text, span, stroke)?;
                        }
                    }
                    left = right;
                    rest = r;
                }
            }
        }
        Ok(())
    }
    fn is_link(&self, id: &str, meta: &str) -> bool {
        let number = id.strip_prefix('e').unwrap_or_default();
        let usual = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
        let meta = meta.split_once('}').map_or(meta, |(meta, _)| meta);
        let draws = ["shape", "label"]
            .iter()
            .any(|key| attr(meta, key).is_some());
        self.links.contains(id) || usual && !draws
    }
    fn list(&mut self, mut s: &'a str) -> Result<(Vec<usize>, &'a str)> {
        let mut ids = Vec::new();
        loop {
            s = s.trim_start();
            let mut n = 0;
            for (i, c) in s.char_indices() {
                let r = tail(s, i);
                if (c == '-' && tail(r, 1).starts_with(['-', '.', '>']))
                    || (matches!(c, 'o' | 'x')
                        && i > 0
                        && (tail(r, 1).starts_with("--x") || tail(r, 1).starts_with("--o")))
                    || !(c.is_alphanumeric() || "_./-".contains(c))
                {
                    break;
                }
                n = i + c.len_utf8();
            }
            let key = head(s, n);
            s = tail(s, n).trim_start();
            let desc = if s.starts_with(['[', '(', '{', '>']) || s.starts_with("@{") {
                let (shape, t, r) = shape(s)?;
                s = r.trim_start();
                Some((shape, if t.is_empty() { label(key) } else { t }))
            } else {
                None
            };
            ids.push(self.named(key, desc)?);
            if let Some(r) = s.strip_prefix(":::") {
                let r = r.trim_start();
                let end = r
                    .char_indices()
                    .find(|(i, c)| {
                        !(c.is_alphanumeric()
                            || *c == '_'
                            || *c == '-' && !tail(r, *i + 1).starts_with(['-', '.', '>']))
                    })
                    .map_or(r.len(), |v| v.0);
                if end == 0 {
                    return Err(Why::Syntax);
                }
                s = tail(r, end).trim_start()
            }
            if let Some(r) = s.strip_prefix('&') {
                s = r
            } else {
                break;
            }
        }
        Ok((ids, s))
    }
}
fn attr<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    split(s, Some(','), false).find_map(|p| {
        let (k, v) = p.split_once(':')?;
        (k.trim().trim_matches('"') == key).then_some(v.trim())
    })
}
fn shape(s: &str) -> Result<(Shape, String, &str)> {
    use Shape::*;
    let mut stack = vec![];
    let mut quote = false;
    for (i, c) in s.char_indices() {
        if c == '"' {
            quote = !quote;
            continue;
        }
        if quote {
            continue;
        }
        match c {
            '>' if i == 0 => stack.push(']'),
            '[' => stack.push(']'),
            '(' => stack.push(')'),
            '{' => stack.push('}'),
            ']' | ')' | '}' => {
                if stack.pop() != Some(c) {
                    return Err(Why::Syntax);
                }
                if stack.is_empty() {
                    let raw = head(s, i + 1);
                    let rest = tail(s, i + 1);
                    if let Some(meta) = raw.strip_prefix("@{").and_then(|t| t.strip_suffix('}')) {
                        let sh = match attr(meta, "shape").unwrap_or_default().trim_matches('"') {
                            "rounded" | "event" | "state" => Round,
                            "stadium" | "terminal" | "pill" => Pill,
                            "fr-rect" | "subprocess" | "subproc" | "framed-rectangle"
                            | "subroutine" => Double,
                            "cyl" | "db" | "database" | "cylinder" => Cylinder,
                            "circle" | "circ" => Circle,
                            "dbl-circ" | "double-circle" | "doublecircle" => Ring,
                            "odd" => Flag,
                            "diam" | "decision" | "diamond" | "question" => Diamond,
                            "hex" | "hexagon" | "prepare" => Hex,
                            "lean-r" | "lean-right" | "in-out" => LeanR,
                            "lean-l" | "lean-left" | "out-in" => LeanL,
                            "trap-b" | "priority" | "trapezoid-bottom" | "trapezoid" => TrapB,
                            "trap-t" | "manual" | "trapezoid-top" | "inv-trapezoid" => TrapT,
                            _ => Box,
                        };
                        return Ok((sh, label(attr(meta, "label").unwrap_or_default()), rest));
                    }
                    for (a, b, k) in [
                        ("(((", ")))", Ring),
                        ("((", "))", Circle),
                        ("([", "])", Pill),
                        ("[[", "]]", Double),
                        ("[(", ")]", Cylinder),
                        ("{{", "}}", Hex),
                        ("[/", "/]", LeanR),
                        ("[\\", "\\]", LeanL),
                        ("[/", "\\]", TrapB),
                        ("[\\", "/]", TrapT),
                        ("[", "]", Box),
                        ("(", ")", Round),
                        ("{", "}", Diamond),
                        (">", "]", Flag),
                    ] {
                        if let Some(t) = raw.strip_prefix(a).and_then(|t| t.strip_suffix(b)) {
                            return Ok((k, label(t), rest));
                        }
                    }
                    return Err(Why::Syntax);
                }
            }
            _ => {}
        }
    }
    Err(Why::Syntax)
}
fn link(s: &str) -> Result<(Stroke, usize, String, &str)> {
    let tip = |c| match c {
        '<' | '>' => Tip::Arrow,
        'o' => Tip::Dot,
        'x' => Tip::Cross,
        _ => Tip::None,
    };
    let start = tip(s.chars().next().ok_or(Why::Syntax)?);
    let mut r = tail(s, usize::from(start != Tip::None));
    let dash = r.starts_with("-.");
    let bold = r.starts_with("==");
    let hidden = r.starts_with("~~~");
    if !dash && !bold && !hidden && !r.starts_with("--") {
        return Err(Why::Unsupported);
    }
    let mut text = String::new();
    let told = tail(r, 2).starts_with(char::is_whitespace);
    if told {
        let end = if dash {
            ".-"
        } else if bold {
            "=="
        } else {
            "--"
        };
        let (t, after) = tail(r, 2).split_once(end).ok_or(Why::Syntax)?;
        text = label(t);
        r = tail(r, r.len() - after.len() - end.len());
    }
    let ch = if dash {
        '.'
    } else if bold {
        '='
    } else if hidden {
        '~'
    } else {
        '-'
    };
    if dash {
        r = r.strip_prefix('-').unwrap_or(r)
    }
    let after = r.trim_start_matches(ch);
    let count = r.len() - after.len();
    r = after;
    if dash {
        r = r.strip_prefix('-').ok_or(Why::Syntax)?
    }
    let end = r.chars().next().map_or(Tip::None, tip);
    if end != Tip::None {
        r = tail(r, 1)
    }
    let min = if dash {
        1
    } else if end == Tip::None {
        3
    } else {
        2
    };
    if count < min {
        return Err(Why::Syntax);
    }
    r = r.trim_start();
    if let Some(v) = r.strip_prefix('|') {
        let (t, next) = v.split_once('|').ok_or(Why::Syntax)?;
        if told {
            return Err(Why::Syntax);
        }
        text = label(t);
        r = next
    }
    Ok((
        Stroke {
            start,
            end,
            dash,
            bold,
            hidden,
        },
        (count - min + 1).min(10),
        text,
        r,
    ))
}
