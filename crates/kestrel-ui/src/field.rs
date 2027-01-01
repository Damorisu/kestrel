use crate::{
    Action, Builder, Command, Edit, EditState, Event, Face, Font, Id, Measure, Metrics, Point,
    PointerButton, PointerKind, Rect, Result, Role, Scroll, Size, Theme, Widget, visible,
    widget::{EDGE, FOCUS_EDGE, PADDING, RADIUS, baseline, fill, surface},
};
use std::ops::Range;

const FONT_PT: f64 = 13.0;
const CARET_WIDTH: f64 = 2.0;
const UNDERLINE_OFFSET: f64 = 2.0;
const UNDERLINE_WIDTH: f64 = 1.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    id: Id,
    state: EditState,
    hint: String,
    focused: bool,
    dragging: bool,
    scroll: Scroll,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldView {
    pub font: Font,
    pub text: Rect,
    pub baseline: f64,
    pub offset: f64,
}

struct Line<'a> {
    view: FieldView,
    metrics: Metrics,
    scroll: Scroll,
    value: &'a str,
    measure: &'a dyn Measure,
}

impl Line<'_> {
    fn x(&self, at: usize) -> Result<f64> {
        let x = self.measure.x(self.view.font, self.value, at)?;
        Ok(self.view.text.x() - self.view.offset + x)
    }

    fn span(&self, range: &Range<usize>) -> Result<(f64, f64)> {
        let (a, b) = (self.x(range.start)?, self.x(range.end)?);
        Ok((a.min(b), a.max(b)))
    }

    fn strip(&self, x: f64, width: f64) -> Result<Rect> {
        let Metrics {
            ascent, descent, ..
        } = self.metrics;
        Rect::new(x, self.view.baseline - ascent, width, ascent + descent)
    }
}

impl Field {
    pub fn new(id: Id, state: EditState) -> Self {
        Self {
            id,
            state,
            hint: String::new(),
            focused: false,
            dragging: false,
            scroll: Scroll::default(),
        }
    }

    pub fn with_hint(mut self, hint: &str) -> Result<Self> {
        self.hint = visible(hint)?;
        Ok(self)
    }

    pub const fn state(&self) -> &EditState {
        &self.state
    }

    pub fn hint(&self) -> &str {
        &self.hint
    }

    pub fn view(&self, area: Rect, measure: &dyn Measure) -> Result<FieldView> {
        Ok(self.line(area, measure)?.view)
    }

    pub fn caret(&self, area: Rect, measure: &dyn Measure) -> Result<Rect> {
        let line = self.line(area, measure)?;
        line.strip(line.x(self.state.cursor())?, CARET_WIDTH)
    }

    fn line<'a>(&'a self, area: Rect, measure: &'a dyn Measure) -> Result<Line<'a>> {
        let value = self.state.text();
        let font = Font::new(Face::System, FONT_PT)?;
        let metrics = measure.metrics(font, value)?;
        let padding = PADDING.min(area.w() / 2.0);
        let text = Rect::new(
            area.x() + padding,
            area.y(),
            area.w() - padding * 2.0,
            area.h(),
        )?;
        let caret = measure.x(font, value, self.state.cursor())?;
        let mut scroll = self.scroll;
        let width = metrics.width.max(caret) + CARET_WIDTH;
        scroll.resize(Size::new(width, 0.0)?, text.size())?;
        scroll.reveal(Rect::new(caret, 0.0, CARET_WIDTH, 0.0)?)?;
        let view = FieldView {
            font,
            text,
            baseline: baseline(area, &metrics),
            offset: scroll.position().x(),
        };
        Ok(Line {
            view,
            metrics,
            scroll,
            value,
            measure,
        })
    }

    fn hit(&self, area: Rect, measure: &dyn Measure, x: f64) -> Result<usize> {
        let view = self.view(area, measure)?;
        let x = x - view.text.x() + view.offset;
        measure.hit(view.font, self.state.text(), x)
    }
}

impl Widget for Field {
    fn event(
        &mut self,
        event: &Event,
        area: Rect,
        measure: &dyn Measure,
    ) -> Result<Option<Action>> {
        let mut next = self.clone();
        match event {
            Event::Edit(edit) => next.state.apply(edit.clone())?,
            Event::Pointer(pointer) => {
                let position = pointer.position();
                match (pointer.kind(), pointer.button()) {
                    (PointerKind::Down, Some(PointerButton::Left)) if area.contains(position) => {
                        let at = self.hit(area, measure, position.x())?;
                        next.state.apply(Edit::Select(at..at))?;
                        next.dragging = true;
                    }
                    (PointerKind::Drag, Some(PointerButton::Left)) if self.dragging => {
                        let at = self.hit(area, measure, position.x())?;
                        next.state.apply(Edit::Extend(at))?;
                    }
                    (PointerKind::Up, Some(PointerButton::Left)) | (PointerKind::Cancel, _) => {
                        next.dragging = false;
                    }
                    _ => {}
                }
            }
            Event::Focus(focused) => {
                next.state.apply(Edit::Unmark)?;
                next.focused = *focused;
                next.dragging = self.dragging && *focused;
            }
            _ => {}
        }
        next.scroll = next.line(area, measure)?.scroll;
        let edited = next.state.text() != self.state.text();
        *self = next;
        Ok(edited.then_some(Action::Edit(self.id)))
    }

    fn paint(
        &self,
        area: Rect,
        theme: &Theme,
        measure: &dyn Measure,
        out: &mut Builder,
    ) -> Result<()> {
        let edge = if self.focused {
            (Role::Focus, FOCUS_EDGE)
        } else {
            (Role::Track, EDGE)
        };
        surface(area, RADIUS, edge, Role::Background, theme, out)?;
        let line = self.line(area, measure)?;
        let selection = self.state.selection();
        out.push(Command::PushClip(line.view.text))?;
        if !selection.is_empty() {
            let (left, right) = line.span(&selection)?;
            let color = theme.color(Role::Selection);
            fill(line.strip(left, right - left)?, 0.0, color, out)?;
        }
        let x = line.view.text.x() - line.view.offset;
        let (text, role, x) = if line.value.is_empty() {
            (&*self.hint, Role::Muted, x + CARET_WIDTH * 2.0)
        } else {
            (line.value, Role::Text, x)
        };
        out.push(Command::Text {
            origin: Point::new(x, line.view.baseline)?,
            font: line.view.font,
            color: theme.color(role),
            text: text.to_owned(),
        })?;
        if let Some(marked) = self.state.marked() {
            let (left, right) = line.span(&marked)?;
            let y = line.view.baseline + UNDERLINE_OFFSET;
            out.push(Command::Line {
                from: Point::new(left, y)?,
                to: Point::new(right, y)?,
                width: UNDERLINE_WIDTH,
                color: theme.color(Role::Focus),
            })?;
        }
        if self.focused && selection.is_empty() {
            let x = line.x(self.state.cursor())?;
            let color = theme.color(Role::Focus);
            fill(line.strip(x, CARET_WIDTH)?, 0.0, color, out)?;
        }
        out.push(Command::PopClip)
    }
}
