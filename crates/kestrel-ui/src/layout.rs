use crate::{Error, Id, Rect, Result};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Axis {
    Row,
    Column,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Leaf(Id),
    Fixed {
        length: f64,
        child: Box<Node>,
    },
    Stack {
        id: Id,
        axis: Axis,
        gap: f64,
        children: Vec<Node>,
    },
    Split {
        id: Id,
        axis: Axis,
        first: f64,
        bar: f64,
        children: Box<[Node; 2]>,
    },
    Padding {
        top: f64,
        right: f64,
        bottom: f64,
        left: f64,
        child: Box<Node>,
    },
}

fn length(value: f64) -> Result<f64> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(Error::Invalid("layout length"))
    }
}

fn bounded(start: f64, size: f64, end: f64) -> f64 {
    if start + size <= end {
        return size;
    }
    let clipped = end - start;
    if start + clipped > end {
        clipped.next_down()
    } else {
        clipped
    }
}

impl Axis {
    fn extent(self, r: Rect) -> f64 {
        match self {
            Self::Row => r.w(),
            Self::Column => r.h(),
        }
    }

    fn take(self, r: &mut Rect, requested: f64) -> Result<Rect> {
        let (start, end) = match self {
            Self::Row => (r.x(), r.right()),
            Self::Column => (r.y(), r.bottom()),
        };
        let size = requested.min(self.extent(*r));
        let next = start + size;
        let rest = bounded(next, self.extent(*r) - size, end);
        let rect = |pos, len| match self {
            Self::Row => Rect::new(pos, r.y(), len, r.h()),
            Self::Column => Rect::new(r.x(), pos, r.w(), len),
        };
        let part = rect(start, size)?;
        *r = rect(next, rest)?;
        Ok(part)
    }
}

#[derive(Default)]
struct Layout {
    count: usize,
    ids: HashSet<Id>,
    regions: Vec<(Id, Rect)>,
}

impl Layout {
    fn record(&mut self, id: Id, r: Rect) -> Result<()> {
        if !self.ids.insert(id) {
            return Err(Error::Invalid("duplicate layout id"));
        }
        self.regions.push((id, r));
        Ok(())
    }

    fn visit(&mut self, node: &Node, mut area: Rect, depth: usize, in_stack: bool) -> Result<()> {
        if depth > 64 {
            return Err(Error::Limit("layout depth"));
        }
        self.count += 1;
        if self.count > 100_000 {
            return Err(Error::Limit("layout nodes"));
        }
        match node {
            Node::Leaf(id) => self.record(*id, area),
            Node::Fixed { child, .. } => {
                if !in_stack {
                    return Err(Error::Invalid("fixed parent"));
                }
                self.visit(child, area, depth + 1, false)
            }
            Node::Padding {
                top,
                right,
                bottom,
                left,
                child,
            } => {
                Axis::Row.take(&mut area, length(*left)?)?;
                Axis::Column.take(&mut area, length(*top)?)?;
                let w = (area.w() - length(*right)?).max(0.0);
                let h = (area.h() - length(*bottom)?).max(0.0);
                self.visit(
                    child,
                    Rect::new(area.x(), area.y(), w, h)?,
                    depth + 1,
                    false,
                )
            }
            Node::Split {
                id,
                axis,
                first,
                bar,
                children,
            } => {
                let total = axis.extent(area);
                let bar = length(*bar)?.min(total);
                let available = total - bar;
                let requested = length(*first)?.min(available);
                let first = axis.take(&mut area, requested)?;
                self.record(*id, axis.take(&mut area, bar)?)?;
                let [a, b] = children.as_ref();
                self.visit(a, first, depth + 1, false)?;
                let second = axis.take(&mut area, available - requested)?;
                self.visit(b, second, depth + 1, false)
            }
            Node::Stack {
                id,
                axis,
                gap,
                children,
            } => {
                self.record(*id, area)?;
                if children.len() > 100_000 - self.count {
                    return Err(Error::Limit("layout nodes"));
                }
                let gap = length(*gap)?;
                let mut budget =
                    (axis.extent(area) - gap * children.len().saturating_sub(1) as f64).max(0.0);
                let mut free = budget;
                let mut flex = 0u32;
                for child in children {
                    if let Node::Fixed { length: n, .. } = child {
                        free = (free - length(*n)?).max(0.0);
                    } else {
                        flex += 1;
                    }
                }
                let share = (free / f64::from(flex.max(1))).floor();
                for (i, child) in children.iter().enumerate() {
                    if i > 0 {
                        axis.take(&mut area, gap)?;
                    }
                    let size = if let Node::Fixed { length, .. } = child {
                        let n = length.min(budget);
                        budget -= n;
                        n
                    } else {
                        flex -= 1;
                        if flex == 0 {
                            free
                        } else {
                            free -= share;
                            share
                        }
                    };
                    self.visit(child, axis.take(&mut area, size)?, depth + 1, true)?;
                }
                Ok(())
            }
        }
    }
}

pub fn layout(root: &Node, bounds: Rect) -> Result<Vec<(Id, Rect)>> {
    let mut state = Layout::default();
    state.visit(root, bounds, 1, false)?;
    Ok(state.regions)
}
