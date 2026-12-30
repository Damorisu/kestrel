use super::{
    CARD_WIDTH, CELL_ROW, Card, DETAIL, End, FOOT, Flow, Grid, HEADER, PORT_ROW, Port, Side, Wire,
    along, bends,
};
use crate::{
    Builder, Command, Label, Measure, Point, Rect, Result, Role, Theme,
    widget::{EDGE, FOCUS_EDGE, PADDING, fill, surface},
};
use std::cmp::Ordering;

const GRID: f64 = 32.0;
const CARD_RADIUS: f64 = 8.0;
const CELL_RADIUS: f64 = 4.0;
const DOT: f64 = 8.0;
const TITLE: f64 = 28.0;
const THIN: f64 = 1.5;
const THICK: f64 = 2.5;
const ARROW: (f64, f64) = (7.0, 4.0);
const BADGE: f64 = 16.0;
const BADGE_PLACES: [f64; 5] = [0.5, 0.35, 0.65, 0.2, 0.8];
const NEAR_AN_END: f64 = 0.3;

struct Pen<'a> {
    theme: &'a Theme,
    measure: &'a dyn Measure,
    out: &'a mut Builder,
}

#[derive(Clone, Copy)]
enum Align {
    Start,
    Center,
    End,
}

impl Pen<'_> {
    fn fill(&mut self, rect: Rect, radius: f64, role: Role) -> Result<()> {
        fill(rect, radius, self.theme.color(role), self.out)
    }

    fn dot(&mut self, (x, y): (f64, f64), size: f64, role: Role) -> Result<()> {
        let area = Rect::new(x - size / 2.0, y - size / 2.0, size, size)?;
        self.fill(area, size / 2.0, role)
    }

    fn line(&mut self, from: (f64, f64), to: (f64, f64), width: f64, role: Role) -> Result<()> {
        self.out.push(Command::Line {
            from: Point::new(from.0, from.1)?,
            to: Point::new(to.0, to.1)?,
            width,
            color: self.theme.color(role),
        })
    }

    fn text(&mut self, label: &Label, area: Rect, align: Align, role: Role) -> Result<()> {
        let area = match align {
            Align::End => {
                let width = label.width(self.measure)?.ceil().min(area.w());
                Rect::new(area.right() - width, area.y(), width, area.h())?
            }
            Align::Start | Align::Center => area,
        };
        let centered = matches!(align, Align::Center);
        label.draw(
            area,
            centered,
            self.theme.color(role),
            self.measure,
            self.out,
        )
    }

    fn clipped(&mut self, area: Rect, draw: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        self.out.push(Command::PushClip(area))?;
        draw(self)?;
        self.out.push(Command::PopClip)
    }
}

impl Flow {
    pub(super) fn draw(
        &self,
        area: Rect,
        theme: &Theme,
        measure: &dyn Measure,
        out: &mut Builder,
    ) -> Result<()> {
        let (canvas, table) = self.split(area)?;
        let mut pen = Pen {
            theme,
            measure,
            out,
        };
        pen.fill(canvas, 0.0, Role::Background)?;
        pen.clipped(canvas, |pen| self.draw_canvas(pen, canvas))?;
        if table.h() > 0.0 {
            pen.fill(table, 0.0, Role::Panel)?;
            pen.clipped(table, |pen| self.draw_table(pen, table))?;
        }
        if self.focused && self.picked.is_none() {
            let (x, y, w, h) = (canvas.x(), canvas.y(), canvas.w(), canvas.h());
            let edge = FOCUS_EDGE.min(w).min(h);
            for (x, y, w, h) in [
                (x, y, w, edge),
                (x, y + h - edge, w, edge),
                (x, y, edge, h),
                (x + w - edge, y, edge, h),
            ] {
                pen.fill(Rect::new(x, y, w, h)?, 0.0, Role::Focus)?;
            }
        }
        Ok(())
    }

    fn draw_canvas(&self, pen: &mut Pen<'_>, canvas: Rect) -> Result<()> {
        let (dx, dy) = self.offset(canvas);
        let steps = |start: f64, length: f64, moved: f64| {
            let first = moved.rem_euclid(GRID);
            let count = ((length - first) / GRID).ceil().max(0.0) as usize;
            (0..count).map(move |step| start + first + step as f64 * GRID)
        };
        for x in steps(canvas.x(), canvas.w(), dx) {
            pen.fill(Rect::new(x, canvas.y(), 1.0, canvas.h())?, 0.0, Role::Panel)?;
        }
        for y in steps(canvas.y(), canvas.h(), dy) {
            pen.fill(Rect::new(canvas.x(), y, canvas.w(), 1.0)?, 0.0, Role::Panel)?;
        }
        let origin = (canvas.x() + dx, canvas.y() + dy);
        let mut counts = Vec::new();
        for related in [false, true] {
            for wire in &self.wires {
                if self.relates(wire.from.card, wire.to.card) == related
                    && let Some(curve) = self.visible(wire, origin, canvas)
                {
                    let look = match (related, self.picked) {
                        (false, _) => (EDGE, Role::Track),
                        (true, None) => (THIN, wire.tone),
                        (true, Some(_)) => (THICK, wire.tone),
                    };
                    draw_wire(pen, &curve, wire.to.side, look)?;
                    if related {
                        counts.push((wire, curve));
                    }
                }
            }
        }
        let mut taken = Vec::with_capacity(counts.len());
        for (wire, curve) in &counts {
            taken.extend(self.draw_count(pen, (wire, curve), origin, &taken)?);
        }
        for card in &self.cards {
            let area = card.area(origin)?;
            if area.intersect(canvas).is_some() {
                self.draw_card(pen, card, area)?;
            }
        }
        Ok(())
    }

    fn is_covered(&self, area: Rect, origin: (f64, f64)) -> Result<bool> {
        for card in &self.cards {
            if card.area(origin)?.intersect(area).is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn visible(&self, wire: &Wire, origin: (f64, f64), canvas: Rect) -> Option<[(f64, f64); 4]> {
        let curve = self.curve(wire)?;
        let curve = curve.map(|(x, y)| (x + origin.0, y + origin.1));
        let outside = |low: f64, high: f64, at: fn(&(f64, f64)) -> f64| {
            curve.iter().map(at).all(|at| at < low) || curve.iter().map(at).all(|at| at > high)
        };
        let gone = outside(canvas.x(), canvas.right(), |point| point.0)
            || outside(canvas.y(), canvas.bottom(), |point| point.1);
        (!gone).then_some(curve)
    }

    fn draw_count(
        &self,
        pen: &mut Pen<'_>,
        (wire, curve): (&Wire, &[(f64, f64); 4]),
        origin: (f64, f64),
        taken: &[Rect],
    ) -> Result<Option<Rect>> {
        let width = (wire.count.width(pen.measure)? + PADDING).ceil().max(BADGE);
        let badge = |t: f64| {
            let (x, y) = along(curve, t);
            Rect::new(x - width / 2.0, y - BADGE / 2.0, width, BADGE)
        };
        let wires = |end: End| {
            let card = self.cards.get(end.card);
            card.map_or(0, |card| card.wires(end.side, end.row))
        };
        let least_crowded = match wires(wire.from).cmp(&wires(wire.to)) {
            Ordering::Less => NEAR_AN_END,
            Ordering::Equal => 0.5,
            Ordering::Greater => 1.0 - NEAR_AN_END,
        };
        for t in [least_crowded].into_iter().chain(BADGE_PLACES) {
            let area = badge(t)?;
            let is_free = taken.iter().all(|other| other.intersect(area).is_none());
            if is_free && !self.is_covered(area, origin)? {
                let edge = (wire.tone, EDGE);
                let face = surface(area, BADGE / 2.0, edge, Role::Bar, pen.theme, pen.out)?;
                pen.text(&wire.count, face, Align::Center, Role::Text)?;
                return Ok(Some(area));
            }
        }
        Ok(None)
    }

    fn draw_card(&self, pen: &mut Pen<'_>, card: &Card, area: Rect) -> Result<()> {
        let edge = match (self.holds(card.id), self.focused) {
            (false, _) => (Role::Track, EDGE),
            (true, false) => (Role::Focus, EDGE),
            (true, true) => (Role::Focus, FOCUS_EDGE),
        };
        surface(area, CARD_RADIUS, edge, Role::Panel, pen.theme, pen.out)?;
        let (x, y, right) = (area.x() + PADDING, area.y(), area.right() - PADDING);
        pen.dot((x + DOT / 2.0, y + TITLE / 2.0), DOT, card.tone)?;
        let state = card.state.width(pen.measure)?.ceil().min(CARD_WIDTH / 2.0);
        let place = Rect::new(right - state, y, state, TITLE)?;
        pen.text(&card.state, place, Align::Start, Role::Muted)?;
        let inner = x + DOT + PADDING;
        let title = Rect::new(inner, y, right - state - PADDING - inner, TITLE)?;
        pen.text(&card.title, title, Align::Start, Role::Text)?;
        let kind = Rect::new(inner, y + TITLE - 4.0, right - inner, HEADER - TITLE)?;
        pen.text(&card.kind, kind, Align::Start, Role::Muted)?;
        let rule = Rect::new(
            area.x() + EDGE,
            y + HEADER - 3.0,
            area.w() - EDGE * 2.0,
            EDGE,
        )?;
        pen.fill(rule, 0.0, Role::Track)?;
        for (side, ports) in [(Side::Left, &card.left), (Side::Right, &card.right)] {
            for (row, port) in ports.iter().enumerate() {
                draw_port(pen, port, side, area, row)?;
            }
        }
        if let Some(detail) = &card.detail {
            let top = area.bottom() - FOOT - DETAIL + PADDING / 2.0;
            let place = Rect::new(x, top, right - x, DETAIL - PADDING / 2.0)?;
            pen.fill(place, CELL_RADIUS, Role::Background)?;
            let text = Rect::new(x + PADDING, top, right - x - PADDING * 2.0, place.h())?;
            pen.text(detail, text, Align::Start, Role::Text)?;
        }
        Ok(())
    }

    fn draw_table(&self, pen: &mut Pen<'_>, area: Rect) -> Result<()> {
        let grid = self.table(area)?;
        let Grid { view, cell, scroll } = grid;
        let moved = scroll.position();
        let count = self.cards.len() + 1;
        let rows = scroll.rows(CELL_ROW, count)?;
        let first = (moved.x() / cell).floor() as usize;
        let columns = first..(((moved.x() + view.w()) / cell).ceil() as usize).min(count);
        let left = |column: usize| view.x() + column as f64 * cell - moved.x();
        let top = |row: usize| view.y() + row as f64 * CELL_ROW - moved.y();
        let name = |index: usize| {
            self.cards
                .get(index)
                .map_or(&self.total, |card| &card.title)
        };
        let ink = |index: usize, sending: bool| match self.cards.get(index) {
            Some(card) if self.heads(card.id, sending) => Role::Focus,
            Some(_) => Role::Text,
            None => Role::Muted,
        };
        let names = Rect::new(area.x(), view.y(), view.x() - area.x(), view.h())?;
        let head = Rect::new(view.x(), area.y(), view.w(), view.y() - area.y())?;
        let padded = |area: Rect| {
            let gap = PADDING.min(area.w() / 2.0);
            Rect::new(area.x() + gap, area.y(), area.w() - gap * 2.0, area.h())
        };
        let corner = Rect::new(names.x(), head.y(), names.w(), head.h())?;
        pen.text(&self.corner, padded(corner)?, Align::Start, Role::Muted)?;
        pen.clipped(head, |pen| {
            for column in columns.clone() {
                let place = Rect::new(left(column), head.y(), cell, CELL_ROW)?;
                pen.text(
                    name(column),
                    padded(place)?,
                    Align::Center,
                    ink(column, false),
                )?;
            }
            Ok(())
        })?;
        pen.clipped(names, |pen| {
            for row in rows.clone() {
                let place = Rect::new(names.x(), top(row), names.w(), CELL_ROW)?;
                pen.text(name(row), padded(place)?, Align::Start, ink(row, true))?;
            }
            Ok(())
        })?;
        pen.clipped(view, |pen| {
            for row in rows {
                for column in columns.clone() {
                    let place = Rect::new(left(column), top(row), cell, CELL_ROW)?;
                    self.draw_cell(pen, place, row, column)?;
                }
            }
            Ok(())
        })?;
        let tracks = Rect::new(
            view.x(),
            view.y(),
            area.right() - view.x(),
            area.bottom() - view.y(),
        )?;
        pen.clipped(tracks, |pen| scroll.paint(tracks, pen.theme, pen.out))?;
        pen.fill(
            Rect::new(area.x(), area.y(), area.w(), EDGE)?,
            0.0,
            Role::Track,
        )
    }

    fn draw_cell(&self, pen: &mut Pen<'_>, place: Rect, row: usize, column: usize) -> Result<()> {
        let gap = EDGE.min(place.w() / 2.0).min(place.h() / 2.0);
        let inner = Rect::new(
            place.x() + gap,
            place.y() + gap,
            place.w() - gap * 2.0,
            place.h() - gap * 2.0,
        )?;
        let last = self.cards.len();
        if row == last || column == last {
            let sum = match (self.sent.get(row), self.received.get(column)) {
                (Some(sent), _) => sent,
                (None, Some(received)) => received,
                (None, None) => &self.everything,
            };
            return pen.text(sum, inner, Align::Center, Role::Muted);
        }
        if row == column {
            return pen.fill(inner, CELL_RADIUS, Role::Bar);
        }
        let Some(cell) = self.cells.get(&(row, column)) else {
            return Ok(());
        };
        let (edge, face) = if self.picked.is_some() && self.relates(row, column) {
            ((Role::Focus, EDGE), Role::Selection)
        } else {
            ((Role::Track, 0.0), Role::Track)
        };
        surface(inner, CELL_RADIUS, edge, face, pen.theme, pen.out)?;
        if cell.tone != Role::Muted {
            let at = (inner.x() + PADDING, inner.y() + inner.h() / 2.0);
            pen.dot(at, DOT - 2.0, cell.tone)?;
        }
        pen.text(&cell.label, inner, Align::Center, Role::Text)
    }
}

fn draw_wire(
    pen: &mut Pen<'_>,
    curve: &[(f64, f64); 4],
    into: Side,
    (width, role): (f64, Role),
) -> Result<()> {
    for (from, to) in bends(curve).zip(bends(curve).skip(1)) {
        pen.line(from, to, width, role)?;
    }
    let ahead = match into {
        Side::Left => 1.0,
        Side::Right => -1.0,
    };
    let [.., (x, y)] = *curve;
    let (length, half) = ARROW;
    let tip = (x - ahead * (DOT / 2.0 + 1.0), y);
    for side in [-half, half] {
        pen.line(tip, (tip.0 - ahead * length, y + side), width, role)?;
    }
    Ok(())
}

fn draw_port(pen: &mut Pen<'_>, port: &Port, side: Side, card: Rect, row: usize) -> Result<()> {
    let y = card.y() + HEADER + row as f64 * PORT_ROW;
    let half = card.w() / 2.0 - PADDING;
    let (edge, x, align) = match side {
        Side::Left => (card.x(), card.x() + PADDING, Align::Start),
        Side::Right => (card.right(), card.x() + card.w() / 2.0, Align::End),
    };
    let at = (edge, y + PORT_ROW / 2.0);
    pen.dot(at, DOT, Role::Muted)?;
    if port.incoming {
        pen.dot(at, DOT - EDGE * 3.0, Role::Panel)?;
    }
    pen.text(
        &port.label,
        Rect::new(x, y, half, PORT_ROW)?,
        align,
        Role::Text,
    )
}
