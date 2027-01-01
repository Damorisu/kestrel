use super::{Controller, Host, to_sys_rect};
use kestrel_sys::apple::{AxAct, AxKey, AxNews, AxNode, AxValue, NS_NOT_FOUND, OUTLINE, Range16};
use kestrel_ui::{
    Id,
    ax::{Action, Key, Node, Role, Tree, Written},
};
use std::{
    rc::Rc,
    time::{Duration, Instant},
};

const PATIENCE: Duration = Duration::from_secs(30);
pub(super) const WORDS: u64 = 1 << 62;
pub(super) const GUARDED: &str = "키보드나 마우스로 직접 눌러야 합니다";

#[derive(Default)]
pub(super) struct Ear {
    asked: Option<Instant>,
    nodes: Vec<AxNode>,
    told: Option<String>,
}

impl Ear {
    pub(super) const fn is_open(&self) -> bool {
        self.asked.is_some()
    }
}

const fn role(role: Role) -> (&'static str, Option<&'static str>) {
    match role {
        Role::Window | Role::Group | Role::Table => ("AXGroup", None),
        Role::Toolbar => ("AXToolbar", None),
        Role::Button => ("AXButton", None),
        Role::Tabs => ("AXTabGroup", None),
        Role::Tab => ("AXRadioButton", Some("AXTabButton")),
        Role::List => (OUTLINE, None),
        Role::Row => ("AXRow", Some("AXOutlineRow")),
        Role::Text | Role::Cell => ("AXStaticText", None),
        Role::Heading(_) => ("AXHeading", None),
        Role::Link => ("AXLink", None),
        Role::Check => ("AXCheckBox", None),
        Role::Field => ("AXTextField", None),
        Role::Editor => ("AXTextArea", None),
        Role::Image => ("AXImage", None),
        Role::Splitter => ("AXSplitter", None),
    }
}

fn units(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

pub(super) fn chosen(written: &Written) -> Option<Range16> {
    let before = written.text.get(..written.selected.start)?;
    let inside = written.text.get(written.selected.clone())?;
    Some(Range16 {
        location: units(before),
        length: units(inside),
    })
}

fn said(node: &Node) -> String {
    let detail = node.value.iter().filter(|detail| !detail.is_empty());
    let parts = [&node.label].into_iter().chain(detail);
    parts.cloned().collect::<Vec<_>>().join(", ")
}

fn is_blank(node: &Node) -> bool {
    node.role == Role::Row && said(node).is_empty()
}

pub(super) fn seen(node: &Node) -> AxNode {
    let state = &node.state;
    let ((role, subrole), key) = (role(node.role), (node.key.area.0, node.key.item));
    let is_words = matches!(node.role, Role::Text | Role::Cell);
    let value = match (node.role, &node.written) {
        (_, Some(written)) => AxValue::Text(written.text.clone()),
        (Role::Check, _) => AxValue::Number(state.checked.unwrap_or_default().into()),
        (Role::Tab, _) => AxValue::Number(state.selected.into()),
        (Role::Heading(level), _) => AxValue::Number(level.into()),
        (Role::Row, _) => AxValue::Nothing,
        _ if is_words => AxValue::Text(said(node)),
        _ => node.value.clone().map_or(AxValue::Nothing, AxValue::Text),
    };
    let mut seen = AxNode {
        key,
        role,
        subrole,
        label: if is_words {
            String::new()
        } else {
            node.label.clone()
        },
        help: state.guarded.then_some(GUARDED),
        value,
        frame: to_sys_rect(node.area),
        enabled: state.enabled,
        focused: state.focused,
        selected: state.selected,
        modal: state.modal,
        open: state.open.unwrap_or_default(),
        level: state.level.into(),
        index: state
            .place
            .map_or(NS_NOT_FOUND, |(at, _)| at.saturating_sub(1)),
        chosen: node.written.as_ref().and_then(chosen),
        children: node
            .children
            .iter()
            .filter(|one| !is_blank(one))
            .map(seen)
            .collect(),
    };
    if node.role == Role::Row && seen.children.is_empty() {
        seen.children.push(AxNode {
            key: (key.0, key.1 | WORDS),
            role: "AXStaticText",
            value: AxValue::Text(said(node)),
            frame: seen.frame,
            enabled: state.enabled,
            index: NS_NOT_FOUND,
            ..AxNode::default()
        });
    }
    seen
}

fn find(nodes: &[AxNode], wanted: &dyn Fn(&AxNode) -> bool) -> Option<AxNode> {
    nodes.iter().find_map(|node| {
        let below = find(&node.children, wanted);
        below.or_else(|| wanted(node).then(|| node.clone()))
    })
}

fn news(old: &[AxNode], new: &[AxNode]) -> Vec<AxNews> {
    let is_focused = |node: &AxNode| node.focused;
    let (was, now) = (find(old, &is_focused), find(new, &is_focused));
    let mut news = vec![AxNews::Layout];
    let Some(now) = now else {
        return news;
    };
    match was.filter(|was| was.key == now.key) {
        None => news.push(AxNews::Focus(now.key)),
        Some(was) => {
            if was.value != now.value {
                news.push(AxNews::Value(now.key));
            }
            if was.chosen != now.chosen {
                news.push(AxNews::Chosen(now.key));
            }
            if shape(old) == shape(new) {
                news.remove(0);
            }
        }
    }
    news
}

fn shape(nodes: &[AxNode]) -> Vec<AxKey> {
    let below = |node: &AxNode| [vec![node.key], shape(&node.children)].concat();
    nodes.iter().flat_map(below).collect()
}

impl<H: Host> Controller<H> {
    pub(super) fn asked(self: &Rc<Self>, main: &H::Token) {
        let asked = Some(self.host.now());
        let old = std::mem::replace(&mut self.state.borrow_mut().ear.asked, asked);
        if old.is_none() {
            self.describe(main);
        }
    }

    fn listens(&self, main: &H::Token) -> bool {
        let Some(asked) = self.state.borrow().ear.asked else {
            return false;
        };
        let recent = self.host.now().saturating_duration_since(asked) < PATIENCE;
        recent || self.host.has_reader(main)
    }

    fn look(&self) -> Option<(Tree, Option<String>)> {
        let (_, client) = self.active()?;
        let size = self.state.borrow().metrics?.size;
        let mut client = client.try_borrow_mut().ok()?;
        let tree = client.access(size, &self.measure).ok()??;
        Some((tree, client.told()))
    }

    pub(super) fn describe(&self, main: &H::Token) {
        let Some((win, _)) = self.active() else {
            return;
        };
        if !self.listens(main) {
            let ear = std::mem::take(&mut self.state.borrow_mut().ear);
            if ear.asked.is_some() {
                let _ = self.host.describe(&win, main, &[]);
            }
            return;
        }
        let Some((tree, told)) = self.look() else {
            return;
        };
        let nodes: Vec<_> = tree.root().children.iter().map(seen).collect();
        let (old, before) = {
            let ear = &mut self.state.borrow_mut().ear;
            let before = std::mem::replace(&mut ear.told, told.clone());
            (std::mem::replace(&mut ear.nodes, nodes.clone()), before)
        };
        if old != nodes {
            if self.host.describe(&win, main, &nodes).is_err() {
                return;
            }
            for one in news(&old, &nodes) {
                let _ = self.host.tell(&win, main, one);
            }
        }
        if let Some(told) = told.filter(|told| Some(told) != before.as_ref()) {
            let _ = self.host.announce(&win, main, &told);
        }
    }

    pub(super) fn act(self: &Rc<Self>, main: &H::Token, (area, item): AxKey, act: AxAct) -> bool {
        if !self.settle(main) {
            return false;
        }
        let Some((win, client)) = self.active() else {
            return false;
        };
        let action = match act {
            AxAct::Press => Action::Press,
            AxAct::Focus => Action::Focus,
            AxAct::Open(open) => Action::Open(open),
        };
        let (told, wishes) = {
            let Ok(mut client) = client.try_borrow_mut() else {
                return false;
            };
            let key = Key::new(Id(area), item & !WORDS);
            let told = client.act(key, action, &self.measure);
            (told, super::Wishes::of(&mut **client))
        };
        match &told {
            Ok(_) => self.respond(&win, main),
            Err(error) => self.reject(main, error),
        }
        self.grant(main, wishes);
        if let Ok(Some(text)) = told {
            let _ = self.host.announce(&win, main, text);
        }
        matches!(told, Ok(None))
    }
}
