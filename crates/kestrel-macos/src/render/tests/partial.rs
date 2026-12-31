use super::*;
use kestrel_base::rng::Rng;

const SIZE: (f64, f64) = (300.0, 220.0);
const TEXTS: [&str; 9] = [
    "합성 화면의 한 줄",
    "Slanted fjord f",
    "가\u{0301}\u{0302}\u{0303}\u{0304}\u{0305}\u{0306}\u{0307}\u{0308}\u{030A}\u{030B}\u{030C}",
    "겹친 표\u{0E4B}\u{0E4B}\u{0E4B}\u{0E4B}\u{0E4B}\u{0E4B}\u{0E4B}\u{0E4B}",
    "🏔️ 👩‍👩‍👧 🇰🇷",
    "ﷺ العربية",
    "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW",
    "jÅ|",
    "ༀཱིུ",
];

fn between(rng: &mut Rng, low: f64, high: f64) -> f64 {
    let step = rng.below(4_000) as f64 / 4_000.0;
    let place = low + (high - low) * step;
    if rng.chance(1, 2) {
        place.round()
    } else {
        place
    }
}

fn color(rng: &mut Rng) -> Rgba {
    let [r, g, b, a] = rng.next_u32().to_le_bytes();
    let a = if rng.chance(2, 3) { 255 } else { a };
    Rgba { r, g, b, a }
}

fn area(rng: &mut Rng) -> Rect {
    let (x, y) = (between(rng, -20.0, SIZE.0), between(rng, -20.0, SIZE.1));
    rect(x, y, between(rng, 0.0, 120.0), between(rng, 0.0, 60.0))
}

fn spot(rng: &mut Rng) -> Point {
    pt(between(rng, -20.0, SIZE.0), between(rng, -20.0, SIZE.1))
}

fn command(rng: &mut Rng, sloped: bool) -> Command {
    match rng.below(if sloped { 5 } else { 4 }) {
        4 => Command::Polygon {
            points: (0..3).map(|_| spot(rng)).collect(),
            color: color(rng),
        },
        0 => {
            let rect = area(rng);
            let most = rect.w().min(rect.h()) / 2.0;
            Command::Fill {
                rect,
                radius: between(rng, 0.0, most).min(most),
                color: color(rng),
            }
        }
        1 => {
            let from = spot(rng);
            let to = match rng.below(if sloped { 3 } else { 2 }) {
                0 => pt(from.x(), between(rng, 0.0, SIZE.1)),
                1 => pt(between(rng, 0.0, SIZE.0), from.y()),
                _ => spot(rng),
            };
            let width = *rng.pick(&[1.0, 1.0, 1.5, 6.0]).unwrap();
            Command::Line {
                from,
                to,
                width,
                color: color(rng),
            }
        }
        _ => {
            let faces = [Face::System, Face::Emphasis, Face::Slanted, Face::Mono];
            let face = *rng.pick(&faces).unwrap();
            Command::Text {
                origin: spot(rng),
                font: font(face, between(rng, 9.0, 30.0)),
                color: color(rng),
                text: (*rng.pick(&TEXTS).unwrap()).to_owned(),
            }
        }
    }
}

fn group(rng: &mut Rng, sloped: bool) -> Vec<Command> {
    let mut commands: Vec<_> = (0..=rng.below(4)).map(|_| command(rng, sloped)).collect();
    if rng.chance(1, 2) {
        commands.insert(0, Command::PushClip(area(rng)));
        if rng.chance(1, 3) {
            commands.insert(1, Command::PushClip(area(rng)));
            commands.push(Command::PopClip);
        }
        commands.push(Command::PopClip);
    }
    commands
}

fn edit(rng: &mut Rng, groups: &mut Vec<Vec<Command>>, sloped: bool) {
    let at = rng.below(groups.len() as u64) as usize;
    let other = rng.below(groups.len() as u64) as usize;
    match rng.below(5) {
        0 => groups.insert(at, group(rng, sloped)),
        1 if groups.len() > 1 => {
            groups.remove(at);
        }
        2 => groups.swap(at, other),
        3 => {
            let moved = groups.remove(at);
            groups.push(moved);
        }
        _ => groups[at] = group(rng, sloped),
    }
}

fn list(groups: &[Vec<Command>]) -> DisplayList {
    let mut out = Builder::new(size(SIZE.0, SIZE.1)).unwrap();
    out.push(Command::Fill {
        rect: rect(0.0, 0.0, SIZE.0, SIZE.1),
        radius: 0.0,
        color: WHITE,
    })
    .unwrap();
    for command in groups.iter().flatten() {
        out.push(command.clone()).unwrap();
    }
    out.finish().unwrap()
}

fn farthest(partly: &[u8], fully: &[u8]) -> u8 {
    let (partly, fully) = (decode_png(partly).unwrap(), decode_png(fully).unwrap());
    let channels = partly.rgba.iter().zip(&fully.rgba);
    channels.map(|(a, b)| a.abs_diff(*b)).max().unwrap()
}

fn compare(seeds: impl IntoIterator<Item = u64>, sloped: bool, most: u8) {
    for seed in seeds {
        let _alone = draw_alone();
        let mut rng = Rng::from_seed(seed);
        let scale = 1 + (seed % 2) as u8;
        let mut renderer = Renderer::new().unwrap();
        let blank = || Bitmap::new(SIZE.0 as u32, SIZE.1 as u32, scale).unwrap();
        let mut groups: Vec<_> = (0..12).map(|_| group(&mut rng, sloped)).collect();
        let mut before = list(&groups);
        let whole = before.size().rect();
        let mut kept = blank();
        let mut paint = |bitmap: &mut Bitmap, list: &DisplayList, areas: &[Rect]| {
            for area in areas {
                renderer
                    .draw(&mut bitmap.canvas(), list, f64::from(scale), *area)
                    .unwrap();
            }
            bitmap.png().unwrap()
        };
        paint(&mut kept, &before, &[whole]);
        for step in 0..4 {
            for _ in 0..=rng.below(2) {
                edit(&mut rng, &mut groups, sloped);
            }
            let after = list(&groups);
            let areas = after.changes(&before);
            let partly = paint(&mut kept, &after, areas.list());
            let fully = paint(&mut blank(), &after, &[whole]);
            let far = farthest(&partly, &fully);
            assert!(far <= most, "seed {seed} step {step}: {far} in {areas:?}");
            before = after;
        }
    }
}

#[test]
fn painting_only_the_changes_looks_the_same_as_painting_everything() {
    compare(0..80, false, 4);
}

#[test]
fn sloped_lines_cut_by_a_changed_area_differ_only_in_their_soft_edges() {
    let brushing_an_edge = [573, 731, 967, 1161];
    compare((80..160).chain(brushing_an_edge), true, 48);
}

#[test]
fn polygon_fills_only_the_clipped_interior() {
    let _alone = draw_alone();
    let list = list(&[vec![
        Command::PushClip(rect(20., 0., 100., 100.)),
        Command::Polygon {
            points: vec![pt(0., 0.), pt(100., 0.), pt(0., 100.)],
            color: RED,
        },
        Command::PopClip,
    ]]);
    let mut bitmap = Bitmap::new(200, 200, 1).unwrap();
    let mut canvas = bitmap.canvas();
    let color = to_sys_rgba(RED);
    let p = SysPoint { x: 1., y: 1. };
    for n in [0, 2, 17] {
        assert_eq!(
            canvas.polygon(&vec![p; n], color),
            Err(kestrel_sys::Error::Limit("polygon points"))
        )
    }
    assert_eq!(
        canvas.polygon(&[p, p, SysPoint { x: f64::NAN, y: 0. }], color),
        Err(kestrel_sys::Error::Invalid("point"))
    );
    let png = Renderer::new().unwrap().png(&list, 1).unwrap();
    let image = decode_png(&png).unwrap();
    for (x, y, expected) in [(30, 30, RED), (10, 10, WHITE), (80, 80, WHITE)] {
        assert_rgba_near(image.pixel(x, y).unwrap(), expected, "polygon");
    }
}
