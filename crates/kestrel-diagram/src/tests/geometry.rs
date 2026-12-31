use super::*;
use kestrel_base::rng::Rng;
use kestrel_ui::{Face, Font, Metrics, Result};
use layout::{Card, Pt};

struct Variable;

impl Measure for Variable {
    fn metrics(&self, font: Font, text: &str) -> Result<Metrics> {
        let mut metrics = Fixed.metrics(font, text)?;
        metrics.width = text
            .chars()
            .map(|ch| match ch {
                'i' | ' ' => 3.25,
                'W' => 13.75,
                c if c.is_ascii() => 7.5,
                _ => 14.25,
            })
            .sum();
        metrics.ascent = 13.;
        metrics.descent = 4.;
        metrics.leading = 2.;
        Ok(metrics)
    }
    fn x(&self, font: Font, text: &str, offset: usize) -> Result<f64> {
        Ok(self.metrics(font, &text[..offset])?.width)
    }
    fn hit(&self, font: Font, text: &str, x: f64) -> Result<usize> {
        for (i, _) in text.char_indices() {
            if self.x(font, text, i)? >= x {
                return Ok(i);
            }
        }
        Ok(text.len())
    }
}

fn crosses(c: &Card, a: Pt, b: Pt) -> bool {
    let mut lo = 0_f64;
    let mut hi = 1_f64;
    for (from, to, center, size) in [(a.0, b.0, c.x, c.w), (a.1, b.1, c.y, c.h)] {
        if from == to {
            if (from - center).abs() >= size / 2. {
                return false;
            }
            continue;
        }
        let mid = (center - from) / (to - from);
        let half = size / 2. / (to - from).abs();
        lo = lo.max(mid - half);
        hi = hi.min(mid + half);
    }
    lo < hi
}

fn check(p: &Picture, kind: Kind) {
    let inside =
        |x: f64, y: f64| (0. ..=p.size.w()).contains(&x) && (0. ..=p.size.h()).contains(&y);
    let font = Font::new(Face::System, 14.).unwrap();
    let cards = &p.scene.cards;
    for (path, _) in &p.scene.paths {
        assert!(path.iter().all(|&(x, y)| inside(x, y)));
    }
    for (i, c) in cards.iter().enumerate() {
        assert!(inside(c.x - c.w / 2., c.y - c.h / 2.) && inside(c.x + c.w / 2., c.y + c.h / 2.));
        if c.lines.is_empty() {
            continue;
        }
        for b in &cards[..i] {
            if b.lines.is_empty() {
                continue;
            }
            assert!(
                (c.x - b.x).abs() + 0.001 >= (c.w + b.w) / 2.
                    || (c.y - b.y).abs() + 0.001 >= (c.h + b.h) / 2.,
                "{c:?} {b:?}"
            );
        }
        let height = c.lines.iter().map(|line| line.1).sum::<f64>();
        assert!(c.h >= height + 14.);
        for (text, _, _, _) in &c.lines {
            let width = Variable.metrics(font, text).unwrap().width;
            assert!(c.w >= width + 24.);
            let corner = (c.x + width / 2. + 12., c.y + height / 2. + 7.);
            let limit = paint::boundary(c, corner);
            assert!(
                limit.0 + 0.001 >= corner.0 && limit.1 + 0.001 >= corner.1,
                "{c:?}"
            );
        }
        if c.shape != Shape::Plain {
            continue;
        }
        for (path, stroke) in &p.scene.paths {
            for pair in path.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if !c.mask {
                    assert!(!crosses(c, a, b), "{c:?} {pair:?}");
                } else {
                    let half = if stroke.bold { 1.25 } else { 0.625 };
                    if a.1 == b.1 && a.0.min(b.0) < c.x + c.w / 2. && a.0.max(b.0) > c.x - c.w / 2.
                    {
                        let gap = (a.1 - c.y).abs() - c.h / 2.;
                        assert!(gap.abs() >= half);
                        if kind == Kind::Sequence {
                            assert!(gap > 2. + half)
                        }
                    }
                    if a.0 == b.0 && a.1.min(b.1) < c.y + c.h / 2. && a.1.max(b.1) > c.y - c.h / 2.
                    {
                        assert!(
                            ((a.0 - c.x).abs() - c.w / 2.).abs() >= half,
                            "{kind:?} {c:?} {pair:?}"
                        );
                    }
                }
            }
        }
    }
}

fn tree(d: &Diagram, cards: &[Card], id: usize) -> Pt {
    let parent = &cards[id];
    let mut bounds = (parent.y - parent.h / 2., parent.y + parent.h / 2.);
    let mut left = false;
    let mut stack: Option<Pt> = None;
    for (child, _) in d.nodes.iter().enumerate().filter(|(_, n)| n.parent == id) {
        let next = cards[child].x < parent.x;
        if next != left {
            assert!(!left);
            if let Some((top, bottom)) = stack {
                assert_eq!(id, 0);
                assert!((top + bottom - 2. * parent.y).abs() < 0.001);
            }
            stack = None;
            left = true;
        }
        if id != 0 {
            assert_eq!(next, parent.x < cards[0].x);
        }
        let (top, bottom) = tree(d, cards, child);
        if let Some((_, end)) = stack {
            assert!(top - end > 12.)
        }
        stack = Some((stack.map_or(top, |s| s.0), bottom));
        bounds = (bounds.0.min(top), bounds.1.max(bottom));
    }
    if let Some((top, bottom)) = stack {
        assert!((top + bottom - 2. * parent.y).abs() < 0.001)
    }
    bounds
}

#[test]
fn variable_width_layouts() {
    let mut rng = Rng::from_seed(52615261);
    let long = "가나다 Wi ".repeat(9);
    let message = "긴 문장 Wi 가나다라 ".repeat(6);
    for case in 0..200 {
        let count = if case == 0 { 60 } else { 6 + rng.below(55) };
        let dir = rng.pick(&["TB", "BT", "LR", "RL"]).unwrap();
        let mut flow = format!("graph {dir}\nN0-->N1\nsubgraph G [묶음 Wi]\n");
        let mut seq = String::from("sequenceDiagram\n");
        let mut mind = String::from("mindmap\n");
        let mut time = String::from("timeline LR\n");
        let mut depth = 0;
        let mut nodes = 0;
        for i in 0..count {
            let word = *rng
                .pick(&["Wi", "한글", "iWide 한글", long.trim()])
                .unwrap();
            let text = format!("{word} {i}");
            if i > 0 && i < count - 1 {
                let (a, b) = rng
                    .pick(&[
                        ("[", "]"),
                        ("((", "))"),
                        ("[(", ")]"),
                        ("[[", "]]"),
                        ("{", "}"),
                        ("{{", "}}"),
                        ("([", "])"),
                        ("[/", "/]"),
                        ("[\\", "\\]"),
                        ("[/", "\\]"),
                        ("[\\", "/]"),
                        (">", "]"),
                        ("(((", ")))"),
                        ("(", ")"),
                    ])
                    .unwrap();
                writeln!(flow, "N{i}{a}{text}{b}").unwrap();
                if i > 1 {
                    let prev = 1 + rng.below(i - 1);
                    writeln!(flow, "N{prev}-->|Wi 글|N{i}").unwrap();
                }
            }
            writeln!(seq, "participant P{i} as {text}").unwrap();
            if i > 0 {
                depth = 1 + rng.below((depth + 1).min(12))
            }
            writeln!(mind, "{}N{i}[{text}]", " ".repeat(depth as usize)).unwrap();
            if nodes + 3 <= count {
                if rng.chance(1, 3) || i == 0 {
                    writeln!(time, "section {text}").unwrap();
                    nodes += 1;
                }
                writeln!(time, "{i}월 : {text}").unwrap();
                nodes += 2;
            }
        }
        while nodes < count {
            time.push_str(": 추가 Wi\n");
            nodes += 1;
        }
        flow.push_str("end");
        seq.push_str("loop 반복\nalt 선택\n");
        for i in 0..count {
            if i == count / 2 {
                seq.push_str("else 거부\n")
            }
            let j = rng.below(count);
            let text = *rng.pick(&["Wi", "한글", message.trim()]).unwrap();
            writeln!(seq, "P{i}->>P{j}: {text}").unwrap();
        }
        seq.push_str("end\nend");
        for src in [flow, seq, mind, time] {
            let d = read(&src).unwrap();
            assert_eq!(d.nodes.len(), count as usize);
            let width = if case % 2 == 0 { 12000. } else { 240. };
            let p = d.lay_out(width, &Variable).unwrap();
            check(&p, d.kind());
            if d.kind() == Kind::Mindmap {
                tree(&d, &p.scene.cards, 0);
            }
        }
    }
}

#[test]
fn svg_titles_and_masks_follow_the_group_surface() {
    for theme in [LIGHT, Theme::new(Mode::Dark)] {
        let color = |role| {
            let ink = theme.color(role);
            format!("fill=\"#{:02X}{:02X}{:02X}\"", ink.r, ink.g, ink.b)
        };
        for src in [
            "graph;subgraph G [데몬];A-->|조건|B;end",
            "sequenceDiagram;loop 반복;A->>B: 확인;end",
        ] {
            let svg = picture(src).svg(theme);
            assert_eq!(svg.matches(&color(kestrel_ui::Role::Background)).count(), 1);
            assert_eq!(svg.matches(&color(kestrel_ui::Role::Bar)).count(), 2);
        }
        let p = picture("timeline LR\nsection 가을\n9월 : 일");
        let svg = p.svg(theme);
        assert_eq!(svg.matches(&color(kestrel_ui::Role::Background)).count(), 1);
        let title = &p.scene.cards[1];
        let period = &p.scene.cards[2];
        assert!(period.y - period.h / 2. - title.y - title.h / 2. >= 8.);
    }
}
