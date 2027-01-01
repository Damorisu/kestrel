mod paint;

use crate::{
    Action, Builder, Error, Event, Face, Font, Id, Key, KeyEvent, KeyState, Label, Measure,
    Modifiers, NamedKey, Point, PointerButton, PointerEvent, PointerKind, Rect, Result, Role,
    Scroll, ScrollUnit, Size, Theme, WheelEvent, Widget, ax,
};
use std::collections::{BTreeMap, HashMap, HashSet};

const MAX_NODES: usize = 800;
const MAX_LINKS: usize = 2_000;
const MAX_COLUMNS: usize = 64;
const MAX_TEXT_BYTES: usize = 256;
const CARD_WIDTH: f64 = 168.0;
const COLUMN_GAP: f64 = 64.0;
const CARD_GAP: f64 = 20.0;
const HEADER: f64 = 50.0;
const PORT_ROW: f64 = 20.0;
const DETAIL: f64 = 28.0;
const FOOT: f64 = 6.0;
const MARGIN: f64 = 16.0;
const KEEP: f64 = 48.0;
const FARTHEST: f64 = 1e12;
const STEP: f64 = 8.0;
const SEGMENTS: usize = 16;
const BEND: (f64, f64) = (24.0, 120.0);
const REACH: f64 = 6.0;
const CELL_ROW: f64 = 24.0;
const NAME_WIDTH: f64 = 128.0;
const CELL_WIDTH: (f64, f64) = (84.0, 112.0);
const SHOWN_KINDS: usize = 2;
const FLOW_CARD_TAG: u64 = 1 << 60;
const FLOW_WIRE_TAG: u64 = 2 << 60;
const MAX_AX_FLOW: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowNode {
    pub id: Id,
    pub column: usize,
    pub title: String,
    pub kind: String,
    pub state: String,
    pub detail: String,
    pub tone: Role,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowLink {
    pub from: Id,
    pub to: Id,
    pub kind: String,
    pub count: u32,
    pub tone: Role,
    pub last: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Node(Id),
    Pair { from: Id, to: Id },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
struct Port {
    incoming: bool,
    kind: String,
    label: Label,
    wires: usize,
}

#[derive(Debug, Clone, PartialEq)]
struct Card {
    id: Id,
    column: usize,
    title: Label,
    kind: Label,
    state: Label,
    detail: Option<Label>,
    tone: Role,
    left: Vec<Port>,
    right: Vec<Port>,
    at: (f64, f64),
    moved: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct End {
    card: usize,
    side: Side,
    row: usize,
}

#[derive(Debug, Clone, PartialEq)]
struct Wire {
    from: End,
    to: End,
    count: Label,
    tone: Role,
}

#[derive(Debug, Clone, PartialEq)]
struct Cell {
    label: Label,
    tone: Role,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Held {
    card: Option<usize>,
    grabbed: Point,
    start: (f64, f64),
    offset: (f64, f64),
}

struct Grid {
    view: Rect,
    cell: f64,
    scroll: Scroll,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Flow {
    corner: Label,
    total: Label,
    cards: Vec<Card>,
    wires: Vec<Wire>,
    cells: HashMap<(usize, usize), Cell>,
    sent: Vec<Label>,
    received: Vec<Label>,
    everything: Label,
    picked: Option<Pick>,
    pan: Option<(f64, f64)>,
    sought: Option<usize>,
    held: Option<Held>,
    focused: bool,
    grid: Scroll,
}

fn label(text: &str, face: Face, pt: f64) -> Result<Label> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(Error::Limit("flow text"));
    }
    Label::new(text, Font::new(face, pt)?)
}

fn small(text: &str) -> Result<Label> {
    label(text, Face::System, 11.0)
}

impl Card {
    fn new(node: &FlowNode) -> Result<Self> {
        if node.column >= MAX_COLUMNS {
            return Err(Error::Limit("flow columns"));
        }
        let detail = label(&node.detail, Face::Mono, 11.0)?;
        Ok(Self {
            id: node.id,
            column: node.column,
            title: label(&node.title, Face::Emphasis, 13.0)?,
            kind: small(&node.kind)?,
            state: small(&node.state)?,
            detail: (!node.detail.is_empty()).then_some(detail),
            tone: node.tone,
            left: Vec::new(),
            right: Vec::new(),
            at: (0.0, 0.0),
            moved: false,
        })
    }

    fn port(&mut self, side: Side, incoming: bool, kind: &str) -> Result<usize> {
        let ports = match side {
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
        };
        let same = |port: &Port| port.incoming == incoming && port.kind == kind;
        let mut known = ports.iter_mut().enumerate();
        if let Some((row, port)) = known.find(|(_, port)| same(port)) {
            port.wires += 1;
            return Ok(row);
        }
        ports.push(Port {
            incoming,
            kind: kind.to_owned(),
            label: small(kind)?,
            wires: 1,
        });
        Ok(ports.len() - 1)
    }

    fn wires(&self, side: Side, row: usize) -> usize {
        let ports = match side {
            Side::Left => &self.left,
            Side::Right => &self.right,
        };
        ports.get(row).map_or(0, |port| port.wires)
    }

    fn height(&self) -> f64 {
        let rows = self.left.len().max(self.right.len()) as f64;
        let detail = if self.detail.is_some() { DETAIL } else { 0.0 };
        HEADER + rows * PORT_ROW + detail + FOOT
    }

    fn joint(&self, side: Side, row: usize) -> (f64, f64) {
        let x = match side {
            Side::Left => self.at.0,
            Side::Right => self.at.0 + CARD_WIDTH,
        };
        (x, self.at.1 + HEADER + (row as f64 + 0.5) * PORT_ROW)
    }

    fn area(&self, (x, y): (f64, f64)) -> Result<Rect> {
        Rect::new(x + self.at.0, y + self.at.1, CARD_WIDTH, self.height())
    }

    fn middle(&self) -> f64 {
        self.at.1 + self.height() / 2.0
    }

    fn covers(&self, x: f64, y: f64) -> bool {
        (0.0..CARD_WIDTH).contains(&(x - self.at.0))
            && (0.0..self.height()).contains(&(y - self.at.1))
    }

    const fn move_to(&mut self, (x, y): (f64, f64)) {
        self.at = (x.clamp(-FARTHEST, FARTHEST), y.clamp(-FARTHEST, FARTHEST));
        self.moved = true;
    }
}

fn place(cards: &mut [Card], wires: &[Wire], old: &[Card]) {
    let mut columns: BTreeMap<usize, (f64, Vec<usize>)> = BTreeMap::new();
    for (index, card) in cards.iter().enumerate().filter(|(_, card)| !card.moved) {
        let empty = (-CARD_GAP, Vec::new());
        let (height, members) = columns.entry(card.column).or_insert(empty);
        *height += card.height() + CARD_GAP;
        members.push(index);
    }
    let taller = |a: &(usize, f64), b: &(usize, f64)| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0));
    let heights = columns
        .iter()
        .map(|(column, (height, _))| (*column, *height));
    let Some((anchor, tallest)) = heights.max_by(taller) else {
        return;
    };
    let top = |column: usize| {
        let own = old
            .iter()
            .filter(|card| !card.moved && card.column == column);
        own.map(|card| card.at.1).reduce(f64::min)
    };
    let anchored = top(anchor).unwrap_or_default();
    let mut outward: Vec<_> = columns.into_iter().collect();
    outward.sort_by_key(|(column, _)| column.abs_diff(anchor));
    let mut centers: HashMap<usize, f64> = HashMap::new();
    for (column, (height, members)) in outward {
        let mut pulls: HashMap<usize, (f64, f64)> = HashMap::new();
        let mut tied = HashSet::new();
        for wire in wires {
            let (from, to) = (wire.from.card, wire.to.card);
            for (card, other) in [(from, to), (to, from)] {
                if let Some(center) = centers.get(&other)
                    && tied.insert((card, other))
                {
                    let pull = pulls.entry(card).or_default();
                    *pull = (pull.0 + center, pull.1 + 1.0);
                }
            }
        }
        let middle = || anchored + ((tallest - height) / 2.0).floor();
        let mut next = None;
        for index in members {
            let Some(card) = cards.get_mut(index) else {
                continue;
            };
            let half = card.height() / 2.0;
            let pulled = pulls.get(&index);
            let pulled = pulled.map(|(sum, count)| (sum / count - half).floor());
            let y = match next {
                Some(next) => pulled.map_or(next, |pulled: f64| pulled.max(next)),
                None => pulled.or_else(|| top(column)).unwrap_or_else(middle),
            };
            card.at = (column as f64 * (CARD_WIDTH + COLUMN_GAP), y);
            next = Some(y + half * 2.0 + CARD_GAP);
        }
        let placed = cards.iter().enumerate();
        let placed = placed.filter(|(_, card)| !card.moved && card.column == column);
        centers.extend(placed.map(|(index, card)| (index, card.middle())));
    }
}

fn along(curve: &[(f64, f64); 4], t: f64) -> (f64, f64) {
    let s = 1.0 - t;
    let weights = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
    let points = curve.iter().zip(weights);
    points.fold((0.0, 0.0), |(x, y), (point, weight)| {
        (x + point.0 * weight, y + point.1 * weight)
    })
}

fn bends(curve: &[(f64, f64); 4]) -> impl Iterator<Item = (f64, f64)> + '_ {
    (0..=SEGMENTS).map(|step| along(curve, step as f64 / SEGMENTS as f64))
}

fn distance((x, y): (f64, f64), (ax, ay): (f64, f64), (bx, by): (f64, f64)) -> f64 {
    let (dx, dy) = (bx - ax, by - ay);
    let length = dx * dx + dy * dy;
    let t = if length > 0.0 {
        (((x - ax) * dx + (y - ay) * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (ax + dx * t - x).hypot(ay + dy * t - y)
}

impl Flow {
    pub fn new(nodes: &[FlowNode], links: &[FlowLink], corner: &str, total: &str) -> Result<Self> {
        if nodes.len() > MAX_NODES {
            return Err(Error::Limit("flow nodes"));
        }
        if links.len() > MAX_LINKS {
            return Err(Error::Limit("flow links"));
        }
        let mut cards = nodes.iter().map(Card::new).collect::<Result<Vec<_>>>()?;
        let mut places = HashMap::new();
        for (index, card) in cards.iter().enumerate() {
            if places.insert(card.id, index).is_some() {
                return Err(Error::Invalid("duplicate flow node"));
            }
        }
        let mut wires = Vec::with_capacity(links.len());
        let mut seen = HashSet::new();
        let mut pairs: HashMap<(usize, usize), (Vec<&str>, u64, &FlowLink)> = HashMap::new();
        let mut sums = vec![(0_u64, 0_u64); cards.len()];
        for link in links {
            let ends = places.get(&link.from).zip(places.get(&link.to));
            let Some((&from, &to)) = ends.filter(|(from, to)| from != to) else {
                return Err(Error::Invalid("flow link"));
            };
            if !seen.insert((from, to, link.kind.as_str())) {
                return Err(Error::Invalid("duplicate flow link"));
            }
            let column = |at: usize| cards.get(at).map_or(0, |card| card.column);
            let (out, into) = match column(from).cmp(&column(to)) {
                std::cmp::Ordering::Less => (Side::Right, Side::Left),
                std::cmp::Ordering::Equal => (Side::Right, Side::Right),
                std::cmp::Ordering::Greater => (Side::Left, Side::Right),
            };
            let mut end = |card: usize, side: Side, incoming: bool| {
                let row = cards.get_mut(card).ok_or(Error::Invalid("flow link"))?;
                let row = row.port(side, incoming, &link.kind)?;
                Ok(End { card, side, row })
            };
            wires.push(Wire {
                from: end(from, out, false)?,
                to: end(to, into, true)?,
                count: small(&link.count.to_string())?,
                tone: link.tone,
            });
            let count = u64::from(link.count);
            let pair = pairs.entry((from, to)).or_insert((vec![], 0, link));
            pair.0.push(&link.kind);
            pair.1 += count;
            if link.last > pair.2.last {
                pair.2 = link;
            }
            if let Some(sum) = sums.get_mut(from) {
                sum.0 += count;
            }
            if let Some(sum) = sums.get_mut(to) {
                sum.1 += count;
            }
        }
        place(&mut cards, &wires, &[]);
        let font = Font::new(Face::System, 11.0)?;
        let cell = |(at, (kinds, count, latest)): ((usize, usize), (Vec<&str>, u64, &FlowLink))| {
            let shown = kinds.iter().take(SHOWN_KINDS).copied().collect::<Vec<_>>();
            let more = if kinds.len() > SHOWN_KINDS { "…" } else { "" };
            let failed = if latest.tone == Role::Danger {
                " 실패"
            } else {
                ""
            };
            let text = format!("{count} {}{more}{failed}", shown.join("·"));
            Ok((
                at,
                Cell {
                    label: Label::new(&text, font)?,
                    tone: latest.tone,
                },
            ))
        };
        let number = |sum: u64| small(&sum.to_string());
        Ok(Self {
            corner: small(corner)?,
            total: small(total)?,
            cells: pairs.into_iter().map(cell).collect::<Result<_>>()?,
            sent: sums
                .iter()
                .map(|sum| number(sum.0))
                .collect::<Result<_>>()?,
            received: sums
                .iter()
                .map(|sum| number(sum.1))
                .collect::<Result<_>>()?,
            everything: number(sums.iter().map(|sum| sum.0).sum())?,
            cards,
            wires,
            picked: None,
            pan: None,
            sought: None,
            held: None,
            focused: false,
            grid: Scroll::default(),
        })
    }

    pub fn update(&mut self, nodes: &[FlowNode], links: &[FlowLink]) -> Result<()> {
        let mut next = Self::new(nodes, links, self.corner.text(), self.total.text())?;
        for old in self.cards.iter().filter(|card| card.moved) {
            if let Some(card) = next.cards.iter_mut().find(|card| card.id == old.id) {
                (card.at, card.moved) = (old.at, true);
            }
        }
        place(&mut next.cards, &next.wires, &self.cards);
        let moved = |index: usize| {
            let id = self.cards.get(index)?.id;
            next.cards.iter().position(|card| card.id == id)
        };
        next.sought = self.sought.and_then(moved);
        next.held = self.held.and_then(|held| match held.card.map(moved) {
            Some(None) => None,
            card => Some(Held {
                card: card.flatten(),
                ..held
            }),
        });
        let has = |id: Id| next.cards.iter().any(|card| card.id == id);
        next.picked = self.picked.filter(|pick| match *pick {
            Pick::Node(id) => has(id),
            Pick::Pair { from, to } => has(from) && has(to),
        });
        (next.pan, next.grid, next.focused) = (self.pan, self.grid, self.focused);
        *self = next;
        Ok(())
    }

    pub const fn picked(&self) -> Option<Pick> {
        self.picked
    }

    pub fn pick(&mut self, pick: Option<Pick>) -> Result<()> {
        let place = |id: Id| {
            let found = self.cards.iter().position(|card| card.id == id);
            found.ok_or(Error::Invalid("flow pick"))
        };
        self.sought = match pick {
            None => None,
            Some(Pick::Node(id)) => Some(place(id)?),
            Some(Pick::Pair { from, to }) => place(from).and(place(to)).map(Some)?,
        };
        self.picked = pick;
        Ok(())
    }

    pub fn ax_children(&self, area: Rect, area_id: Id, focused: bool) -> Result<Vec<ax::Node>> {
        let (canvas, _) = self.split(area)?;
        let (dx, dy) = self.offset(canvas);
        let origin = (canvas.x() + dx, canvas.y() + dy);
        let mut children = Vec::new();
        if !self.cards.is_empty() {
            let total = self.cards.len();
            let mut nodes = Vec::new();
            for (index, card) in self.cards.iter().enumerate() {
                let rect = card.area(origin)?;
                let visible = rect.intersect(canvas).is_some();
                let selected = self.picked == Some(Pick::Node(card.id));
                if !visible && !selected && total > MAX_AX_FLOW {
                    continue;
                }
                if nodes.len() >= MAX_AX_FLOW && !selected {
                    continue;
                }
                let clipped = rect.intersect(canvas).unwrap_or(Rect::ZERO);
                let value = match &card.detail {
                    Some(detail) => format!(
                        "{} · {} · {}",
                        card.kind.text(),
                        card.state.text(),
                        detail.text()
                    ),
                    None => format!("{} · {}", card.kind.text(), card.state.text()),
                };
                let key = ax::Key::new(area_id, FLOW_CARD_TAG | index as u64);
                let node = ax::Node::new(
                    key,
                    ax::Role::Button,
                    ax::trim_label(card.title.text()),
                    clipped,
                )
                .value(value)
                .selected(selected)
                .focused(focused && selected)
                .place(Some((index + 1, total)));
                nodes.push(node);
            }
            children.push(
                ax::Node::new(ax::Key::new(area_id, 1), ax::Role::Group, "노드", canvas)
                    .children(nodes),
            );
        }
        if !self.wires.is_empty() {
            let total = self.wires.len();
            let mut links = Vec::new();
            for (index, wire) in self.wires.iter().enumerate() {
                let Some((from, to)) = self
                    .cards
                    .get(wire.from.card)
                    .zip(self.cards.get(wire.to.card))
                else {
                    continue;
                };
                let selected = self.picked
                    == Some(Pick::Pair {
                        from: from.id,
                        to: to.id,
                    });
                let bounds = self.curve(wire).and_then(|[a, _, _, b]| {
                    let (ax, ay) = (a.0 + origin.0, a.1 + origin.1);
                    let (bx, by) = (b.0 + origin.0, b.1 + origin.1);
                    Rect::new(
                        ax.min(bx),
                        ay.min(by),
                        (ax - bx).abs().max(1.0),
                        (ay - by).abs().max(1.0),
                    )
                    .ok()
                    .and_then(|rect| rect.intersect(canvas))
                });
                if bounds.is_none() && !selected && total > MAX_AX_FLOW {
                    continue;
                }
                if links.len() >= MAX_AX_FLOW && !selected {
                    continue;
                }
                let ports = match wire.from.side {
                    Side::Left => &from.left,
                    Side::Right => &from.right,
                };
                let kind = ports
                    .get(wire.from.row)
                    .map_or("", |port| port.kind.as_str());
                let label = format!("{} → {}", from.title.text(), to.title.text());
                let value = format!("{kind} {}", wire.count.text());
                let key = ax::Key::new(area_id, FLOW_WIRE_TAG | index as u64);
                let node = ax::Node::new(
                    key,
                    ax::Role::Row,
                    ax::trim_label(&label),
                    bounds.unwrap_or(Rect::ZERO),
                )
                .value(value)
                .selected(selected)
                .focused(focused && selected)
                .place(Some((index + 1, total)));
                links.push(node);
            }
            children.push(
                ax::Node::new(ax::Key::new(area_id, 2), ax::Role::List, "연결", canvas)
                    .children(links),
            );
        }
        Ok(children)
    }

    pub fn ax_pick(&mut self, item: u64, activate: bool) -> Result<Option<Action>> {
        if item & FLOW_CARD_TAG != 0 {
            let index = (item & !FLOW_CARD_TAG) as usize;
            let Some(card) = self.cards.get(index) else {
                return Ok(None);
            };
            let id = card.id;
            self.pick(Some(Pick::Node(id)))?;
            return Ok(activate.then_some(Action::Activate(id)));
        }
        if item & FLOW_WIRE_TAG != 0 {
            let index = (item & !FLOW_WIRE_TAG) as usize;
            let Some(wire) = self.wires.get(index) else {
                return Ok(None);
            };
            if let Some(pair) = self.pair(wire.from.card, wire.to.card) {
                self.pick(Some(pair))?;
            }
        }
        Ok(None)
    }

    fn split(&self, area: Rect) -> Result<(Rect, Rect)> {
        let rows = match self.cards.len() {
            0 => 0,
            count => count + 2,
        };
        let height = (rows as f64 * CELL_ROW).min((area.h() / 2.0).floor());
        let canvas = Rect::new(area.x(), area.y(), area.w(), area.h() - height)?;
        let table = Rect::new(area.x(), canvas.bottom(), area.w(), height)?;
        Ok((canvas, table))
    }

    fn offset(&self, canvas: Rect) -> (f64, f64) {
        let span = |start: fn(&Card) -> f64, length: fn(&Card) -> f64| {
            let first = self.cards.first();
            let first = first.map_or((0.0, 0.0), |card| (start(card), length(card)));
            let ends = self
                .cards
                .iter()
                .map(|card| (start(card), start(card) + length(card)));
            let ends = ends.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
            (ends.unwrap_or_default(), first)
        };
        let across = span(|card| card.at.0, |_| CARD_WIDTH);
        let down = span(|card| card.at.1, Card::height);
        let shown = |at: f64, room: f64, start: f64, length: f64| {
            let margin = ((room - length) / 2.0).floor().clamp(0.0, MARGIN);
            at.min(room - margin - start - length).max(margin - start)
        };
        let opening = |room: f64, ((start, end), first): ((f64, f64), (f64, f64))| {
            let at = if room - MARGIN - end < MARGIN - start {
                shown(MARGIN - start, room, first.0, first.1)
            } else {
                (room - start - end) / 2.0
            };
            at.floor()
        };
        let (mut x, mut y) = self
            .pan
            .unwrap_or_else(|| (opening(canvas.w(), across), opening(canvas.h(), down)));
        if let Some(card) = self.sought.and_then(|index| self.cards.get(index)) {
            x = shown(x, canvas.w(), card.at.0, CARD_WIDTH);
            y = shown(y, canvas.h(), card.at.1, card.height());
        }
        let kept = |at: f64, room: f64, (start, end): (f64, f64)| {
            at.min(room - KEEP - start).max(KEEP - end)
        };
        (kept(x, canvas.w(), across.0), kept(y, canvas.h(), down.0))
    }

    fn pan_to(&mut self, to: (f64, f64), canvas: Rect) {
        self.sought = None;
        self.pan = Some(to);
        self.pan = Some(self.offset(canvas));
    }

    fn curve(&self, wire: &Wire) -> Option<[(f64, f64); 4]> {
        let joint = |end: End| Some(self.cards.get(end.card)?.joint(end.side, end.row));
        let (start, end) = (joint(wire.from)?, joint(wire.to)?);
        let (least, most) = BEND;
        let bend = ((end.0 - start.0).abs() / 2.0).clamp(least, most);
        let out = |side: Side, (x, y): (f64, f64)| match side {
            Side::Left => (x - bend, y),
            Side::Right => (x + bend, y),
        };
        Some([
            start,
            out(wire.from.side, start),
            out(wire.to.side, end),
            end,
        ])
    }

    fn pair(&self, from: usize, to: usize) -> Option<Pick> {
        let (from, to) = (self.cards.get(from)?.id, self.cards.get(to)?.id);
        Some(Pick::Pair { from, to })
    }

    fn wire_at(&self, x: f64, y: f64) -> Option<Pick> {
        let gap = |wire: &Wire| {
            let curve = self.curve(wire)?;
            let segments = bends(&curve).zip(bends(&curve).skip(1));
            segments
                .map(|(a, b)| distance((x, y), a, b))
                .reduce(f64::min)
        };
        let near = self
            .wires
            .iter()
            .filter_map(|wire| Some((gap(wire)?, wire)));
        let (gap, wire) = near.min_by(|a, b| a.0.total_cmp(&b.0))?;
        self.pair(wire.from.card, wire.to.card)
            .filter(|_| gap <= REACH)
    }

    fn table(&self, area: Rect) -> Result<Grid> {
        let names = NAME_WIDTH.min(area.w() / 3.0).floor();
        let count = (self.cards.len() + 1) as f64;
        let (least, most) = CELL_WIDTH;
        let head = CELL_ROW.min(area.h());
        let (width, height) = (area.w() - names, area.h() - head);
        let (mut w, mut h) = (width, height);
        for _ in 0..2 {
            if CELL_ROW * count > h {
                w = (width - Scroll::BAR).max(0.0);
            }
            if least * count > w {
                h = (height - Scroll::BAR).max(0.0);
            }
        }
        let cell = (w / count).clamp(least, most).floor();
        let view = Rect::new(area.x() + names, area.y() + head, w, h)?;
        let mut scroll = self.grid;
        scroll.resize(Size::new(cell * count, CELL_ROW * count)?, view.size())?;
        Ok(Grid { view, cell, scroll })
    }

    fn cell_at(&self, at: Point, area: Rect) -> Result<Option<Pick>> {
        let Grid { view, cell, scroll } = self.table(area)?;
        if at.x() >= view.right() || at.y() >= view.bottom() {
            return Ok(None);
        }
        let index = |at: f64, start: f64, moved: f64, length: f64| {
            (at >= start).then_some(((at - start + moved) / length) as usize)
        };
        let column = index(at.x(), view.x(), scroll.position().x(), cell);
        let row = index(at.y(), view.y(), scroll.position().y(), CELL_ROW);
        let node = |index: usize| self.cards.get(index).map(|card| Pick::Node(card.id));
        Ok(match (row, column) {
            (Some(row), Some(column)) if self.cells.contains_key(&(row, column)) => {
                self.pair(row, column)
            }
            (Some(index), None) | (None, Some(index)) => node(index),
            _ => None,
        })
    }

    fn pointer(
        &mut self,
        pointer: PointerEvent,
        canvas: Rect,
        table: Rect,
    ) -> Result<Option<Action>> {
        let at = pointer.position();
        match (pointer.kind(), pointer.button()) {
            (PointerKind::Down, Some(PointerButton::Left)) => {
                self.held = None;
                if canvas.contains(at) {
                    self.grab(at, canvas);
                } else if table.contains(at) {
                    self.picked = self.cell_at(at, table)?;
                }
                return Ok(self.opened().filter(|_| pointer.clicks() == 2));
            }
            (PointerKind::Drag, Some(PointerButton::Left)) => self.drag(at, canvas),
            (PointerKind::Up, Some(PointerButton::Left)) | (PointerKind::Cancel, _) => {
                self.held = None;
            }
            _ => {}
        }
        Ok(None)
    }

    fn opened(&self) -> Option<Action> {
        match self.picked? {
            Pick::Node(id) => Some(Action::Activate(id)),
            Pick::Pair { .. } => None,
        }
    }

    fn grab(&mut self, at: Point, canvas: Rect) {
        let offset = self.offset(canvas);
        let (x, y) = (
            at.x() - canvas.x() - offset.0,
            at.y() - canvas.y() - offset.1,
        );
        let mut above = self.cards.iter().enumerate().rev();
        let card = above.find(|(_, card)| card.covers(x, y));
        self.held = Some(Held {
            card: card.map(|(index, _)| index),
            grabbed: at,
            start: card.map_or(offset, |(_, card)| card.at),
            offset,
        });
        self.picked = match card {
            Some((_, card)) => Some(Pick::Node(card.id)),
            None => self.wire_at(x, y),
        };
    }

    fn drag(&mut self, at: Point, canvas: Rect) {
        let Some(held) = self.held else {
            return;
        };
        let to = (
            held.start.0 + at.x() - held.grabbed.x(),
            held.start.1 + at.y() - held.grabbed.y(),
        );
        match held.card.and_then(|index| self.cards.get_mut(index)) {
            Some(card) => {
                card.move_to(to);
                self.pan_to(held.offset, canvas);
            }
            None => self.pan_to(to, canvas),
        }
    }

    fn wheel(&mut self, wheel: &WheelEvent, canvas: Rect, table: Rect) -> Result<()> {
        if table.contains(wheel.position()) {
            let mut scroll = self.table(table)?.scroll;
            scroll.wheel(wheel, CELL_ROW)?;
            self.grid = scroll;
            return Ok(());
        }
        let scale = match wheel.unit() {
            ScrollUnit::Points => 1.0,
            ScrollUnit::Lines => PORT_ROW,
        };
        let (x, y) = self.offset(canvas);
        self.pan_to((x + wheel.dx() * scale, y + wheel.dy() * scale), canvas);
        Ok(())
    }

    fn picked_card(&self) -> Option<usize> {
        let (Pick::Node(id) | Pick::Pair { from: id, .. }) = self.picked?;
        self.cards.iter().position(|card| card.id == id)
    }

    fn neighbor(&self, key: NamedKey) -> Option<usize> {
        let Some(at) = self.picked_card() else {
            return (!self.cards.is_empty()).then_some(0);
        };
        let here = self.cards.get(at)?;
        let columns = self.cards.iter().map(|card| card.column);
        let column = match key {
            NamedKey::Left => columns.filter(|column| *column < here.column).max()?,
            NamedKey::Right => columns.filter(|column| *column > here.column).min()?,
            _ => here.column,
        };
        let mut stack: Vec<_> = self
            .cards
            .iter()
            .enumerate()
            .filter(|(_, card)| card.column == column)
            .map(|(index, card)| (card.middle(), index))
            .collect();
        stack.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let place = stack.iter().position(|(_, index)| *index == at);
        let found = match (key, place) {
            (NamedKey::Up, Some(place)) => stack.get(place.checked_sub(1)?),
            (NamedKey::Down, Some(place)) => stack.get(place + 1),
            _ => stack.iter().min_by(|a, b| {
                let gap = |y: f64| (y - here.middle()).abs();
                gap(a.0).total_cmp(&gap(b.0))
            }),
        };
        found.map(|(_, index)| *index)
    }

    fn key(&mut self, key: KeyEvent, canvas: Rect) -> Option<Action> {
        let Key::Named(named) = key.key() else {
            return None;
        };
        let (dx, dy) = match named {
            NamedKey::Left => (-STEP, 0.0),
            NamedKey::Right => (STEP, 0.0),
            NamedKey::Up => (0.0, -STEP),
            NamedKey::Down => (0.0, STEP),
            NamedKey::Escape if key.modifiers().is_empty() => {
                self.picked = None;
                return None;
            }
            NamedKey::Enter if key.modifiers().is_empty() && !key.repeat() => {
                return self.opened();
            }
            _ => return None,
        };
        let target = if key.modifiers() == Modifiers::OPTION {
            self.pan_to(self.offset(canvas), canvas);
            let picked = self.picked_card();
            if let Some(card) = picked.and_then(|index| self.cards.get_mut(index)) {
                card.move_to((card.at.0 + dx, card.at.1 + dy));
            }
            picked
        } else if key.modifiers().is_empty() {
            self.neighbor(named)
        } else {
            None
        };
        if let Some(card) = target.and_then(|index| self.cards.get(index)) {
            self.picked = Some(Pick::Node(card.id));
            self.sought = target;
        }
        None
    }

    fn relates(&self, from: usize, to: usize) -> bool {
        let id = |index: usize| self.cards.get(index).map(|card| card.id);
        match self.picked {
            None => true,
            Some(Pick::Node(node)) => id(from) == Some(node) || id(to) == Some(node),
            Some(Pick::Pair { from: a, to: b }) => id(from) == Some(a) && id(to) == Some(b),
        }
    }

    fn heads(&self, id: Id, sending: bool) -> bool {
        match self.picked {
            Some(Pick::Pair { from, to }) => id == if sending { from } else { to },
            _ => self.holds(id),
        }
    }

    fn holds(&self, id: Id) -> bool {
        match self.picked {
            None => false,
            Some(Pick::Node(node)) => node == id,
            Some(Pick::Pair { from, to }) => from == id || to == id,
        }
    }
}

impl Widget for Flow {
    fn event(&mut self, event: &Event, area: Rect, _: &dyn Measure) -> Result<Option<Action>> {
        let (canvas, table) = self.split(area)?;
        match event {
            Event::Key(key) if key.state() == KeyState::Down => {
                return Ok(self.key(*key, canvas));
            }
            Event::Pointer(pointer) => return self.pointer(*pointer, canvas, table),
            Event::Wheel(wheel) => self.wheel(wheel, canvas, table)?,
            Event::Focus(focused) => {
                self.focused = *focused;
                self.held = self.held.filter(|_| *focused);
            }
            _ => {}
        }
        Ok(None)
    }

    fn paint(
        &self,
        area: Rect,
        theme: &Theme,
        measure: &dyn Measure,
        out: &mut Builder,
    ) -> Result<()> {
        self.draw(area, theme, measure, out)
    }
}
