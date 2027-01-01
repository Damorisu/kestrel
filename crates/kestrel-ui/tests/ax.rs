#![cfg(test)]

use kestrel_ui::ax::{
    Key, MAX_DEPTH, MAX_LABEL_BYTES, MAX_NODES, MAX_TEXT_BYTES, Node, Role, Tree, Written,
};
use kestrel_ui::{Error, Id, Point, Rect};

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(x, y, w, h).unwrap()
}

fn at(x: f64, y: f64) -> Point {
    Point::new(x, y).unwrap()
}

fn key(area: u64, item: u64) -> Key {
    Key::new(Id(area), item)
}

#[test]
fn limits_on_nodes_depth_label_and_text_are_enforced() {
    let flat = |count: usize| {
        let children: Vec<_> = (1..count)
            .map(|i| Node::new(key(1, i as u64), Role::Text, "a", rect(0.0, 0.0, 1.0, 1.0)))
            .collect();
        Node::new(key(1, 0), Role::Window, "w", rect(0.0, 0.0, 10.0, 10.0)).children(children)
    };
    assert!(Tree::new(flat(MAX_NODES)).is_ok());
    assert_eq!(
        Tree::new(flat(MAX_NODES + 1)),
        Err(Error::Limit("ax nodes"))
    );

    let nested = |depth: usize| {
        let mut node = Node::new(
            key(1, depth as u64),
            Role::Text,
            "leaf",
            rect(0.0, 0.0, 1.0, 1.0),
        );
        for level in (1..depth).rev() {
            node = Node::new(
                key(1, level as u64),
                Role::Group,
                "g",
                rect(0.0, 0.0, 1.0, 1.0),
            )
            .children(vec![node]);
        }
        node
    };
    assert!(Tree::new(nested(MAX_DEPTH)).is_ok());
    assert_eq!(
        Tree::new(nested(MAX_DEPTH + 1)),
        Err(Error::Limit("ax depth"))
    );

    let exact_label = "a".repeat(MAX_LABEL_BYTES);
    let over_label = "a".repeat(MAX_LABEL_BYTES + 1);
    assert!(Tree::new(Node::new(key(1, 0), Role::Text, exact_label, Rect::ZERO)).is_ok());
    assert_eq!(
        Tree::new(Node::new(key(1, 0), Role::Text, over_label, Rect::ZERO)),
        Err(Error::Limit("ax label"))
    );

    let chunk = "x".repeat(MAX_LABEL_BYTES);
    let count = MAX_TEXT_BYTES / MAX_LABEL_BYTES;
    let exact_text: Vec<_> = (1..count)
        .map(|i| Node::new(key(1, i as u64), Role::Text, chunk.clone(), Rect::ZERO))
        .collect();
    let root = Node::new(key(1, 0), Role::Window, chunk.clone(), Rect::ZERO).children(exact_text);
    assert!(Tree::new(root).is_ok());

    let mut over_children: Vec<_> = (1..count)
        .map(|i| Node::new(key(1, i as u64), Role::Text, chunk.clone(), Rect::ZERO))
        .collect();
    over_children.push(Node::new(key(1, count as u64), Role::Text, "y", Rect::ZERO));
    let root = Node::new(key(1, 0), Role::Window, chunk, Rect::ZERO).children(over_children);
    assert_eq!(Tree::new(root), Err(Error::Limit("ax text")));
}

#[test]
fn duplicate_keys_invalid_written_and_invalid_place_are_rejected() {
    let dup = Node::new(key(1, 0), Role::Window, "w", Rect::ZERO).children(vec![
        Node::new(key(2, 1), Role::Button, "a", Rect::ZERO),
        Node::new(key(2, 1), Role::Button, "b", Rect::ZERO),
    ]);
    assert_eq!(Tree::new(dup), Err(Error::Invalid("duplicate ax key")));

    let bad_sel = Node::new(key(1, 0), Role::Field, "f", Rect::ZERO).written(Written {
        text: "한글".to_owned(),
        selected: 0..1,
    });
    assert_eq!(Tree::new(bad_sel), Err(Error::Invalid("ax selection")));

    let (start, end) = (2, 1);
    let reversed = Node::new(key(1, 0), Role::Field, "f", Rect::ZERO).written(Written {
        text: "abc".to_owned(),
        selected: start..end,
    });
    assert_eq!(Tree::new(reversed), Err(Error::Invalid("ax selection")));

    let bad_place = Node::new(key(1, 0), Role::Row, "r", Rect::ZERO).place(Some((0, 3)));
    assert_eq!(Tree::new(bad_place), Err(Error::Invalid("ax place")));

    let over_place = Node::new(key(1, 0), Role::Row, "r", Rect::ZERO).place(Some((4, 3)));
    assert_eq!(Tree::new(over_place), Err(Error::Invalid("ax place")));

    let bad_heading = Node::new(key(1, 0), Role::Heading(0), "h", Rect::ZERO);
    assert_eq!(
        Tree::new(bad_heading),
        Err(Error::Invalid("ax heading level"))
    );
}

#[test]
fn hit_prefers_deepest_and_later_sibling_and_find_and_focused_work() {
    let first_child = Node::new(
        key(2, 1),
        Role::Button,
        "앞 자식",
        rect(10.0, 10.0, 30.0, 30.0),
    );
    let first = Node::new(key(2, 0), Role::Group, "앞", rect(0.0, 0.0, 60.0, 60.0))
        .children(vec![first_child]);
    let second =
        Node::new(key(3, 0), Role::Button, "뒤", rect(20.0, 20.0, 40.0, 40.0)).focused(true);
    let root = Node::new(key(1, 0), Role::Window, "창", rect(0.0, 0.0, 100.0, 100.0))
        .children(vec![first, second]);
    let tree = Tree::new(root).unwrap();

    assert_eq!(tree.hit(at(15.0, 15.0)).map(|n| n.key), Some(key(2, 1)));
    assert_eq!(tree.hit(at(25.0, 25.0)).map(|n| n.key), Some(key(3, 0)));
    assert_eq!(tree.hit(at(5.0, 5.0)).map(|n| n.key), Some(key(2, 0)));
    assert_eq!(tree.hit(at(90.0, 90.0)).map(|n| n.key), Some(key(1, 0)));
    assert_eq!(tree.hit(at(100.0, 100.0)), None);

    assert_eq!(
        tree.find(key(2, 1)).map(|n| n.label.as_str()),
        Some("앞 자식")
    );
    assert_eq!(tree.find(key(9, 9)), None);
    assert_eq!(tree.focused().map(|n| n.key), Some(key(3, 0)));
}

#[test]
fn snapshot_formats_roles_values_states_written_and_areas_deterministically() {
    let field = Node::new(
        key(2, 0),
        Role::Field,
        "검색",
        rect(10.0, 10.0, 200.0, 32.0),
    )
    .focused(true)
    .written(Written {
        text: "첫 줄\n\"인용\"\\끝".to_owned(),
        selected: 0..3,
    });
    let guarded = Node::new(
        key(3, 0),
        Role::Button,
        "허용",
        rect(-0.0, 50.0, 80.0, 32.0),
    )
    .guarded(true);
    let row = Node::new(key(4, 1), Role::Row, "항목", rect(0.0, 90.0, 100.0, 28.0))
        .value("보조")
        .enabled(false)
        .selected(true)
        .open(Some(false))
        .level(2)
        .place(Some((2, 10)));
    let check = Node::new(
        key(5, 0),
        Role::Check,
        "할 일",
        rect(0.0, 120.0, 100.0, 24.0),
    )
    .checked(Some(true));
    let heading = Node::new(
        key(6, 0),
        Role::Heading(2),
        "제목",
        rect(0.0, 150.0, 100.0, 32.0),
    );
    let root = Node::new(
        key(1, 0),
        Role::Window,
        "Kestrel",
        rect(0.0, 0.0, 400.0, 300.0),
    )
    .modal(true)
    .children(vec![field, guarded, row, check, heading]);

    let tree = Tree::new(root).unwrap();
    let expected = concat!(
        "window \"Kestrel\" [modal] @0.000,0.000,400.000,300.000\n",
        "  field \"검색\" written=\"첫 줄\\n\\\"인용\\\"\\\\끝\" sel=0..3 [focused] @10.000,10.000,200.000,32.000\n",
        "  button \"허용\" [guarded] @0.000,50.000,80.000,32.000\n",
        "  row \"항목\" value=\"보조\" [disabled selected closed level=2 2/10] @0.000,90.000,100.000,28.000\n",
        "  check \"할 일\" [checked] @0.000,120.000,100.000,24.000\n",
        "  heading(2) \"제목\" @0.000,150.000,100.000,32.000\n",
    );
    assert_eq!(tree.snapshot(), expected);
    assert_eq!(tree.snapshot(), expected);
}
