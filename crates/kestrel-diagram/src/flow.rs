use super::{Access, Diagram, Dir, Measure, ROOT, Result, Shape, Tip, Why, layout, paint};
use layout::{Card, Pt, Scene};
use std::collections::{HashMap, VecDeque};

const GROUP_PAD: f64 = 16.;
const RANK_GAP: f64 = 36.;

#[derive(Default)]
struct Unit {
    card: Card,
    scene: Scene,
    ports: HashMap<usize, Pt>,
    portal: Option<(usize, bool)>,
}
struct Route {
    edge: usize,
    a: usize,
    b: usize,
    span: usize,
    main: bool,
    slots: Vec<usize>,
}
struct Graph<'a> {
    diagram: &'a Diagram,
    cards: Vec<Card>,
    measure: &'a dyn Measure,
    left: usize,
}
pub fn layout(diagram: &Diagram, cards: Vec<Card>, measure: &dyn Measure) -> Result<Scene> {
    Ok(Graph {
        diagram,
        cards,
        measure,
        left: 50000,
    }
    .group(ROOT, diagram.dir)?
    .scene)
}
impl Graph<'_> {
    fn owner(&self, mut id: usize, group: usize) -> Result<usize> {
        while id != ROOT {
            let p = self.diagram.nodes.at(id)?.parent;
            if p == group {
                break;
            }
            id = p
        }
        Ok(id)
    }
    fn group(&mut self, id: usize, inherited: Dir) -> Result<Unit> {
        let mut dir = self
            .diagram
            .nodes
            .get(id)
            .and_then(|n| n.dir)
            .unwrap_or(inherited);
        let mut links = vec![];
        for (i, e) in self.diagram.edges.iter().enumerate() {
            let a = self.owner(e.a, id)?;
            let b = self.owner(e.b, id)?;
            if a == b && (a == ROOT || a != e.a || b != e.b) {
                continue;
            }
            if a == ROOT || b == ROOT {
                dir = inherited
            }
            links.push((i, a, b))
        }
        let horizontal = matches!(dir, Dir::Right | Dir::Left);
        let reverse = matches!(dir, Dir::Up | Dir::Left);
        let mut units = vec![];
        let mut map = HashMap::new();
        for (j, n) in self.diagram.nodes.iter().enumerate() {
            if n.parent != id {
                continue;
            }
            map.insert(j, units.len());
            units.push(if n.shape == Shape::Group {
                self.group(j, dir)?
            } else {
                Unit {
                    card: self.cards.at(j)?.clone(),
                    ..Unit::default()
                }
            })
        }
        let mut routes = vec![];
        for (i, a, b) in links {
            let mut index = |j, incoming| -> Result<usize> {
                if j != ROOT {
                    return map.get(&j).copied().ok_or(Why::Tangled);
                }
                let k = units.len();
                units.push(Unit {
                    portal: Some((i, incoming)),
                    ..Unit::default()
                });
                Ok(k)
            };
            let e = self.diagram.edges.at(i)?;
            let main = a != ROOT && b != ROOT || e.a == id || e.b == id;
            routes.push(Route {
                edge: i,
                a: index(a, true)?,
                b: index(b, false)?,
                span: if main {
                    e.span.max(if e.text.is_empty() { 1 } else { 2 })
                } else {
                    1
                },
                main,
                slots: vec![],
            })
        }
        let count = units.len();
        let mut rank = ranks(count, &routes)?;
        let max = rank.iter().copied().max().unwrap_or(0);
        for (i, u) in units.iter().enumerate() {
            if let Some((_, incoming)) = u.portal {
                *rank.edit(i)? = if incoming { 0 } else { max }
            }
        }
        let mut rows = vec![vec![]; max + 1];
        for (i, &r) in rank.iter().enumerate() {
            rows.edit(r)?.push(i)
        }
        let mut adj = vec![Neighbors::default(); count];
        for route in &mut routes {
            let e = self.diagram.edges.at(route.edge)?;
            let a = *rank.at(route.a)?;
            let b = *rank.at(route.b)?;
            let mut prev = if a < b { route.a } else { route.b };
            for r in a.min(b) + 1..a.max(b) {
                self.left = self.left.checked_sub(1).ok_or(Why::Tangled)?;
                let j = units.len();
                let card = if route.main && !e.text.is_empty() && r == (a + b) / 2 {
                    Card {
                        mask: true,
                        ..Card::new(&e.text, Shape::Plain, self.measure)?
                    }
                } else {
                    Card::default()
                };
                units.push(Unit {
                    card,
                    ..Unit::default()
                });
                adj.push(Neighbors::default());
                rows.edit(r)?.push(j);
                route.slots.push(j);
                connect(&mut adj, prev, j)?;
                prev = j;
            }
            if a != b {
                connect(&mut adj, prev, if a < b { route.b } else { route.a })?
            }
            if a > b {
                route.slots.reverse()
            }
        }
        let mut dims: Vec<_> = units
            .iter()
            .map(|u| {
                if horizontal {
                    (u.card.h, u.card.w)
                } else {
                    (u.card.w, u.card.h)
                }
            })
            .collect();
        let mut loops = HashMap::new();
        for r in &routes {
            if r.a == r.b {
                let c = Card::new(
                    &self.diagram.edges.at(r.edge)?.text,
                    Shape::Plain,
                    self.measure,
                )?;
                let size = dims.edit(r.a)?;
                let off = size.0 / 2. + 16.;
                let (across, along) = if horizontal { (c.h, c.w) } else { (c.w, c.h) };
                size.0 += 2. * (across + 32.);
                size.1 = size.1.max(along + 48.);
                loops.insert(r.edge, (off, c));
            }
        }
        order(&mut rows, &adj)?;
        let cross = align(&rows, &adj, &dims, count)?;
        let mut pos = vec![(0., 0.); units.len()];
        let mut depth = 0.;
        let mut low = f64::INFINITY;
        let mut high = -low;
        for row in &rows {
            let mut h: f64 = 0.;
            for &i in row {
                h = h.max(dims.at(i)?.1)
            }
            for &i in row {
                let x = *cross.at(i)?;
                let half = dims.at(i)?.0 / 2.;
                low = low.min(x - half);
                high = high.max(x + half);
                *pos.edit(i)? = (x, depth + h / 2.)
            }
            depth += h + RANK_GAP;
        }
        depth = (depth - RANK_GAP).max(0.);
        let mut title = self.cards.get(id).cloned().unwrap_or_default();
        title.shape = Shape::Plain;
        let pad = if id == ROOT { 0. } else { GROUP_PAD };
        let th = if title.lines.is_empty() { 0. } else { title.h };
        let breadth = (high - low).max(0.);
        let (w, h) = if horizontal {
            (depth, breadth)
        } else {
            (breadth, depth)
        };
        let top_ports = !horizontal
            && th > 0.
            && units
                .iter()
                .any(|unit| unit.portal.is_some_and(|(_, incoming)| incoming ^ reverse));
        let gutter = if top_ports { title.w + pad } else { 0. };
        let w = (w + gutter).max(title.w) + 2. * pad;
        let h = h + th + 2. * pad;
        let mut out = Unit {
            card: Card {
                w,
                h,
                shape: Shape::Group,
                ..Card::default()
            },
            ..Unit::default()
        };
        if th > 0. {
            let left = -w / 2. + pad + title.w / 2.;
            let top = -h / 2. + pad + th / 2.;
            out.scene.cards.push(title.place(left, top));
        }
        for (i, u) in units.iter_mut().enumerate() {
            let p = pos.edit(i)?;
            let x = p.0 - (low + high) / 2.;
            let y = (p.1 - depth / 2.) * if reverse { -1. } else { 1. };
            *p = if horizontal {
                (y, x + th / 2.)
            } else {
                (x + gutter / 2., y + th / 2.)
            };
            if let Some((edge, incoming)) = u.portal {
                let side = if incoming ^ reverse { -0.5 } else { 0.5 };
                if horizontal {
                    p.0 = side * w
                } else {
                    p.1 = side * h
                }
                out.ports.insert(edge, *p);
                continue;
            }
            u.card.x = p.0;
            u.card.y = p.1;
            if u.card.w > 0. {
                out.scene.cards.push(u.card.clone())
            }
            u.scene.shift(p.0, p.1);
            out.scene.cards.append(&mut u.scene.cards);
            out.scene.paths.append(&mut u.scene.paths);
        }
        for route in routes {
            let e = self.diagram.edges.at(route.edge)?;
            if e.stroke.hidden {
                continue;
            }
            let a = *pos.at(route.a)?;
            let b = *pos.at(route.b)?;
            let mut path = vec![a];
            if let Some((offset, c)) = loops.remove(&route.edge) {
                let (across, along) = if horizontal { (c.h, c.w) } else { (c.w, c.h) };
                let bend = |u: f64, v: f64| {
                    if horizontal {
                        (a.0 + v, a.1 + u)
                    } else {
                        (a.0 + u, a.1 + v)
                    }
                };
                let side = along / 2. + 4.;
                path.extend([
                    bend(offset, -side),
                    bend(offset + across + 4., -side),
                    bend(offset + across + 4., side),
                    bend(offset, side),
                ]);
                let (x, y) = bend(offset + across / 2., 0.);
                if !c.lines.is_empty() {
                    out.scene.cards.push(c.place(x, y))
                }
            } else {
                for j in route.slots {
                    path.push(*pos.at(j)?)
                }
            }
            path.push(b);
            let mut stroke = e.stroke;
            for (i, tip) in [(route.a, &mut stroke.start), (route.b, &mut stroke.end)] {
                let u = units.at(i)?;
                let center = *pos.at(i)?;
                if let Some(q) = u.ports.get(&route.edge) {
                    *path.edit(0)? = (center.0 + q.0, center.1 + q.1);
                    *tip = Tip::None
                } else if let Some((_, incoming)) = u.portal {
                    let end = if incoming { e.a } else { e.b };
                    if end != id {
                        *tip = Tip::None
                    }
                } else {
                    *path.edit(0)? = paint::boundary(&u.card, *path.at(1)?)
                }
                path.reverse();
            }
            out.scene.paths.push((path, stroke));
        }
        Ok(out)
    }
}
fn ranks(n: usize, routes: &[Route]) -> Result<Vec<usize>> {
    let mut edges = vec![vec![]; n];
    for r in routes {
        if r.a != r.b {
            edges.edit(r.a)?.push((r.b, r.span))
        }
    }
    let mut state = vec![0; n];
    let mut dag = vec![vec![]; n];
    let mut degree = vec![0; n];
    for root in 0..n {
        if *state.at(root)? != 0 {
            continue;
        }
        let mut stack = vec![(root, 0)];
        while let Some((i, k)) = stack.pop() {
            *state.edit(i)? = 1;
            if let Some(&(j, len)) = edges.at(i)?.get(k) {
                stack.push((i, k + 1));
                let (u, v) = if *state.at(j)? == 1 { (j, i) } else { (i, j) };
                dag.edit(u)?.push((v, len));
                *degree.edit(v)? += 1;
                if *state.at(j)? == 0 {
                    stack.push((j, 0))
                }
            } else {
                *state.edit(i)? = 2
            }
        }
    }
    let mut queue: VecDeque<_> = (0..n).filter(|i| degree.get(*i) == Some(&0)).collect();
    let mut rank = vec![0; n];
    while let Some(i) = queue.pop_front() {
        for &(j, len) in dag.at(i)? {
            *rank.edit(j)? = (*rank.at(j)?).max(rank.at(i)? + len);
            *degree.edit(j)? -= 1;
            if *degree.at(j)? == 0 {
                queue.push_back(j)
            }
        }
    }
    Ok(rank)
}
#[derive(Clone, Default)]
struct Neighbors {
    up: Vec<usize>,
    down: Vec<usize>,
}
impl Neighbors {
    fn side(&self, down: bool) -> &[usize] {
        if down { &self.up } else { &self.down }
    }
}
fn connect(adj: &mut [Neighbors], a: usize, b: usize) -> Result<()> {
    adj.edit(a)?.down.push(b);
    adj.edit(b)?.up.push(a);
    Ok(())
}
fn positions(rows: &[Vec<usize>], n: usize) -> Result<Vec<usize>> {
    let mut pos = vec![0; n];
    for row in rows {
        for (j, &i) in row.iter().enumerate() {
            *pos.edit(i)? = j
        }
    }
    Ok(pos)
}
fn crossings(rows: &[Vec<usize>], adj: &[Neighbors], pos: &[usize]) -> Result<usize> {
    let mut total = 0;
    for pair in rows.windows(2) {
        let mut tree = vec![0; pair.at(1)?.len() + 1];
        let mut seen = 0;
        for &i in pair.at(0)? {
            let next = &adj.at(i)?.down;
            for &j in next {
                let mut k = pos.at(j)? + 1;
                total += seen;
                while k > 0 {
                    total -= tree.at(k)?;
                    k &= k - 1
                }
            }
            for &j in next {
                seen += 1;
                let mut k = pos.at(j)? + 1;
                while k < tree.len() {
                    *tree.edit(k)? += 1;
                    k += k & k.wrapping_neg()
                }
            }
        }
    }
    Ok(total)
}
fn order(rows: &mut Vec<Vec<usize>>, adj: &[Neighbors]) -> Result<()> {
    let mut pos = positions(rows, adj.len())?;
    let mut best = crossings(rows, adj, &pos)?;
    let mut chosen = rows.clone();
    let mut avg = vec![0.; adj.len()];
    for pass in 0..8 {
        if best == 0 {
            break;
        }
        let down = pass % 2 == 0;
        let n = rows.len();
        for k in 0..n {
            let row = rows.edit(if down { k } else { n - 1 - k })?;
            for &i in row.iter() {
                let ns = adj.at(i)?.side(down);
                let mut sum = 0;
                for &j in ns {
                    sum += pos.at(j)?
                }
                *avg.edit(i)? = if ns.is_empty() {
                    *pos.at(i)? as f64
                } else {
                    sum as f64 / ns.len() as f64
                }
            }
            row.sort_by(|a, b| {
                avg.get(*a)
                    .partial_cmp(&avg.get(*b))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            for (j, &i) in row.iter().enumerate() {
                *pos.edit(i)? = j
            }
        }
        let score = crossings(rows, adj, &pos)?;
        if score < best {
            chosen.clone_from(rows);
            best = score
        }
    }
    *rows = chosen;
    Ok(())
}

fn align(rows: &[Vec<usize>], adj: &[Neighbors], dims: &[Pt], count: usize) -> Result<Vec<f64>> {
    let n = adj.len();
    let pos = positions(rows, n)?;
    let mut values = vec![Vec::with_capacity(4); n];
    for down in [true, false] {
        for right in [false, true] {
            let mut root: Vec<_> = (0..n).collect();
            for k in 0..rows.len() {
                let row = rows.at(if down { k } else { rows.len() - 1 - k })?;
                let index = |i: usize| {
                    let p = pos.get(i).copied().unwrap_or_default();
                    if right { n - p } else { p }
                };
                let mut min = 0;
                let mut barriers = vec![];
                for &i in row {
                    if i >= count
                        && dims.at(i)?.0 == 0.
                        && let [j] = adj.at(i)?.side(down)
                        && *j >= count
                        && dims.at(*j)?.0 == 0.
                    {
                        barriers.push((index(i), index(*j)))
                    }
                }
                if right {
                    barriers.reverse()
                }
                for t in 0..row.len() {
                    let i = *row.at(if right { row.len() - 1 - t } else { t })?;
                    let mut ns = adj.at(i)?.side(down).to_vec();
                    if ns.is_empty() {
                        continue;
                    }
                    ns.sort_by_key(|&j| index(j));
                    let cut = barriers.partition_point(|v| v.0 < index(i));
                    let lower = cut
                        .checked_sub(1)
                        .and_then(|v| barriers.get(v))
                        .map_or(min, |v| min.max(v.1 + 1));
                    let upper = barriers
                        .get(cut)
                        .map_or(n + 1, |v| if v.0 == index(i) { v.1 + 1 } else { v.1 });
                    for mid in [(ns.len() - 1) / 2, ns.len() / 2] {
                        let j = *ns.at(mid)?;
                        if (lower..upper).contains(&index(j)) {
                            *root.edit(i)? = *root.at(j)?;
                            min = index(j) + 1;
                            break;
                        }
                    }
                }
            }
            let mut graph = vec![vec![]; n];
            let mut degree = vec![0; n];
            for row in rows {
                for pair in row.windows(2) {
                    let a = *pair.at(usize::from(right))?;
                    let b = *pair.at(usize::from(!right))?;
                    let gap = (dims.at(a)?.0 + dims.at(b)?.0) / 2.
                        + if a < count || b < count { 28. } else { 12. };
                    graph.edit(*root.at(a)?)?.push((*root.at(b)?, gap));
                    *degree.edit(*root.at(b)?)? += 1
                }
            }
            let mut queue: VecDeque<_> = (0..n).filter(|i| degree.get(*i) == Some(&0)).collect();
            let mut x = vec![0_f64; n];
            let mut order = vec![];
            while let Some(i) = queue.pop_front() {
                order.push(i);
                for &(j, gap) in graph.at(i)? {
                    *x.edit(j)? = x.at(j)?.max(x.at(i)? + gap);
                    *degree.edit(j)? -= 1;
                    if *degree.at(j)? == 0 {
                        queue.push_back(j)
                    }
                }
            }
            if order.len() != n {
                return Err(Why::Tangled);
            }
            for i in order.into_iter().rev() {
                let mut bound = f64::INFINITY;
                for &(j, gap) in graph.at(i)? {
                    bound = bound.min(x.at(j)? - gap)
                }
                if bound.is_finite() {
                    *x.edit(i)? = bound
                }
            }
            let middle = x.iter().copied().fold(0., f64::max) / 2.;
            for (v, &r) in values.iter_mut().zip(&root) {
                v.push((x.at(r)? - middle) * if right { -1. } else { 1. })
            }
        }
    }
    values
        .into_iter()
        .map(|mut v| {
            v.sort_by(f64::total_cmp);
            Ok((v.at(1)? + v.at(2)?) / 2.)
        })
        .collect()
}
