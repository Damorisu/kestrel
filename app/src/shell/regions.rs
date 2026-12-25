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
    TerminalButton,
    SidebarBar,
    Body,
    Tabs,
    Page,
    OpenButton,
    SearchField,
    Found,
    ContextBar,
    Context,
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Body {
    Start,
    Page,
    Search,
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

fn window(panes: &Panes, summary: Option<f64>, terminal: bool) -> Node {
    let mut middle = Vec::new();
    if panes.shown.0 {
        let button = fixed(OPEN_HEIGHT, leaf(Area::TerminalButton));
        let rows = [leaf(Area::Tree)].into_iter();
        let rows = rows.chain(terminal.then_some(button)).collect();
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
        let parts = summary.map_or_else(Vec::new, |height| {
            vec![
                fixed(height, leaf(Area::Summary)),
                padded(Area::RecordsPane, GAP, GAP, leaf(Area::Records)),
            ]
        });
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

pub(super) fn regions(
    panes: &Panes,
    palette: Option<usize>,
    summary: Option<f64>,
    terminal: bool,
    body: Body,
    size: Size,
) -> Result<Regions> {
    let whole = Rect::new(0.0, 0.0, size.w(), size.h())?;
    let mut regions = layout(&window(panes, summary, terminal), whole)?;
    let page = regions.iter().find(|(id, _)| *id == Area::Page.id());
    let page = page.map_or(Rect::ZERO, |(_, page)| *page);
    let middle = |w: f64| (page.x() + (page.w() - w) / 2.0).floor();
    if body == Body::Start {
        let w = OPEN_WIDTH.min(page.w());
        let y = (page.y() + page.h() / 2.0).floor();
        let h = OPEN_HEIGHT.min(page.bottom() - y);
        regions.push((Area::OpenButton.id(), Rect::new(middle(w), y, w, h)?));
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
    if let Some(rows) = palette {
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
