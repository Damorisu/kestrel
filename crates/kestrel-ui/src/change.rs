use crate::{Command, DisplayList, Rect};

const MAX_AREAS: usize = 16;
const REACH: usize = 64;
const SNAP: f64 = 1.0;

#[derive(Clone, Copy, PartialEq)]
struct Mark<'a> {
    clip: Rect,
    command: &'a Command,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Areas(Vec<Rect>);

impl Areas {
    pub fn add(&mut self, area: Rect) {
        let mut joined = area;
        while let Some(at) = self.next_to_join(joined) {
            joined = joined.union(self.0.swap_remove(at));
        }
        self.0.push(joined);
    }

    fn next_to_join(&self, area: Rect) -> Option<usize> {
        let is_full = self.0.len() >= MAX_AREAS;
        let mut areas = self.0.iter();
        areas.position(|known| is_full || known.intersect(area).is_some())
    }

    pub fn list(&self) -> &[Rect] {
        &self.0
    }

    pub fn around(&self) -> Option<Rect> {
        self.0.iter().copied().reduce(Rect::union)
    }

    pub fn is_sparse(&self) -> bool {
        let size = |area: Rect| area.w() * area.h();
        let covered: f64 = self.0.iter().copied().map(size).sum();
        self.around()
            .is_none_or(|around| covered * 2.0 < size(around))
    }
}

impl From<Rect> for Areas {
    fn from(area: Rect) -> Self {
        Self(vec![area])
    }
}

impl Command {
    pub fn area(&self, clip: Rect) -> Option<Rect> {
        let (left, top, right, bottom) = match self {
            Self::Picture { rect, .. } | Self::Fill { rect, .. } | Self::PushClip(rect) => {
                (rect.x(), rect.y(), rect.right(), rect.bottom())
            }
            Self::Polygon { points, .. } => {
                let p = points.first()?;
                points
                    .iter()
                    .fold((p.x(), p.y(), p.x(), p.y()), |(l, t, r, b), q| {
                        (l.min(q.x()), t.min(q.y()), r.max(q.x()), b.max(q.y()))
                    })
            }
            Self::Line {
                from, to, width, ..
            } => {
                let reach = width / 2.0 + SNAP;
                (
                    from.x().min(to.x()) - reach,
                    from.y().min(to.y()) - reach,
                    from.x().max(to.x()) + reach,
                    from.y().max(to.y()) + reach,
                )
            }
            Self::Text { origin, font, .. } => (
                origin.x() - font.pt(),
                origin.y() - font.pt() * 2.0,
                clip.right(),
                origin.y() + font.pt(),
            ),
            Self::PopClip => return None,
        };
        let (left, top) = (left.max(clip.x()), top.max(clip.y()));
        let (right, bottom) = (right.min(clip.right()), bottom.min(clip.bottom()));
        if left >= right || top >= bottom {
            return None;
        }
        let (left, top) = (left.floor(), top.floor());
        Rect::new(left, top, right.ceil() - left, bottom.ceil() - top).ok()
    }
}

impl DisplayList {
    pub fn changes(&self, before: &Self) -> Areas {
        let whole = self.size().rect();
        if self.size() != before.size() {
            return whole.into();
        }
        let (old, new) = (before.marks(), self.marks());
        let (old, new) = without_common_ends(&old, &new);
        let mut areas = Areas::default();
        for mark in differing(old, new) {
            let area = mark.command.area(mark.clip);
            if let Some(area) = area.and_then(|area| area.intersect(whole)) {
                areas.add(area);
            }
        }
        areas
    }

    fn marks(&self) -> Vec<Mark<'_>> {
        let mut clips = vec![self.size().rect()];
        let mut marks = Vec::new();
        for command in self.commands() {
            let Some(&clip) = clips.last() else { break };
            match command {
                Command::PushClip(rect) => clips.push(clip.intersect(*rect).unwrap_or(Rect::ZERO)),
                Command::PopClip => {
                    clips.pop();
                }
                _ if command.area(clip).is_some() => marks.push(Mark { clip, command }),
                _ => {}
            }
        }
        marks
    }
}

fn without_common_ends<'a, 'b>(
    old: &'a [Mark<'b>],
    new: &'a [Mark<'b>],
) -> (&'a [Mark<'b>], &'a [Mark<'b>]) {
    let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let old = old.get(head..).unwrap_or_default();
    let new = new.get(head..).unwrap_or_default();
    let ends = old.iter().rev().zip(new.iter().rev());
    let tail = ends.take_while(|(a, b)| a == b).count();
    let old = old.get(..old.len() - tail).unwrap_or_default();
    let new = new.get(..new.len() - tail).unwrap_or_default();
    (old, new)
}

fn differing<'a, 'b>(mut old: &'a [Mark<'b>], mut new: &'a [Mark<'b>]) -> Vec<&'a Mark<'b>> {
    let mut marks = Vec::new();
    while let (Some(a), Some(b)) = (old.first(), new.first()) {
        let (lost, made) = if a == b {
            (0, 0)
        } else if let Some(skipped) = next_common(old, new) {
            skipped
        } else {
            break;
        };
        marks.extend(old.iter().take(lost).chain(new.iter().take(made)));
        old = old.get(lost + 1..).unwrap_or_default();
        new = new.get(made + 1..).unwrap_or_default();
    }
    marks.extend(old.iter().chain(new));
    marks
}

fn next_common(old: &[Mark<'_>], new: &[Mark<'_>]) -> Option<(usize, usize)> {
    let is_common = |&(lost, made): &(usize, usize)| {
        old.get(lost)
            .zip(new.get(made))
            .is_some_and(|(a, b)| a == b)
    };
    (1..=REACH).find_map(|far| {
        let pairs = (0..=far).flat_map(|near| [(near, far), (far, near)]);
        pairs.into_iter().find(is_common)
    })
}
