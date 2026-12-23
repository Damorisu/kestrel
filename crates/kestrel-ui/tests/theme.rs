use kestrel_ui::{
    Builder, Command, Face, Font, Mode, Point, Rect, Result, Rgba, Role, Size, Theme, contrast,
};

const MODES: [Mode; 2] = [Mode::Light, Mode::Dark];
const BLACK: Rgba = Rgba::rgb(0, 0, 0);
const WHITE: Rgba = Rgba::rgb(255, 255, 255);

const SPEC: [(Role, &str, &str); 15] = [
    (Role::Background, "#FFFFFF", "#0B0B0B"),
    (Role::Panel, "#F5F5F5", "#242424"),
    (Role::Bar, "#EEEEEE", "#262626"),
    (Role::Track, "#DDDDDD", "#303030"),
    (Role::Selection, "#DBEAFE", "#363636"),
    (Role::Text, "#0B0B0B", "#F5F5F5"),
    (Role::Muted, "#474747", "#9C9C9C"),
    (Role::Focus, "#0F4A96", "#519CED"),
    (Role::KeyBackground, "#474747", "#9C9C9C"),
    (Role::KeyText, "#FFFFFF", "#0B0B0B"),
    (Role::Warning, "#FBB315", "#FBB315"),
    (Role::Danger, "#DC3C3D", "#DC3C3D"),
    (Role::Provider1, "#E76624", "#E76624"),
    (Role::Provider2, "#338CED", "#338CED"),
    (Role::Provider3, "#00A888", "#00A888"),
];

const TEXT: f64 = 4.5;
const MARK: f64 = 3.0;

const USED: [(Role, Role, f64); 18] = [
    (Role::Text, Role::Background, TEXT),
    (Role::Text, Role::Panel, TEXT),
    (Role::Text, Role::Bar, TEXT),
    (Role::Text, Role::Track, TEXT),
    (Role::Text, Role::Selection, TEXT),
    (Role::Muted, Role::Background, TEXT),
    (Role::Muted, Role::Panel, TEXT),
    (Role::Muted, Role::Bar, TEXT),
    (Role::Muted, Role::Track, TEXT),
    (Role::KeyText, Role::KeyBackground, TEXT),
    (Role::Focus, Role::Background, TEXT),
    (Role::Focus, Role::Panel, TEXT),
    (Role::Focus, Role::Track, TEXT),
    (Role::Focus, Role::Bar, MARK),
    (Role::Focus, Role::Selection, MARK),
    (Role::Provider1, Role::Background, MARK),
    (Role::Provider2, Role::Background, MARK),
    (Role::Provider3, Role::Background, MARK),
];

fn too_faint(mode: Mode, pairs: &[(Role, Role, f64)]) -> Vec<(Role, Role)> {
    let theme = Theme::new(mode);
    pairs
        .iter()
        .filter(|(front, back, least)| contrast(theme.color(*front), theme.color(*back)) < *least)
        .map(|(front, back, _)| (*front, *back))
        .collect()
}

#[test]
fn every_role_matches_the_written_palette() {
    for (role, light, dark) in SPEC {
        for (mode, hex) in [(Mode::Light, light), (Mode::Dark, dark)] {
            let color = Theme::new(mode).color(role).to_string();
            assert_eq!(color, format!("{hex}FF"), "{role:?} {mode:?}");
        }
    }
}

#[test]
fn contrast_follows_the_formula_on_both_sides_of_the_bend() {
    let gray = |v| Rgba::rgb(v, v, v);
    for (color, expected) in [
        (WHITE, 21.0),
        (BLACK, 1.0),
        (Rgba::rgb(255, 0, 0), 5.252),
        (Rgba::rgb(0, 255, 0), 15.304),
        (Rgba::rgb(0, 0, 255), 2.444),
        (Rgba::new(255, 0, 0, 0), 5.252),
        (gray(10), 1.060_705_396_709_767_4),
        (gray(11), 1.066_930_715_277_983_2),
    ] {
        assert!((contrast(color, BLACK) - expected).abs() < 1e-9, "{color}");
        assert!((contrast(BLACK, color) - expected).abs() < 1e-9, "{color}");
    }
}

#[test]
fn every_used_pair_is_readable_and_forbidden_pairs_are_caught() {
    for (front, back, least) in USED {
        assert!(!matches!(front, Role::Warning | Role::Danger));
        if back == Role::Selection && least == TEXT {
            assert_eq!(front, Role::Text);
        }
        if matches!(front, Role::Provider1 | Role::Provider2 | Role::Provider3) {
            assert_eq!((back, least), (Role::Background, MARK));
        }
    }
    for mode in MODES {
        assert_eq!(too_faint(mode, &USED), [], "{mode:?}");
    }
    for (mode, pair) in [
        (Mode::Dark, (Role::Muted, Role::Selection, TEXT)),
        (Mode::Light, (Role::Provider3, Role::Panel, MARK)),
    ] {
        assert_eq!(too_faint(mode, &[pair]), [(pair.0, pair.1)]);
    }
}

#[test]
fn a_status_keeps_its_name_without_hue() -> Result<()> {
    let gray = |color: Rgba| {
        let wanted = contrast(color, BLACK);
        (0..=255)
            .map(|v| Rgba::rgb(v, v, v))
            .min_by(|a, b| {
                let gap = |c: &Rgba| (contrast(*c, BLACK) - wanted).abs();
                gap(a).total_cmp(&gap(b))
            })
            .unwrap()
    };
    for mode in MODES {
        let theme = Theme::new(mode);
        for back in [Role::Background, Role::Panel, Role::Bar, Role::Selection] {
            let (front, back) = (gray(theme.color(Role::Text)), gray(theme.color(back)));
            let mut builder = Builder::new(Size::new(200.0, 40.0)?)?;
            builder.push(Command::Fill {
                rect: Rect::new(0.0, 0.0, 200.0, 40.0)?,
                radius: 0.0,
                color: back,
            })?;
            builder.push(Command::Text {
                origin: Point::new(8.0, 24.0)?,
                font: Font::new(Face::System, 13.0)?,
                color: front,
                text: "● 실행 중".to_owned(),
            })?;
            assert!(builder.finish()?.snapshot().contains("● 실행 중"));
            assert!(contrast(front, back) >= TEXT);
        }
    }
    Ok(())
}
