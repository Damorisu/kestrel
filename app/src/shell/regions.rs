use crate::note::column;
use kestrel_ui::{Axis, Divider, Id, Node, Rect, Result, Size, Tree, layout};

const TOOLBAR_HEIGHT: f64 = 44.0;
const STATUS_HEIGHT: f64 = 24.0;
const TAB_HEIGHT: f64 = 32.0;
const BAR_WIDTH: f64 = 4.0;
const BODY_MIN: f64 = 360.0;
const SIDEBAR: (f64, f64, f64) = (180.0, 240.0, 360.0);
const CONTEXT: (f64, f64, f64) = (200.0, 280.0, 400.0);
pub(super) const GAP: f64 = 8.0;
const PALETTE_WIDTH: f64 = 560.0;
const PALETTE_MARGIN: f64 = 16.0;
const PALETTE_TOP: f64 = 96.0;
const PALETTE_ROWS: usize = 8;
const FIELD_HEIGHT: f64 = 32.0;
const SEARCH_WIDTH: f64 = 760.0;
const OPEN_WIDTH: f64 = 160.0;
pub(super) const OPEN_HEIGHT: f64 = 32.0;
const COMPOSER_HEIGHT: f64 = 96.0;
const CITED_HEIGHT: f64 = 24.0;
const FOOT_HEIGHT: f64 = OPEN_HEIGHT + GAP * 2.0;
const FOOT_BUTTON: f64 = 104.0;
const CHOICE_WIDTH: f64 = 214.0;
const MANNER_WIDTH: f64 = 111.0;
const CAP_WIDTH: f64 = 191.0;
const STATE_WIDTH: f64 = 96.0;
const SENDING_WIDTH: f64 = 64.0;
const TIGHTEST: f64 = 0.8;
const CROWDED: f64 = 0.6;
pub(super) const ASK_LINE: f64 = 22.0;
const ASK_HEAD: f64 = GAP * 1.5 + ASK_LINE * 3.0;
const ASK_FOOT: f64 = GAP * 2.0 + OPEN_HEIGHT + ASK_LINE;
const ASK_TEXT: (f64, f64) = (56.0, 320.0);
const ASK_SHARE: f64 = 0.4;
const SUMMARY_LEAST: f64 = 124.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Area {
    Window = 1001,
    Toolbar,
    ToolbarRow,
    ToolbarLeft,
    ToolbarRight,
    ToolbarSpace,
    SidebarButton,
    Title,
    PaletteButton,
    ContextButton,
    Middle,
    Sidebar,
    SidebarRows,
    Tree,
    AgentButton,
    TerminalButton,
    SidebarBar,
    Body,
    Tabs,
    Page,
    OpenButton,
    SearchField,
    Found,
    Feed,
    Cited,
    Composer,
    Choice,
    Manner,
    Scope,
    Cap,
    Foot,
    Halt,
    Send,
    ContextBar,
    Context,
    Ask,
    AskText,
    Allow,
    Refuse,
    Rest,
    Summary,
    RecordsPane,
    Records,
    Status,
    Scrim,
    Palette,
    Field,
    Results,
}

impl Area {
    pub(super) const fn id(self) -> Id {
        Id(self as u64)
    }

    pub(super) const fn from_id(id: Id) -> Option<Self> {
        Some(match id.0 {
            1001 => Self::Window,
            1002 => Self::Toolbar,
            1003 => Self::ToolbarRow,
            1004 => Self::ToolbarLeft,
            1005 => Self::ToolbarRight,
            1006 => Self::ToolbarSpace,
            1007 => Self::SidebarButton,
            1008 => Self::Title,
            1009 => Self::PaletteButton,
            1010 => Self::ContextButton,
            1011 => Self::Middle,
            1012 => Self::Sidebar,
            1013 => Self::SidebarRows,
            1014 => Self::Tree,
            1015 => Self::AgentButton,
            1016 => Self::TerminalButton,
            1017 => Self::SidebarBar,
            1018 => Self::Body,
            1019 => Self::Tabs,
            1020 => Self::Page,
            1021 => Self::OpenButton,
            1022 => Self::SearchField,
            1023 => Self::Found,
            1024 => Self::Feed,
            1025 => Self::Cited,
            1026 => Self::Composer,
            1027 => Self::Choice,
            1028 => Self::Manner,
            1029 => Self::Scope,
            1030 => Self::Cap,
            1031 => Self::Foot,
            1032 => Self::Halt,
            1033 => Self::Send,
            1034 => Self::ContextBar,
            1035 => Self::Context,
            1036 => Self::Ask,
            1037 => Self::AskText,
            1038 => Self::Allow,
            1039 => Self::Refuse,
            1040 => Self::Rest,
            1041 => Self::Summary,
            1042 => Self::RecordsPane,
            1043 => Self::Records,
            1044 => Self::Status,
            1045 => Self::Scrim,
            1046 => Self::Palette,
            1047 => Self::Field,
            1048 => Self::Results,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Foot {
    pub(super) choice: bool,
    pub(super) manner: bool,
    pub(super) scope: bool,
    pub(super) cap: bool,
    pub(super) halt: bool,
    pub(super) cited: bool,
    pub(super) notes: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Body {
    Start,
    Page,
    Search,
    Talk(Foot),
}

pub(super) struct Shape {
    pub(super) palette: Option<usize>,
    pub(super) summary: Option<f64>,
    pub(super) space: bool,
    pub(super) ask: Option<f64>,
    pub(super) body: Body,
}

pub(super) struct Regions(Vec<(Id, Rect)>);

impl Regions {
    pub(super) fn get(&self, area: Area) -> Rect {
        let found = self.0.iter().find(|(id, _)| *id == area.id());
        found.map_or(Rect::ZERO, |(_, rect)| *rect)
    }

    pub(super) fn shows(&self, area: Area) -> bool {
        let rect = self.get(area);
        rect.w() > 0.0 && rect.h() > 0.0
    }
}

#[derive(Clone, Copy)]
pub(super) struct Panes {
    pub(super) sidebar: Divider,
    pub(super) context: Divider,
    shown: (bool, bool),
}

impl Panes {
    pub(super) fn new() -> Result<Self> {
        let bar = |area: Area, (min, width, max)| Divider::new(area.id(), width, min, max);
        Ok(Self {
            sidebar: bar(Area::SidebarBar, SIDEBAR)?,
            context: bar(Area::ContextBar, CONTEXT)?.before_right_panel(),
            shown: (true, true),
        })
    }

    pub(super) fn widths(&self) -> String {
        let bars = [&self.sidebar, &self.context].map(|bar| {
            let (width, closed) = bar.kept();
            format!("{width} {}", if closed { "closed" } else { "open" })
        });
        bars.join(" ")
    }

    pub(super) fn restore(&mut self, widths: &str) {
        let mut words = widths.split_whitespace();
        for bar in [&mut self.sidebar, &mut self.context] {
            let (Some(Ok(width)), Some(state)) = (words.next().map(str::parse), words.next())
            else {
                return;
            };
            let _ = bar.restore(width, state == "closed");
        }
    }

    pub(super) fn fit(&mut self, width: f64) -> Result<()> {
        let (left_min, _, left_max) = SIDEBAR;
        let (right_min, _, right_max) = CONTEXT;
        let room = width - BAR_WIDTH * 2.0 - BODY_MIN;
        let left = self.sidebar.limit(left_min, left_max)?;
        let right = (room - left).clamp(right_min, right_max);
        let right = self.context.limit(right_min, right)?;
        let left = (room - right).clamp(left_min, left_max);
        let left = self.sidebar.limit(left_min, left)?;
        self.shown = (true, left + right <= room);
        if self.shown.1 {
            return Ok(());
        }
        let room = room + BAR_WIDTH;
        let left = self
            .sidebar
            .limit(left_min, room.clamp(left_min, left_max))?;
        self.shown.0 = left <= room;
        Ok(())
    }
}

fn fixed(length: f64, child: Node) -> Node {
    let child = Box::new(child);
    Node::Fixed { length, child }
}

fn stack(area: Area, axis: Axis, gap: f64, children: Vec<Node>) -> Node {
    Node::Stack {
        id: area.id(),
        axis,
        gap,
        children,
    }
}

fn padded(area: Area, x: f64, y: f64, child: Node) -> Node {
    let child = Node::Padding {
        top: y,
        right: x,
        bottom: y,
        left: x,
        child: Box::new(child),
    };
    stack(area, Axis::Column, 0.0, vec![child])
}

fn leaf(area: Area) -> Node {
    Node::Leaf(area.id())
}

fn toolbar() -> Node {
    let left = vec![fixed(80.0, leaf(Area::SidebarButton)), leaf(Area::Title)];
    let right = vec![
        leaf(Area::ToolbarSpace),
        fixed(64.0, leaf(Area::ContextButton)),
    ];
    let groups = vec![
        stack(Area::ToolbarLeft, Axis::Row, GAP * 2.0, left),
        fixed(240.0, leaf(Area::PaletteButton)),
        stack(Area::ToolbarRight, Axis::Row, 0.0, right),
    ];
    padded(
        Area::Toolbar,
        GAP,
        GAP,
        stack(Area::ToolbarRow, Axis::Row, GAP, groups),
    )
}

fn window(panes: &Panes, shape: &Shape, height: f64) -> Node {
    let mut middle = Vec::new();
    if panes.shown.0 {
        let mut rows = vec![leaf(Area::Tree)];
        if shape.space {
            let buttons = [Area::AgentButton, Area::TerminalButton];
            rows.extend(buttons.map(|button| fixed(OPEN_HEIGHT, leaf(button))));
        }
        let rows = stack(Area::SidebarRows, Axis::Column, GAP, rows);
        middle.push(fixed(
            panes.sidebar.width(),
            padded(Area::Sidebar, GAP, GAP, rows),
        ));
        middle.push(fixed(BAR_WIDTH, leaf(Area::SidebarBar)));
    }
    let body = vec![fixed(TAB_HEIGHT, leaf(Area::Tabs)), leaf(Area::Page)];
    middle.push(stack(Area::Body, Axis::Column, 0.0, body));
    if panes.shown.1 {
        middle.push(fixed(BAR_WIDTH, leaf(Area::ContextBar)));
        let room = height - TOOLBAR_HEIGHT - STATUS_HEIGHT;
        let most = (room * ASK_SHARE).floor().clamp(ASK_TEXT.0, ASK_TEXT.1);
        let ask = shape.ask.map(|text| {
            let text = text.ceil().clamp(ASK_TEXT.0, most);
            ASK_HEAD + text + ASK_FOOT
        });
        let half = ((room - ask.unwrap_or_default()) / 2.0).floor();
        let ask = ask.map(|height| fixed(height, leaf(Area::Ask)));
        let mut parts: Vec<_> = ask.into_iter().collect();
        let (summary, rest) = match (shape.summary, shape.body) {
            (summary, Body::Talk(Foot { notes: false, .. })) | (summary @ None, _) => {
                (summary, leaf(Area::Rest))
            }
            (Some(height), _) => (
                Some(height.min(half.max(SUMMARY_LEAST))),
                padded(Area::RecordsPane, GAP, GAP, leaf(Area::Records)),
            ),
        };
        parts.extend(summary.map(|height| fixed(height, leaf(Area::Summary))));
        parts.push(rest);
        let context = stack(Area::Context, Axis::Column, 0.0, parts);
        middle.push(fixed(panes.context.width(), context));
    }
    let rows = vec![
        fixed(TOOLBAR_HEIGHT, toolbar()),
        stack(Area::Middle, Axis::Row, 0.0, middle),
        fixed(STATUS_HEIGHT, leaf(Area::Status)),
    ];
    stack(Area::Window, Axis::Column, 0.0, rows)
}

fn talk(page: Rect, shown: Foot) -> Result<Vec<(Id, Rect)>> {
    let column = column(page)?;
    let button = FOOT_BUTTON.min(column.w());
    let send = column.right() - button;
    let halt = (send - GAP - FOOT_BUTTON).max(column.x());
    let words = if shown.halt { halt } else { send } - GAP;
    let buttons = [
        (Area::Choice, CHOICE_WIDTH, shown.choice),
        (Area::Manner, MANNER_WIDTH, shown.manner),
        (Area::Scope, 160.0, shown.scope),
        (Area::Cap, CAP_WIDTH, shown.cap),
    ];
    let buttons = buttons.into_iter().filter(|(_, _, shown)| *shown);
    let wanted: f64 = buttons.clone().map(|(_, width, _)| width + GAP).sum();
    let mut x = column.x();
    let state = if shown.choice {
        SENDING_WIDTH
    } else {
        STATE_WIDTH
    };
    let beside = words - x - state;
    let is_tight = beside < wanted * TIGHTEST;
    let (room, lift) = if is_tight {
        (column.w() + GAP, OPEN_HEIGHT + GAP)
    } else {
        (beside, 0.0)
    };
    let foot = (page.bottom() - FOOT_HEIGHT - lift).max(page.y());
    let composer = (foot - COMPOSER_HEIGHT).max(page.y());
    let row_at = |y: f64, x: f64, w: f64| {
        let top = (y + GAP).min(page.bottom());
        Rect::new(x, top, w.max(0.0), OPEN_HEIGHT.min(page.bottom() - top))
    };
    let row = |x: f64, w: f64| row_at(foot + lift, x, w);
    let whole = |y: f64, h: f64| Rect::new(page.x(), y, page.w(), h);
    let above = if shown.cited { CITED_HEIGHT } else { 0.0 };
    let above = (composer - above).max(page.y());
    let mut parts = vec![
        (Area::Feed.id(), whole(page.y(), above - page.y())?),
        (
            Area::Cited.id(),
            Rect::new(column.x(), above, column.w(), composer - above)?,
        ),
        (Area::Composer.id(), whole(composer, foot - composer)?),
        (Area::Send.id(), row(send, button)?),
    ];
    if shown.halt {
        parts.push((Area::Halt.id(), row(halt, send - GAP - halt)?));
    }
    let share = (room / wanted.max(GAP)).clamp(0.0, 1.0);
    let even = room / buttons.clone().count().max(1) as f64;
    for (area, width, _) in buttons {
        let shared = if share < CROWDED {
            even
        } else {
            (width + GAP) * share
        };
        let width = (shared - GAP).floor();
        parts.push((area.id(), row_at(foot, x, width)?));
        x += width + GAP;
    }
    let x = if is_tight { column.x() } else { x };
    parts.push((Area::Foot.id(), row(x, words - x)?));
    Ok(parts)
}

fn ask(card: Rect) -> Result<[(Id, Rect); 3]> {
    let (x, w) = (card.x() + GAP * 2.0, (card.w() - GAP * 4.0).max(0.0));
    let top = (card.y() + ASK_HEAD).min(card.bottom());
    let end = (card.bottom() - ASK_FOOT).max(top);
    let row = (end + GAP).min(card.bottom());
    let half = ((w - GAP) / 2.0).floor().max(0.0);
    let button = |x: f64| Rect::new(x, row, half, OPEN_HEIGHT.min(card.bottom() - row));
    Ok([
        (Area::AskText.id(), Rect::new(x, top, w, end - top)?),
        (Area::Allow.id(), button(x)?),
        (Area::Refuse.id(), button(x + half + GAP)?),
    ])
}

pub(super) fn regions(panes: &Panes, shape: &Shape, size: Size) -> Result<Regions> {
    let whole = Rect::new(0.0, 0.0, size.w(), size.h())?;
    let mut regions = layout(&window(panes, shape, size.h()), whole)?;
    let of = |area: Area| {
        let found = regions.iter().find(|(id, _)| *id == area.id());
        found.map_or(Rect::ZERO, |(_, rect)| *rect)
    };
    let (page, card, body) = (of(Area::Page), of(Area::Ask), shape.body);
    let middle = |w: f64| (page.x() + (page.w() - w) / 2.0).floor();
    if body == Body::Start {
        let w = OPEN_WIDTH.min(page.w());
        let y = (page.y() + page.h() / 2.0).floor();
        let h = OPEN_HEIGHT.min(page.bottom() - y);
        regions.push((Area::OpenButton.id(), Rect::new(middle(w), y, w, h)?));
    }
    if let Body::Talk(foot) = body {
        regions.extend(talk(page, foot)?);
    }
    if card.w() > 0.0 {
        regions.extend(ask(card)?);
    }
    if body == Body::Search {
        let w = SEARCH_WIDTH.min((page.w() - PALETTE_MARGIN * 2.0).max(0.0));
        let top = PALETTE_MARGIN.min(page.h());
        let field = FIELD_HEIGHT.min(page.h() - top);
        let list = (top + field + GAP).min(page.h());
        let row = |y: f64, h: f64| Rect::new(middle(w), page.y() + y, w, h);
        regions.push((Area::SearchField.id(), row(top, field)?));
        regions.push((Area::Found.id(), row(list, page.h() - list)?));
    }
    if let Some(rows) = shape.palette {
        let w = PALETTE_WIDTH.min((size.w() - PALETTE_MARGIN * 2.0).max(0.0));
        let x = ((size.w() - w) / 2.0).floor();
        let top = PALETTE_TOP + GAP;
        let list = top + FIELD_HEIGHT + GAP;
        let fitting = ((size.h() - list - GAP) / Tree::ROW_HEIGHT)
            .floor()
            .max(0.0);
        let rows = (rows.clamp(1, PALETTE_ROWS) as f64).min(fitting) * Tree::ROW_HEIGHT;
        let inner = (w - GAP * 2.0).max(0.0);
        regions.extend([
            (Area::Scrim.id(), whole),
            (
                Area::Palette.id(),
                Rect::new(x, PALETTE_TOP, w, list + rows + GAP - PALETTE_TOP)?,
            ),
            (
                Area::Field.id(),
                Rect::new(x + GAP, top, inner, FIELD_HEIGHT)?,
            ),
            (Area::Results.id(), Rect::new(x + GAP, list, inner, rows)?),
        ]);
    }
    Ok(Regions(regions))
}
