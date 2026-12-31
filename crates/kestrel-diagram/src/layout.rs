use super::{Access, Diagram, Dir, Event, Kind, Measure, ROOT, Result, Shape, Stroke, Why, flow};
use kestrel_ui::{Face, Font, PieceKind, Size, Span, Widths, mark_label, wrap};
const AXIS_GAP: f64 = 16.;
const EVENT_GAP: f64 = 8.;
const ACTOR_GAP: f64 = 36.;
const STEP_GAP: f64 = 16.;
const BRANCH_GAP: f64 = 16.;
const LEVEL_GAP: f64 = 40.;
const ACTIVE_WIDTH: f64 = 8.;
const MESSAGE_GAP: f64 = 6.;
const TITLE_GAP: f64 = 8.;
const FRAME_PAD: f64 = 12.;
const TEXT_PAD: f64 = 12.;
const ROW_PAD: f64 = 8.;

pub(crate) type Pt = (f64, f64);
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Card {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub shape: Shape,
    pub mask: bool,
    pub lines: Vec<(String, f64, f64, f64)>,
}
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Scene {
    pub cards: Vec<Card>,
    pub paths: Vec<(Vec<Pt>, Stroke)>,
}
#[derive(Debug, PartialEq)]
pub struct Picture {
    pub(crate) size: Size,
    pub(crate) scene: Scene,
}
impl Picture {
    pub fn size(&self) -> Size {
        self.size
    }
}
impl Scene {
    pub fn line(&mut self, a: Pt, b: Pt, dash: bool) {
        self.paths.push((
            vec![a, b],
            Stroke {
                dash,
                ..Stroke::default()
            },
        ))
    }
    pub fn shift(&mut self, x: f64, y: f64) {
        for c in &mut self.cards {
            c.x += x;
            c.y += y
        }
        for (p, _) in &mut self.paths {
            for v in p {
                v.0 += x;
                v.1 += y
            }
        }
    }
    fn bounds(&self) -> (f64, f64, f64, f64) {
        let mut l = f64::INFINITY;
        let mut t = l;
        let mut r = -l;
        let mut b = r;
        for c in &self.cards {
            l = l.min(c.x - c.w / 2.);
            t = t.min(c.y - c.h / 2.);
            r = r.max(c.x + c.w / 2.);
            b = b.max(c.y + c.h / 2.)
        }
        for (path, _) in &self.paths {
            for &(x, y) in path {
                l = l.min(x);
                t = t.min(y);
                r = r.max(x);
                b = b.max(y)
            }
        }
        (l, t, r, b)
    }
}
impl Card {
    pub fn place(mut self, x: f64, y: f64) -> Self {
        self.x = x;
        self.y = y;
        self
    }
    pub fn new(text: &str, shape: Shape, measure: &dyn Measure) -> Result<Self> {
        let font = Font::new(Face::System, 14.).map_err(|_| Why::Tangled)?;
        let metrics = |s: &str| {
            let v = measure.metrics(font, s).map_err(|_| Why::Tangled)?;
            if ![v.width, v.ascent, v.descent, v.leading]
                .iter()
                .all(|n| n.is_finite())
            {
                return Err(Why::Tangled);
            }
            Ok(v)
        };
        let mut c = Card {
            shape,
            ..Card::default()
        };
        if !text.is_empty() {
            let rows = wrap(
                &[Span { text, font }],
                220.,
                measure,
                &mut Widths::default(),
            )
            .map_err(|_| Why::Tangled)?;
            for row in rows {
                let mut line = String::new();
                for piece in row.pieces {
                    let part = text.get(piece.range).ok_or(Why::Tangled)?;
                    match piece.kind {
                        PieceKind::Text => line.push_str(part),
                        PieceKind::Tab => line.push(' '),
                        PieceKind::Mark => {
                            line.push_str(&mark_label(part).map_err(|_| Why::Tangled)?)
                        }
                    }
                }
                line.truncate(line.trim_end().len());
                let v = metrics(&line)?;
                let h = (v.ascent + v.descent + v.leading).max(16.);
                c.w = c.w.max(v.width);
                c.h += h;
                c.lines.push((line, h, v.ascent, v.width));
            }
        }
        c.w += TEXT_PAD * 2.;
        c.h += ROW_PAD * 2.;
        match shape {
            Shape::Diamond => {
                c.w *= 2.;
                c.h *= 2.
            }
            Shape::Circle | Shape::Ring => {
                c.w = c.w.hypot(c.h) + 8.;
                c.h = c.w
            }
            Shape::Pill => c.w += c.h,
            Shape::Cylinder => c.h += 26.,
            Shape::Round => c.w += 10.,
            Shape::Double => {
                c.w += 8.;
                c.h += 8.;
            }
            Shape::Hex
            | Shape::LeanL
            | Shape::LeanR
            | Shape::TrapB
            | Shape::TrapT
            | Shape::Flag => c.w += 24.,
            _ => {}
        }
        Ok(c)
    }
}
pub(crate) fn picture(diagram: &Diagram, width: f64, measure: &dyn Measure) -> Result<Picture> {
    let cards = diagram
        .nodes
        .iter()
        .map(|n| Card::new(&n.text, n.shape, measure))
        .collect::<Result<Vec<_>>>()?;
    let mut scene = match diagram.kind {
        Kind::Flowchart => flow::layout(diagram, cards, measure)?,
        Kind::Mindmap => mind(diagram, cards)?,
        Kind::Timeline => time(diagram, cards, width)?,
        Kind::Sequence => sequence(diagram, cards, measure)?,
    };
    let (l, t, r, b) = scene.bounds();
    if ![l, r, t, b].iter().all(|x| x.is_finite()) {
        return Err(Why::Tangled);
    }
    let mut w = r - l;
    let mut h = b - t;
    scene.shift(-l, -t);
    if let Some(title) = diagram.title() {
        let c = Card::new(title, Shape::Plain, measure)?;
        w = w.max(c.w);
        scene.shift((w - r + l) / 2., c.h);
        h += c.h;
        let y = c.h / 2.;
        scene.cards.insert(0, c.place(w / 2., y))
    }
    scene.shift(16., 16.);
    Ok(Picture {
        size: Size::new(w + 32., h + 32.).map_err(|_| Why::Tangled)?,
        scene,
    })
}
fn children(diagram: &Diagram, id: usize) -> Vec<usize> {
    diagram
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(i, n)| (n.parent == id).then_some(i))
        .collect()
}
fn mind(diagram: &Diagram, mut cards: Vec<Card>) -> Result<Scene> {
    let mut spans = vec![0.; cards.len()];
    let height = |kids: &[usize], spans: &[f64]| -> Result<f64> {
        let mut sum = 0.;
        for &child in kids {
            sum += spans.at(child)?;
        }
        Ok(sum)
    };
    for (id, card) in cards.iter().enumerate().rev() {
        let kids = children(diagram, id);
        let stack = height(&kids, &spans)?;
        *spans.edit(id)? = (card.h + BRANCH_GAP).max(stack);
    }

    let roots = children(diagram, 0);
    let mut cut = roots.len();
    if roots.len() >= 3 {
        let total = height(&roots, &spans)?;
        let mut right = 0.;
        let mut best = total;
        for (index, &child) in roots.iter().enumerate() {
            right += spans.at(child)?;
            let diff = (total - 2. * right).abs();
            if diff <= best {
                best = diff;
                cut = index + 1;
            }
        }
    }

    let (right, left) = roots.split_at(cut);
    let mut work = vec![(0, right.to_vec(), 1.), (0, left.to_vec(), -1.)];
    let mut scene = Scene::default();
    while let Some((id, kids, side)) = work.pop() {
        let parent = cards.at(id)?;
        let x = parent.x + side * parent.w / 2.;
        let y = parent.y;
        let bend = x + side * LEVEL_GAP / 2.;
        let edge = x + side * LEVEL_GAP;
        let mut top = y - height(&kids, &spans)? / 2.;
        for child in kids {
            let card = cards.edit(child)?;
            let span = *spans.at(child)?;
            card.x = edge + side * card.w / 2.;
            card.y = top + span / 2.;
            top += span;
            let path = vec![(x, y), (bend, y), (bend, card.y), (edge, card.y)];
            scene.paths.push((path, Stroke::default()));
            work.push((child, children(diagram, child), side));
        }
    }
    scene.cards = cards;
    Ok(scene)
}

fn time(diagram: &Diagram, cards: Vec<Card>, width: f64) -> Result<Scene> {
    let mut groups = vec![];
    let mut total = 0.;
    let mut max_w: f64 = 0.;
    let mut max_h: f64 = 0.;
    for group_id in children(diagram, ROOT) {
        let group = cards.at(group_id)?;
        let band = group.shape == Shape::Band;
        let periods = if band {
            children(diagram, group_id)
        } else {
            vec![group_id]
        };
        let mut cols = vec![];
        let mut span: f64 = 0.;
        for period_id in periods {
            let period = cards.at(period_id)?;
            max_w = max_w.max(period.w);
            max_h = max_h.max(period.h);
            let mut w = period.w;
            let mut h = 0.;
            for event_id in children(diagram, period_id) {
                let event = cards.at(event_id)?;
                w = w.max(event.w);
                h += event.h + EVENT_GAP
            }
            cols.push((period_id, w, h));
            span += w + FRAME_PAD * 2.;
        }
        span = span.max(group.w + FRAME_PAD * 2.);
        groups.push((group_id, cols, span));
        total += span;
    }
    let lr = diagram.dir == Dir::Right && total + 32. <= width;
    let mut scene = Scene::default();
    let mut pos = 0.;
    let title_h = groups
        .iter()
        .filter_map(|(i, _, _)| cards.get(*i))
        .filter(|c| c.shape == Shape::Band)
        .map(|c| c.h)
        .fold(0., f64::max);
    let axis = if lr {
        max_h + title_h + AXIS_GAP + FRAME_PAD + if title_h > 0. { TITLE_GAP } else { 0. }
    } else {
        max_w + AXIS_GAP + FRAME_PAD
    };
    let mut axis_start = 0.;
    for (group_id, cols, span) in groups {
        let group = cards.at(group_id)?;
        let start = pos;
        let mut extent: f64 = 0.;
        if group.shape == Shape::Band {
            let (x, y) = if lr {
                (pos + FRAME_PAD + group.w / 2., FRAME_PAD + group.h / 2.)
            } else {
                (FRAME_PAD + group.w / 2., pos + FRAME_PAD + group.h / 2.)
            };
            scene.cards.push(
                Card {
                    shape: Shape::Plain,
                    ..group.clone()
                }
                .place(x, y),
            );
            extent = group.w + FRAME_PAD * 2.;
            if !lr {
                if pos > axis_start {
                    scene.line((axis, axis_start), (axis, pos), false);
                }
                pos += group.h + FRAME_PAD + TITLE_GAP;
                axis_start = pos;
            }
        }
        for (period_id, w, h) in cols {
            let period = cards.at(period_id)?;
            let step = if lr { w } else { period.h.max(h) } + FRAME_PAD * 2.;
            let center = pos + step / 2.;
            let (x, y) = if lr {
                (center, axis - AXIS_GAP - period.h / 2.)
            } else {
                (axis - AXIS_GAP - period.w / 2., center)
            };
            scene.cards.push(period.clone().place(x, y));
            let mut top = if lr { axis + AXIS_GAP } else { center - h / 2. };
            let depth = if lr { h } else { w };
            extent = extent.max(axis + AXIS_GAP + FRAME_PAD + depth);
            for event_id in children(diagram, period_id) {
                let event = cards.at(event_id)?;
                scene.cards.push(event.clone().place(
                    if lr {
                        center
                    } else {
                        axis + AXIS_GAP + event.w / 2.
                    },
                    top + event.h / 2.,
                ));
                top += event.h + EVENT_GAP
            }
            pos += step;
        }
        if lr {
            pos = start + span
        }
        if group.shape == Shape::Band {
            let (x, y, w, h) = if lr {
                (start, 0., span, extent.max(group.h + FRAME_PAD * 2.))
            } else {
                (0., start, extent, pos - start + FRAME_PAD)
            };
            scene.cards.insert(
                0,
                Card {
                    x: x + w / 2.,
                    y: y + h / 2.,
                    w,
                    h,
                    shape: Shape::Band,
                    ..Card::default()
                },
            );
            if !lr {
                pos += FRAME_PAD
            }
        }
    }
    if lr {
        scene.line((0., axis), (pos, axis), false)
    } else {
        scene.line((axis, axis_start), (axis, pos), false)
    }
    Ok(scene)
}

fn space_actors(diagram: &Diagram, cards: &mut [Card], measure: &dyn Measure) -> Result<Vec<Card>> {
    let mut labels = vec![];
    for ev in &diagram.events {
        let (i, side) = match ev {
            Event::Note(i, s) => (*i, *s),
            Event::Message(i) => (*i, 0),
            _ => continue,
        };
        let e = diagram.edges.at(i)?;
        let note = matches!(ev, Event::Note(..));
        let mut c = Card::new(
            &e.text,
            if note { Shape::Box } else { Shape::Plain },
            measure,
        )?;
        c.mask = !note;
        let mut a = e.a.min(e.b);
        let mut b = e.a.max(e.b);
        let mut need = c.w + FRAME_PAD * 2.;
        if side < 0 {
            if a > 0 {
                a -= 1;
                need += cards.at(a)?.w / 2.
            }
        } else if a == b {
            if note && side == 0 {
                if a > 0 {
                    let gap = c.w / 2. + STEP_GAP - (cards.at(a)?.x - cards.at(a - 1)?.x);
                    for v in cards.iter_mut().skip(a) {
                        v.x += gap.max(0.)
                    }
                }
                need = c.w / 2. + STEP_GAP;
            }
            if b + 1 < cards.len() {
                b += 1;
                need += cards.at(b)?.w / 2.
            }
        }
        if b > a {
            let extra = (need - cards.at(b)?.x + cards.at(a)?.x).max(0.) / (b - a) as f64;
            for (j, v) in cards.iter_mut().enumerate().skip(a + 1) {
                v.x += extra * (j.min(b) - a) as f64
            }
        }
        labels.push(c)
    }
    Ok(labels)
}

fn sequence(diagram: &Diagram, mut cards: Vec<Card>, measure: &dyn Measure) -> Result<Scene> {
    let mut scene = Scene::default();
    let mut y = 0.;
    let mut x = 0.;
    for c in &mut cards {
        c.x = x + c.w / 2.;
        c.y = c.h / 2.;
        x += c.w + ACTOR_GAP;
        y = c.h.max(y)
    }
    let mut labels = space_actors(diagram, &mut cards, measure)?.into_iter();

    let mut frames = Vec::new();
    let mut active = vec![Vec::new(); cards.len()];
    let first = cards.at(0)?.x;
    let start = y;
    y += STEP_GAP;
    for ev in &diagram.events {
        match ev {
            Event::Active(i, on) => {
                let stack = active.edit(*i)?;
                if *on {
                    stack.push(y - 10.)
                } else if let Some(top) = stack.pop() {
                    activation(&mut scene, cards.at(*i)?.x, top, y - 10.)
                }
            }
            Event::Frame(t) => {
                let c = Card::new(t, Shape::Plain, measure)?;
                let top = y;
                y += c.h + FRAME_PAD * 2.;
                frames.push((scene.cards.len(), scene.paths.len(), top, c));
            }
            Event::Branch(t) => {
                let c = Card::new(t, Shape::Plain, measure)?;
                let x = first - FRAME_PAD - c.w / 2.;
                scene.line(
                    (x - c.w / 2., y),
                    (cards.last().ok_or(Why::Empty)?.x, y),
                    true,
                );
                y += TITLE_GAP + c.h / 2.;
                let h = c.h;
                scene.cards.push(c.place(x, y));
                y += h / 2. + TITLE_GAP
            }
            Event::Close => {
                let (n, k, top, title) = frames.pop().ok_or(Why::Tangled)?;
                let mut left = first - FRAME_PAD - title.w;
                let mut right = first;
                for card in scene.cards.iter().skip(n) {
                    left = left.min(card.x - card.w / 2.);
                    right = right.max(card.x + card.w / 2.)
                }
                for (path, _) in scene.paths.iter().skip(k) {
                    for &(x, _) in path {
                        left = left.min(x);
                        right = right.max(x)
                    }
                }
                left -= FRAME_PAD;
                right += FRAME_PAD;
                y += FRAME_PAD;
                let (w, h) = (title.w, title.h);
                scene
                    .cards
                    .push(title.place(left + FRAME_PAD + w / 2., top + FRAME_PAD + h / 2.));
                scene.cards.insert(
                    n,
                    Card {
                        x: (left + right) / 2.,
                        y: (top + y) / 2.,
                        w: right - left,
                        h: y - top,
                        shape: Shape::Group,
                        ..Card::default()
                    },
                );
                y += FRAME_PAD
            }
            Event::Message(i) | Event::Note(i, _) => {
                let e = diagram.edges.at(*i)?;
                let a = cards.at(e.a)?.x;
                let b = cards.at(e.b)?.x;
                let mut c = labels.next().ok_or(Why::Tangled)?;
                let x = match ev {
                    Event::Note(_, s) if *s != 0 => a + f64::from(*s) * (c.w / 2. + FRAME_PAD),
                    Event::Message(_) if a == b => a + c.w / 2. + 8.,
                    _ => (a + b) / 2.,
                };
                if c.mask {
                    for actor in &cards {
                        let distance = (actor.x - x).abs();
                        if (distance - c.w / 2.).abs() < ACTIVE_WIDTH / 2. {
                            c.w = 2. * distance + ACTIVE_WIDTH;
                        }
                    }
                }
                y += c.h;
                let h = c.h;
                scene.cards.push(c.place(x, y - h / 2.));
                if matches!(ev, Event::Message(_)) {
                    y += MESSAGE_GAP;
                    let mut path = vec![(a, y)];
                    if a == b {
                        path.push((a + 28., y));
                        y += 20.;
                        path.push((a + 28., y))
                    }
                    path.push((b, y));
                    scene.paths.push((path, e.stroke))
                }
                y += STEP_GAP;
            }
        }
    }
    for (c, stack) in cards.iter().zip(active) {
        scene.line((c.x, start), (c.x, y), true);
        for top in stack {
            activation(&mut scene, c.x, top, y)
        }
    }
    scene.cards.sort_by_key(|card| !card.lines.is_empty());
    scene.cards.extend(cards);
    Ok(scene)
}

fn activation(scene: &mut Scene, x: f64, top: f64, end: f64) {
    scene.cards.push(Card {
        x,
        y: (top + end) / 2.,
        w: ACTIVE_WIDTH,
        h: (end - top).max(2.),
        ..Card::default()
    })
}
