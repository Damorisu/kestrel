use crate::{Error, Id, Rect, Result, display::push_number, is_hidden};
use std::collections::HashSet;
use std::fmt::Write as _;
use std::ops::Range;

pub const MAX_NODES: usize = 2_000;
pub const MAX_DEPTH: usize = 16;
pub const MAX_TEXT_BYTES: usize = 1 << 20;
pub const MAX_LABEL_BYTES: usize = 4 << 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    Window,
    Toolbar,
    Group,
    Button,
    Tabs,
    Tab,
    List,
    Row,
    Text,
    Heading(u8),
    Link,
    Check,
    Field,
    Editor,
    Image,
    Table,
    Cell,
    Splitter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    pub area: Id,
    pub item: u64,
}

impl Key {
    pub const fn area(area: Id) -> Self {
        Self { area, item: 0 }
    }

    pub const fn new(area: Id, item: u64) -> Self {
        Self { area, item }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub enabled: bool,
    pub focused: bool,
    pub selected: bool,
    pub guarded: bool,
    pub modal: bool,
    pub open: Option<bool>,
    pub checked: Option<bool>,
    pub level: u16,
    pub place: Option<(usize, usize)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            enabled: true,
            focused: false,
            selected: false,
            guarded: false,
            modal: false,
            open: None,
            checked: None,
            level: 0,
            place: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub text: String,
    pub selected: Range<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub key: Key,
    pub role: Role,
    pub label: String,
    pub value: Option<String>,
    pub area: Rect,
    pub state: State,
    pub written: Option<Written>,
    pub children: Vec<Node>,
}

impl Node {
    pub fn new(key: Key, role: Role, label: impl Into<String>, area: Rect) -> Self {
        Self {
            key,
            role,
            label: label.into(),
            value: None,
            area,
            state: State::default(),
            written: None,
            children: Vec::new(),
        }
    }

    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    pub fn written(mut self, written: Written) -> Self {
        self.written = Some(written);
        self
    }

    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.state.enabled = enabled;
        self
    }

    pub const fn focused(mut self, focused: bool) -> Self {
        self.state.focused = focused;
        self
    }

    pub const fn selected(mut self, selected: bool) -> Self {
        self.state.selected = selected;
        self
    }

    pub const fn guarded(mut self, guarded: bool) -> Self {
        self.state.guarded = guarded;
        self
    }

    pub const fn modal(mut self, modal: bool) -> Self {
        self.state.modal = modal;
        self
    }

    pub const fn open(mut self, open: Option<bool>) -> Self {
        self.state.open = open;
        self
    }

    pub const fn checked(mut self, checked: Option<bool>) -> Self {
        self.state.checked = checked;
        self
    }

    pub const fn level(mut self, level: u16) -> Self {
        self.state.level = level;
        self
    }

    pub const fn place(mut self, place: Option<(usize, usize)>) -> Self {
        self.state.place = place;
        self
    }

    pub fn children(mut self, children: Vec<Self>) -> Self {
        self.children = children;
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tree {
    root: Node,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Press,
    Focus,
    Open(bool),
    Show,
}

struct Check {
    keys: HashSet<Key>,
    nodes: usize,
    bytes: usize,
}

impl Check {
    fn visit(&mut self, node: &Node, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err(Error::Limit("ax depth"));
        }
        self.nodes = self
            .nodes
            .checked_add(1)
            .filter(|&count| count <= MAX_NODES)
            .ok_or(Error::Limit("ax nodes"))?;
        if !self.keys.insert(node.key) {
            return Err(Error::Invalid("duplicate ax key"));
        }
        if let Role::Heading(level) = node.role
            && !(1..=6).contains(&level)
        {
            return Err(Error::Invalid("ax heading level"));
        }
        if node.label.len() > MAX_LABEL_BYTES {
            return Err(Error::Limit("ax label"));
        }
        if let Some((at, total)) = node.state.place
            && (at == 0 || at > total)
        {
            return Err(Error::Invalid("ax place"));
        }
        if let Some(written) = &node.written {
            let sel = &written.selected;
            let text = &written.text;
            let valid = sel.start <= sel.end
                && sel.end <= text.len()
                && text.is_char_boundary(sel.start)
                && text.is_char_boundary(sel.end);
            if !valid {
                return Err(Error::Invalid("ax selection"));
            }
        }
        let added = node.label.len()
            + node.value.as_ref().map_or(0, String::len)
            + node.written.as_ref().map_or(0, |w| w.text.len());
        self.bytes = self
            .bytes
            .checked_add(added)
            .filter(|&bytes| bytes <= MAX_TEXT_BYTES)
            .ok_or(Error::Limit("ax text"))?;
        for child in &node.children {
            self.visit(child, depth + 1)?;
        }
        Ok(())
    }
}

impl Tree {
    pub fn new(root: Node) -> Result<Self> {
        let mut check = Check {
            keys: HashSet::new(),
            nodes: 0,
            bytes: 0,
        };
        check.visit(&root, 1)?;
        Ok(Self { root })
    }

    pub const fn root(&self) -> &Node {
        &self.root
    }

    pub fn find(&self, key: Key) -> Option<&Node> {
        find_node(&self.root, key)
    }

    pub fn focused(&self) -> Option<&Node> {
        focused_node(&self.root)
    }

    pub fn snapshot(&self) -> String {
        let mut out = String::new();
        write_node(&self.root, 0, &mut out);
        out
    }
}

pub fn clean_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if is_hidden(ch) && !matches!(ch, '\n' | '\t') {
            let _ = write!(out, "<U+{:04X}>", u32::from(ch));
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn split_label(text: &str) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut rest = text;
    while rest.len() > MAX_LABEL_BYTES {
        let (chunk, tail) = rest.split_at(rest.floor_char_boundary(MAX_LABEL_BYTES));
        chunks.push(chunk.to_owned());
        rest = tail;
    }
    chunks.push(rest.to_owned());
    chunks
}

pub fn trim_label(text: &str) -> String {
    if text.len() <= MAX_LABEL_BYTES {
        return text.to_owned();
    }
    let end = text.floor_char_boundary(MAX_LABEL_BYTES);
    text.get(..end).unwrap_or_default().to_owned()
}

fn find_node(node: &Node, key: Key) -> Option<&Node> {
    if node.key == key {
        return Some(node);
    }
    node.children.iter().find_map(|child| find_node(child, key))
}

fn focused_node(node: &Node) -> Option<&Node> {
    for child in &node.children {
        if let Some(found) = focused_node(child) {
            return Some(found);
        }
    }
    node.state.focused.then_some(node)
}

fn write_node(node: &Node, depth: usize, out: &mut String) {
    for _ in 0..depth {
        out.push_str("  ");
    }
    write_role(node.role, out);
    out.push(' ');
    push_quoted(out, &node.label);
    if let Some(value) = &node.value {
        out.push_str(" value=");
        push_quoted(out, value);
    }
    if let Some(written) = &node.written {
        out.push_str(" written=");
        push_quoted(out, &written.text);
        let _ = write!(
            out,
            " sel={}..{}",
            written.selected.start, written.selected.end
        );
    }
    write_state(node.state, out);
    out.push_str(" @");
    push_number(out, node.area.x());
    out.push(',');
    push_number(out, node.area.y());
    out.push(',');
    push_number(out, node.area.w());
    out.push(',');
    push_number(out, node.area.h());
    out.push('\n');
    for child in &node.children {
        write_node(child, depth + 1, out);
    }
}

fn write_role(role: Role, out: &mut String) {
    match role {
        Role::Window => out.push_str("window"),
        Role::Toolbar => out.push_str("toolbar"),
        Role::Group => out.push_str("group"),
        Role::Button => out.push_str("button"),
        Role::Tabs => out.push_str("tabs"),
        Role::Tab => out.push_str("tab"),
        Role::List => out.push_str("list"),
        Role::Row => out.push_str("row"),
        Role::Text => out.push_str("text"),
        Role::Heading(level) => {
            let _ = write!(out, "heading({level})");
        }
        Role::Link => out.push_str("link"),
        Role::Check => out.push_str("check"),
        Role::Field => out.push_str("field"),
        Role::Editor => out.push_str("editor"),
        Role::Image => out.push_str("image"),
        Role::Table => out.push_str("table"),
        Role::Cell => out.push_str("cell"),
        Role::Splitter => out.push_str("splitter"),
    }
}

fn write_state(state: State, out: &mut String) {
    let mut parts: Vec<String> = Vec::new();
    if !state.enabled {
        parts.push("disabled".to_owned());
    }
    if state.focused {
        parts.push("focused".to_owned());
    }
    if state.selected {
        parts.push("selected".to_owned());
    }
    if state.guarded {
        parts.push("guarded".to_owned());
    }
    if state.modal {
        parts.push("modal".to_owned());
    }
    match state.open {
        Some(true) => parts.push("open".to_owned()),
        Some(false) => parts.push("closed".to_owned()),
        None => {}
    }
    match state.checked {
        Some(true) => parts.push("checked".to_owned()),
        Some(false) => parts.push("unchecked".to_owned()),
        None => {}
    }
    if state.level > 0 {
        parts.push(format!("level={}", state.level));
    }
    if let Some((at, total)) = state.place {
        parts.push(format!("{at}/{total}"));
    }
    if !parts.is_empty() {
        out.push_str(" [");
        out.push_str(&parts.join(" "));
        out.push(']');
    }
}

fn push_quoted(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch => out.push(ch),
        }
    }
    out.push('"');
}
