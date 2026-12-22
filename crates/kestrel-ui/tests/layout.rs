#![cfg(test)]

use kestrel_base::rng::Rng;
use kestrel_ui::{
    Axis::{self, *},
    Error, Id,
    Node::{self, *},
    Rect, layout,
};

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(x, y, w, h).unwrap()
}
fn leaf(i: u64) -> Node {
    Leaf(Id(i))
}
fn fixed(i: u64, length: f64) -> Node {
    Fixed {
        length,
        child: Box::new(leaf(i)),
    }
}
fn stack(axis: Axis, gap: f64, children: Vec<Node>) -> Node {
    Stack {
        id: Id(0),
        axis,
        gap,
        children,
    }
}
fn split(first: f64, bar: f64) -> Node {
    Split {
        id: Id(3),
        axis: Row,
        first,
        bar,
        children: Box::new([leaf(1), leaf(2)]),
    }
}
fn pad(child: Node, [top, right, bottom, left]: [f64; 4]) -> Node {
    Padding {
        top,
        right,
        bottom,
        left,
        child: Box::new(child),
    }
}
fn regions(node: Node, w: f64) -> Vec<Rect> {
    layout(&node, rect(0., 0., w, 10.))
        .unwrap()
        .into_iter()
        .map(|(_, r)| r)
        .collect()
}

#[test]
fn row_and_column() {
    for axis in [Row, Column] {
        let root = stack(axis, 1., vec![fixed(1, 40.), leaf(2)]);
        let slot = |x, w| match axis {
            Row => rect(x, 0., w, 9.),
            Column => rect(0., x, 9., w),
        };
        let full = slot(0., 101.);
        assert_eq!(
            layout(&root, full).unwrap(),
            [
                (Id(0), full),
                (Id(1), slot(0., 40.)),
                (Id(2), slot(41., 60.))
            ]
        );
    }
}

#[test]
fn shares_and_shortages() {
    let widths = |gap, children| {
        regions(stack(Row, gap, children), 100.)
            .into_iter()
            .skip(1)
            .map(|r| (r.x(), r.w()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        widths(0., vec![leaf(1), leaf(2), leaf(3)]),
        [(0., 33.), (33., 33.), (66., 34.)]
    );
    assert_eq!(
        widths(2., vec![fixed(1, 80.), fixed(2, 40.), fixed(3, 20.)]),
        [(0., 80.), (82., 16.), (100., 0.)]
    );
    assert_eq!(
        widths(60., vec![fixed(1, 5.), leaf(2), leaf(3)]),
        [(0., 0.), (60., 0.), (100., 0.)]
    );
    assert_eq!(
        widths(0.5, vec![leaf(1), fixed(2, 3.), leaf(3), fixed(4, 1.)]),
        [(0., 47.), (47.5, 3.), (51., 47.5), (99., 1.)]
    );
}

#[test]
fn padding_edges() {
    assert_eq!(
        regions(pad(leaf(1), [1., 2., 3., 4.]), 20.),
        [rect(4., 1., 14., 6.)]
    );
    assert_eq!(
        regions(pad(leaf(1), [50.; 4]), 20.),
        [rect(20., 10., 0., 0.)]
    );
}

#[test]
fn split_bar_priority() {
    let slot = |x, w| rect(x, 0., w, 10.);
    assert_eq!(
        regions(split(20., 5.), 100.),
        [slot(20., 5.), slot(0., 20.), slot(25., 75.)]
    );
    assert_eq!(
        regions(split(120., 5.), 100.),
        [slot(95., 5.), slot(0., 95.), slot(100., 0.)]
    );
    assert_eq!(
        regions(split(20., 120.), 100.),
        [slot(0., 100.), slot(0., 0.), slot(100., 0.)]
    );
}

#[test]
fn depth_and_count() {
    let mut root = leaf(1);
    for _ in 1..64 {
        root = pad(root, [0.; 4]);
    }
    assert!(layout(&root, Rect::ZERO).is_ok());
    assert!(matches!(
        layout(&pad(root, [0.; 4]), Rect::ZERO),
        Err(Error::Limit(_))
    ));
    for (n, ok) in [(99998, true), (99999, false)] {
        let mut nodes: Vec<_> = (2..=n).map(leaf).collect();
        nodes.push(fixed(1, 1.));
        let result = layout(&stack(Row, 0., nodes), Rect::ZERO);
        if ok {
            assert_eq!(result.unwrap().len(), 99999);
        } else {
            assert!(matches!(result, Err(Error::Limit(_))));
        }
    }
}

#[test]
fn invalid_nodes() {
    let reject = |root| assert!(matches!(layout(&root, Rect::ZERO), Err(Error::Invalid(_))));
    reject(stack(Row, 0., vec![leaf(0)]));
    reject(fixed(1, 2.));
    reject(stack(Row, 0., vec![pad(fixed(1, 2.), [0.; 4])]));
    for n in [-1., f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        reject(stack(Row, n, vec![]));
        reject(stack(Row, 0., vec![fixed(1, n)]));
        reject(split(n, 1.));
        reject(split(1., n));
        for i in 0..4 {
            let mut edges = [0.; 4];
            edges[i] = n;
            reject(pad(leaf(1), edges));
        }
    }
}

#[test]
fn preorder_and_empty_stack() {
    let root = stack(Row, 0., vec![pad(split(10., 1.), [1.; 4]), fixed(4, 2.)]);
    assert_eq!(
        layout(&root, Rect::ZERO)
            .unwrap()
            .into_iter()
            .map(|(id, _)| id.0)
            .collect::<Vec<_>>(),
        [0, 3, 1, 2, 4]
    );
    assert_eq!(
        regions(stack(Column, 5., vec![]), 15.),
        [rect(0., 0., 15., 10.)]
    );
}

fn sample(rng: &mut Rng) -> f64 {
    rng.below(1000) as f64 / 13.
}

fn tree(rng: &mut Rng, next: &mut u64, groups: &mut Vec<Vec<usize>>, depth: u32) -> Node {
    let id = Id(*next);
    *next += 1;
    if depth == 0 {
        return Leaf(id);
    }
    let axis = if rng.chance(1, 2) { Row } else { Column };
    if rng.chance(1, 3) {
        return Split {
            id,
            axis,
            first: sample(rng),
            bar: sample(rng),
            children: Box::new(std::array::from_fn(|_| tree(rng, next, groups, depth - 1))),
        };
    }
    let mut siblings = vec![];
    let mut children = vec![];
    for _ in 0..rng.below(6) {
        siblings.push(*next as usize);
        let mut child = tree(rng, next, groups, depth - 1);
        if rng.chance(1, 4) {
            child = pad(child, std::array::from_fn(|_| sample(rng)));
        }
        if rng.chance(1, 3) {
            child = Fixed {
                length: sample(rng),
                child: Box::new(child),
            };
        }
        children.push(child);
    }
    groups.push(siblings);
    Stack {
        id,
        axis,
        gap: sample(rng) / 10.,
        children,
    }
}

#[test]
fn random_bounds_and_siblings() {
    let mut rng = Rng::from_seed(77);
    for _ in 0..2000 {
        let mut groups = vec![];
        let mut next = 0;
        let root = tree(&mut rng, &mut next, &mut groups, 4);
        let bounds = rect(
            -sample(&mut rng),
            sample(&mut rng),
            sample(&mut rng) * 5.,
            sample(&mut rng) * 5.,
        );
        let out = layout(&root, bounds).unwrap();
        assert_eq!(out.len(), next as usize);
        for (i, &(id, r)) in out.iter().enumerate() {
            assert_eq!(id, Id(i as u64));
            assert!(
                r.x() >= bounds.x()
                    && r.y() >= bounds.y()
                    && r.right() <= bounds.right()
                    && r.bottom() <= bounds.bottom()
            );
        }
        for group in groups {
            for (i, &a) in group.iter().enumerate() {
                for &b in &group[..i] {
                    assert!(out[a].1.intersect(out[b].1).is_none());
                }
            }
        }
    }
}
