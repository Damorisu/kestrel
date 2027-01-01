use super::*;
use crate::png_decode::decode_png;
use kestrel_sys::apple::Bitmap;
use kestrel_ui::{Builder, Command, Face, Font, Point, Rect, Rgba, Size};
use std::{
    cell::Cell,
    collections::HashSet,
    sync::{Mutex, MutexGuard, PoisonError},
};

mod partial;

const WHITE: Rgba = Rgba::rgb(255, 255, 255);
const DARK_BG: Rgba = Rgba::rgb(11, 11, 11);
const PANEL: Rgba = Rgba::rgb(36, 36, 36);
const RED: Rgba = Rgba::rgb(220, 40, 20);
const GREEN: Rgba = Rgba::rgb(20, 190, 70);
const BLUE: Rgba = Rgba::rgb(30, 110, 230);
const YELLOW: Rgba = Rgba::rgb(240, 200, 15);
const CYAN: Rgba = Rgba::rgb(20, 180, 210);
const INK: Rgba = Rgba::rgb(15, 15, 15);

pub(crate) fn draw_alone() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn pt(x: f64, y: f64) -> Point {
    Point::new(x, y).unwrap()
}

pub(crate) fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(x, y, w, h).unwrap()
}

pub(crate) fn size(w: f64, h: f64) -> Size {
    Size::new(w, h).unwrap()
}

pub(crate) fn font(face: Face, size_pt: f64) -> Font {
    Font::new(face, size_pt).unwrap()
}

pub(crate) fn assert_rgba_near(actual: [u8; 4], expected: Rgba, label: &str) {
    assert_eq!(actual[3], 255, "{label}: alpha {}", actual[3]);
    assert!(
        actual[0].abs_diff(expected.r) <= 1,
        "{label}: r={} expected {}",
        actual[0],
        expected.r
    );
    assert!(
        actual[1].abs_diff(expected.g) <= 1,
        "{label}: g={} expected {}",
        actual[1],
        expected.g
    );
    assert!(
        actual[2].abs_diff(expected.b) <= 1,
        "{label}: b={} expected {}",
        actual[2],
        expected.b
    );
}

#[derive(Debug, PartialEq)]
enum RecordedCall {
    Polygon(Vec<SysPoint>, SysRgba),
    Fill {
        rect: SysRect,
        radius: f64,
        color: SysRgba,
    },
    Line {
        from: SysPoint,
        to: SysPoint,
        width: f64,
        color: SysRgba,
    },
    PushClip(SysRect),
    PopClip,
    Text {
        text: String,
        face: Face,
        pt: f64,
        origin: SysPoint,
        color: SysRgba,
    },
}

struct RecordedLine {
    face: Face,
    pt: f64,
    text: String,
}

#[derive(Default)]
struct RecordingTarget {
    calls: Vec<RecordedCall>,
    open_clips: usize,
}

impl DrawTarget<RecordedLine> for RecordingTarget {
    fn picture(&mut self, _: SysRect, _: &kestrel_ui::Picture) -> Result<()> {
        Ok(())
    }

    fn polygon(&mut self, points: &[SysPoint], color: SysRgba) -> Result<()> {
        self.calls
            .push(RecordedCall::Polygon(points.to_vec(), color));
        Ok(())
    }
    fn fill(&mut self, rect: SysRect, radius: f64, color: SysRgba) -> Result<()> {
        self.calls.push(RecordedCall::Fill {
            rect,
            radius,
            color,
        });
        Ok(())
    }

    fn line(&mut self, from: SysPoint, to: SysPoint, width: f64, color: SysRgba) -> Result<()> {
        self.calls.push(RecordedCall::Line {
            from,
            to,
            width,
            color,
        });
        Ok(())
    }

    fn push_clip(&mut self, rect: SysRect) -> Result<()> {
        self.open_clips += 1;
        self.calls.push(RecordedCall::PushClip(rect));
        Ok(())
    }

    fn pop_clip(&mut self) -> Result<()> {
        self.open_clips = self.open_clips.saturating_sub(1);
        self.calls.push(RecordedCall::PopClip);
        Ok(())
    }

    fn text(
        &mut self,
        line: &RecordedLine,
        origin: SysPoint,
        _: SysRect,
        color: SysRgba,
    ) -> Result<()> {
        self.calls.push(RecordedCall::Text {
            text: line.text.clone(),
            face: line.face,
            pt: line.pt,
            origin,
            color,
        });
        Ok(())
    }
}

struct FakeFont {
    face: Face,
    pt: f64,
}

#[derive(Default)]
struct FakeBackend {
    font_calls: usize,
    line_calls: Vec<String>,
    fail_fonts: bool,
    fail_framework_texts: HashSet<String>,
    fail_limit_texts: HashSet<String>,
}

impl ShapeBackend for FakeBackend {
    type Font = FakeFont;
    type Line = RecordedLine;

    fn font(&mut self, font: UiFont) -> std::result::Result<Self::Font, kestrel_sys::Error> {
        self.font_calls += 1;
        if self.fail_fonts {
            return Err(kestrel_sys::Error::Framework(
                "CTFontCreateUIFontForLanguage",
            ));
        }
        Ok(FakeFont {
            face: font.face(),
            pt: font.pt(),
        })
    }

    fn line(
        &mut self,
        font: &Self::Font,
        text: &str,
    ) -> std::result::Result<Self::Line, kestrel_sys::Error> {
        self.line_calls.push(text.to_owned());
        if self.fail_limit_texts.contains(text) {
            return Err(kestrel_sys::Error::Limit("line bytes"));
        }
        if self.fail_framework_texts.contains(text) {
            return Err(kestrel_sys::Error::Framework(
                "CTTypesetterCreateWithAttributedStringAndOptions",
            ));
        }
        Ok(RecordedLine {
            face: font.face,
            pt: font.pt,
            text: text.to_owned(),
        })
    }
}

fn fixed_clip_scene() -> DisplayList {
    let mut b = Builder::new(size(240.0, 200.0)).unwrap();
    b.push(Command::Fill {
        rect: rect(0.0, 0.0, 240.0, 200.0),
        radius: 0.0,
        color: RED,
    })
    .unwrap();
    b.push(Command::Fill {
        rect: rect(0.0, 100.0, 240.0, 100.0),
        radius: 0.0,
        color: BLUE,
    })
    .unwrap();
    b.push(Command::PushClip(rect(40.0, 40.0, 160.0, 120.0)))
        .unwrap();
    b.push(Command::Fill {
        rect: rect(0.0, 0.0, 240.0, 200.0),
        radius: 0.0,
        color: GREEN,
    })
    .unwrap();
    b.push(Command::PushClip(rect(80.0, 70.0, 80.0, 60.0)))
        .unwrap();
    b.push(Command::Fill {
        rect: rect(0.0, 0.0, 240.0, 200.0),
        radius: 0.0,
        color: YELLOW,
    })
    .unwrap();
    b.push(Command::PopClip).unwrap();
    b.push(Command::Line {
        from: pt(0.0, 50.0),
        to: pt(240.0, 50.0),
        width: 1.0,
        color: INK,
    })
    .unwrap();
    b.push(Command::Text {
        origin: pt(48.0, 150.0),
        font: font(Face::System, 14.0),
        color: INK,
        text: "합성 한글".to_owned(),
    })
    .unwrap();
    b.push(Command::PopClip).unwrap();
    b.push(Command::Fill {
        rect: rect(210.0, 10.0, 20.0, 20.0),
        radius: 4.0,
        color: CYAN,
    })
    .unwrap();
    b.finish().unwrap()
}

#[test]
fn fixed_list_produces_identical_calls_and_preserves_top_bottom_colors_outside_clip() {
    let list = fixed_clip_scene();

    for scale in [1u8, 2u8] {
        let mut win_renderer = RendererInner::new(FakeBackend::default());
        let mut win_target = RecordingTarget::default();
        win_renderer
            .draw_into(&mut win_target, &list, f64::from(scale), list.size().rect())
            .unwrap();

        let mut png_renderer = RendererInner::new(FakeBackend::default());
        let mut png_target = RecordingTarget::default();
        png_renderer
            .png_with(&list, scale, |spec, renderer| {
                assert_eq!((spec.width, spec.height, spec.scale), (240, 200, scale));
                renderer.draw_into(
                    &mut png_target,
                    &list,
                    f64::from(spec.scale),
                    list.size().rect(),
                )
            })
            .unwrap();

        assert_eq!(win_target.calls, png_target.calls, "scale={scale}");
        assert_eq!(win_target.open_clips, 0);
        assert_eq!(png_target.open_clips, 0);
    }

    let _alone = draw_alone();
    let mut renderer = Renderer::new().unwrap();
    for scale in [1u8, 2u8] {
        let s = usize::from(scale);
        let mut bitmap = Bitmap::new(240, 200, scale).unwrap();
        {
            let mut canvas = bitmap.canvas();
            renderer
                .draw(&mut canvas, &list, f64::from(scale), list.size().rect())
                .unwrap();
        }
        let from_draw = bitmap.png().unwrap();
        let from_png = renderer.png(&list, scale).unwrap();
        assert_eq!(from_draw, from_png, "scale={scale}");

        let decoded = decode_png(&from_png).unwrap();
        assert_eq!((decoded.width, decoded.height), (240 * s, 200 * s));

        assert_rgba_near(decoded.pixel(15 * s, 15 * s).unwrap(), RED, "top-left");
        assert_rgba_near(decoded.pixel(120 * s, 15 * s).unwrap(), RED, "top-mid");
        assert_rgba_near(decoded.pixel(15 * s, 185 * s).unwrap(), BLUE, "bot-left");
        assert_rgba_near(decoded.pixel(220 * s, 185 * s).unwrap(), BLUE, "bot-right");
        assert_ne!(
            decoded.pixel(15 * s, 15 * s),
            decoded.pixel(15 * s, 185 * s)
        );

        assert_rgba_near(decoded.pixel(50 * s, 60 * s).unwrap(), GREEN, "outer-clip");
        assert_rgba_near(
            decoded.pixel(120 * s, 100 * s).unwrap(),
            YELLOW,
            "inner-clip",
        );
        assert_rgba_near(
            decoded.pixel(220 * s, 20 * s).unwrap(),
            CYAN,
            "post-pop-outside",
        );

        assert_rgba_near(
            decoded.pixel(15 * s, 50 * s).unwrap(),
            RED,
            "clipped-line-left",
        );
        assert_rgba_near(
            decoded.pixel(225 * s, 50 * s).unwrap(),
            RED,
            "clipped-line-right",
        );
    }
}

#[test]
fn six_size_scale_png_renders_decode_exact_dimensions_and_flat_srgb_colors() {
    let _alone = draw_alone();
    let mut renderer = Renderer::new().unwrap();
    let cases = [
        (960u32, 600u32, 1u8),
        (960, 600, 2),
        (1440, 900, 1),
        (1440, 900, 2),
        (2560, 1440, 1),
        (2560, 1440, 2),
    ];

    for (w, h, scale) in cases {
        let wf = f64::from(w);
        let hf = f64::from(h);
        let mut b = Builder::new(size(wf, hf)).unwrap();
        b.push(Command::Fill {
            rect: rect(0.0, 0.0, wf, hf),
            radius: 0.0,
            color: DARK_BG,
        })
        .unwrap();
        b.push(Command::Fill {
            rect: rect(0.0, 0.0, wf, 44.0),
            radius: 0.0,
            color: PANEL,
        })
        .unwrap();
        b.push(Command::Fill {
            rect: rect(24.0, 80.0, 220.0, hf - 120.0),
            radius: 6.0,
            color: BLUE,
        })
        .unwrap();
        b.push(Command::Fill {
            rect: rect(wf - 260.0, hf - 160.0, 220.0, 120.0),
            radius: 0.0,
            color: GREEN,
        })
        .unwrap();
        b.push(Command::Line {
            from: pt(0.0, 44.0),
            to: pt(wf, 44.0),
            width: 1.0,
            color: YELLOW,
        })
        .unwrap();
        b.push(Command::Text {
            origin: pt(36.0, 116.0),
            font: font(Face::System, 14.0),
            color: WHITE,
            text: "Kestrel 합성 장면".to_owned(),
        })
        .unwrap();
        let list = b.finish().unwrap();

        let png_bytes = renderer.png(&list, scale).unwrap();
        let decoded = decode_png(&png_bytes).unwrap();
        let s = usize::from(scale);
        assert_eq!(
            (decoded.width, decoded.height),
            (w as usize * s, h as usize * s),
            "{w}x{h}@{scale}x"
        );

        let tag = format!("{w}x{h}@{scale}x");
        assert_rgba_near(
            decoded.pixel(12 * s, 12 * s).unwrap(),
            PANEL,
            &format!("{tag} toolbar"),
        );
        assert_rgba_near(
            decoded
                .pixel((w as usize / 2) * s, (h as usize / 2) * s)
                .unwrap(),
            DARK_BG,
            &format!("{tag} bg"),
        );
        assert_rgba_near(
            decoded.pixel(120 * s, (h as usize - 80) * s).unwrap(),
            BLUE,
            &format!("{tag} sidebar"),
        );
        assert_rgba_near(
            decoded
                .pixel((w as usize - 120) * s, (h as usize - 100) * s)
                .unwrap(),
            GREEN,
            &format!("{tag} card"),
        );

        let line_y = 44 * s;
        assert_rgba_near(
            decoded.pixel(50 * s, line_y).unwrap(),
            YELLOW,
            &format!("{tag} 1px-line"),
        );
        assert_rgba_near(
            decoded.pixel(50 * s, line_y - 1).unwrap(),
            PANEL,
            &format!("{tag} above-1px-line"),
        );
        assert_rgba_near(
            decoded.pixel(50 * s, line_y + 1).unwrap(),
            DARK_BG,
            &format!("{tag} below-1px-line"),
        );
    }
}

#[test]
fn typesetting_failure_falls_back_once_in_draw_and_errors_in_png() {
    let mut b = Builder::new(size(240.0, 200.0)).unwrap();
    b.push(Command::Fill {
        rect: rect(0.0, 0.0, 240.0, 200.0),
        radius: 0.0,
        color: WHITE,
    })
    .unwrap();
    b.push(Command::Text {
        origin: pt(16.0, 40.0),
        font: font(Face::System, 14.0),
        color: INK,
        text: "bad-line".to_owned(),
    })
    .unwrap();
    let list = b.finish().unwrap();

    let mut backend = FakeBackend::default();
    backend.fail_framework_texts.insert("bad-line".to_owned());
    let mut renderer = RendererInner::new(backend);
    let mut target = RecordingTarget::default();
    renderer
        .draw_into(&mut target, &list, 1.0, list.size().rect())
        .unwrap();
    assert!(renderer.fallback_used);
    assert_eq!(renderer.backend.line_calls, ["bad-line", FALLBACK_TEXT]);
    assert!(matches!(
        target.calls.last(),
        Some(RecordedCall::Text { text, .. }) if text == FALLBACK_TEXT
    ));

    let png_err = renderer.png_with(&list, 1, |spec, renderer| {
        let mut png_target = RecordingTarget::default();
        renderer.draw_into(
            &mut png_target,
            &list,
            f64::from(spec.scale),
            list.size().rect(),
        )
    });
    assert_eq!(
        png_err,
        Err(Error::Sys(kestrel_sys::Error::Framework(
            "CTTypesetterCreateWithAttributedStringAndOptions"
        )))
    );
    assert!(!renderer.fallback_used);
    assert_eq!(
        renderer.backend.line_calls,
        ["bad-line", FALLBACK_TEXT, "bad-line"]
    );

    let mut both_fail = FakeBackend::default();
    both_fail.fail_framework_texts.insert("bad-line".to_owned());
    both_fail
        .fail_framework_texts
        .insert(FALLBACK_TEXT.to_owned());
    let mut renderer2 = RendererInner::new(both_fail);
    let mut target2 = RecordingTarget::default();
    let err = renderer2.draw_into(&mut target2, &list, 1.0, list.size().rect());
    assert_eq!(
        err,
        Err(Error::Sys(kestrel_sys::Error::Framework(
            "CTTypesetterCreateWithAttributedStringAndOptions"
        )))
    );
    assert!(!renderer2.fallback_used);
    assert_eq!(renderer2.backend.line_calls, ["bad-line", FALLBACK_TEXT]);

    let mut limit_fail = FakeBackend::default();
    limit_fail.fail_limit_texts.insert("bad-line".to_owned());
    let mut renderer3 = RendererInner::new(limit_fail);
    let mut target3 = RecordingTarget::default();
    let err = renderer3.draw_into(&mut target3, &list, 1.0, list.size().rect());
    assert_eq!(
        err,
        Err(Error::Sys(kestrel_sys::Error::Limit("line bytes")))
    );
    assert!(!renderer3.fallback_used);
    assert_eq!(renderer3.backend.line_calls, ["bad-line"]);

    let mut font_fail = FakeBackend {
        fail_fonts: true,
        ..Default::default()
    };
    font_fail.fail_framework_texts.insert("bad-line".to_owned());
    let mut renderer4 = RendererInner::new(font_fail);
    let mut target4 = RecordingTarget::default();
    let err = renderer4.draw_into(&mut target4, &list, 1.0, list.size().rect());
    assert_eq!(
        err,
        Err(Error::Sys(kestrel_sys::Error::Framework(
            "CTFontCreateUIFontForLanguage"
        )))
    );
    assert_eq!(renderer4.backend.font_calls, 1);
    assert!(renderer4.backend.line_calls.is_empty());

    let mut fb_builder = Builder::new(size(240.0, 200.0)).unwrap();
    fb_builder
        .push(Command::Fill {
            rect: rect(0.0, 0.0, 240.0, 200.0),
            radius: 0.0,
            color: WHITE,
        })
        .unwrap();
    fb_builder
        .push(Command::Text {
            origin: pt(16.0, 40.0),
            font: font(Face::System, 14.0),
            color: INK,
            text: FALLBACK_TEXT.to_owned(),
        })
        .unwrap();
    let fb_list = fb_builder.finish().unwrap();
    let mut fb_fail = FakeBackend::default();
    fb_fail
        .fail_framework_texts
        .insert(FALLBACK_TEXT.to_owned());
    let mut renderer5 = RendererInner::new(fb_fail);
    let mut target5 = RecordingTarget::default();
    assert!(
        renderer5
            .draw_into(&mut target5, &fb_list, 1.0, fb_list.size().rect())
            .is_err()
    );
    assert_eq!(renderer5.backend.line_calls, [FALLBACK_TEXT]);
}

#[test]
fn mid_draw_error_unwinds_open_clips_on_target() {
    let mut b = Builder::new(size(240.0, 200.0)).unwrap();
    b.push(Command::Fill {
        rect: rect(0.0, 0.0, 240.0, 200.0),
        radius: 0.0,
        color: WHITE,
    })
    .unwrap();
    b.push(Command::PushClip(rect(10.0, 10.0, 100.0, 100.0)))
        .unwrap();
    b.push(Command::PushClip(rect(20.0, 20.0, 50.0, 50.0)))
        .unwrap();
    b.push(Command::Text {
        origin: pt(24.0, 40.0),
        font: font(Face::System, 14.0),
        color: INK,
        text: "fail-inside-clip".to_owned(),
    })
    .unwrap();
    b.push(Command::PopClip).unwrap();
    b.push(Command::PopClip).unwrap();
    let list = b.finish().unwrap();

    let mut backend = FakeBackend::default();
    backend
        .fail_framework_texts
        .insert("fail-inside-clip".to_owned());
    backend
        .fail_framework_texts
        .insert(FALLBACK_TEXT.to_owned());
    let mut renderer = RendererInner::new(backend);
    let mut target = RecordingTarget::default();
    assert!(
        renderer
            .draw_into(&mut target, &list, 1.0, list.size().rect())
            .is_err()
    );
    assert_eq!(target.open_clips, 0);
}

#[test]
fn real_overlong_line_uses_fallback_in_draw_and_errors_in_png_when_rejected() {
    let long = "a".repeat(32_768);
    let sys_font = SysFont::new(SysFace::System, 13.0).unwrap();
    if SysLine::new(&sys_font, &long).is_ok() {
        return;
    }

    let mut b = Builder::new(size(240.0, 200.0)).unwrap();
    b.push(Command::Fill {
        rect: rect(0.0, 0.0, 240.0, 200.0),
        radius: 0.0,
        color: WHITE,
    })
    .unwrap();
    b.push(Command::Text {
        origin: pt(16.0, 40.0),
        font: font(Face::System, 13.0),
        color: INK,
        text: long,
    })
    .unwrap();
    let list = b.finish().unwrap();

    let _alone = draw_alone();
    let mut renderer = Renderer::new().unwrap();
    let mut bitmap = Bitmap::new(240, 200, 1).unwrap();
    {
        let mut canvas = bitmap.canvas();
        renderer
            .draw(&mut canvas, &list, 1.0, list.size().rect())
            .unwrap();
    }
    assert!(renderer.fallback_used());

    let png_err = renderer.png(&list, 1);
    assert!(matches!(
        png_err,
        Err(Error::Sys(kestrel_sys::Error::Framework(_)))
    ));
}

#[test]
fn line_cache_reuses_same_font_size_text_across_colors_and_positions() {
    let mut b = Builder::new(size(240.0, 200.0)).unwrap();
    b.push(Command::Fill {
        rect: rect(0.0, 0.0, 240.0, 200.0),
        radius: 0.0,
        color: WHITE,
    })
    .unwrap();
    b.push(Command::Text {
        origin: pt(10.0, 30.0),
        font: font(Face::System, 14.0),
        color: RED,
        text: "같은 줄".to_owned(),
    })
    .unwrap();
    b.push(Command::Text {
        origin: pt(40.0, 70.0),
        font: font(Face::System, 14.0),
        color: BLUE,
        text: "같은 줄".to_owned(),
    })
    .unwrap();
    b.push(Command::Text {
        origin: pt(10.0, 110.0),
        font: font(Face::Mono, 14.0),
        color: BLUE,
        text: "같은 줄".to_owned(),
    })
    .unwrap();
    b.push(Command::Text {
        origin: pt(10.0, 150.0),
        font: font(Face::System, 16.0),
        color: BLUE,
        text: "같은 줄".to_owned(),
    })
    .unwrap();
    let list = b.finish().unwrap();

    let mut renderer = RendererInner::new(FakeBackend::default());
    let mut target = RecordingTarget::default();
    renderer
        .draw_into(&mut target, &list, 1.0, list.size().rect())
        .unwrap();
    assert_eq!(renderer.backend.line_calls.len(), 3);
    assert_eq!(renderer.backend.font_calls, 3);
    assert_eq!(renderer.lines.len(), 3);

    renderer
        .draw_into(&mut target, &list, 1.0, list.size().rect())
        .unwrap();
    assert_eq!(renderer.backend.line_calls.len(), 3);

    renderer.clear_cache();
    assert_eq!(renderer.lines.len(), 0);
    renderer
        .draw_into(&mut target, &list, 1.0, list.size().rect())
        .unwrap();
    assert_eq!(renderer.backend.line_calls.len(), 6);
}

#[test]
fn one_pixel_line_scales_width_and_aligns_center_while_thick_line_stays_unchanged() {
    let mut b = Builder::new(size(200.0, 200.0)).unwrap();
    b.push(Command::Fill {
        rect: rect(0.0, 0.0, 200.0, 200.0),
        radius: 0.0,
        color: WHITE,
    })
    .unwrap();
    b.push(Command::Line {
        from: pt(10.0, 20.0),
        to: pt(100.0, 20.0),
        width: 1.0,
        color: RED,
    })
    .unwrap();
    b.push(Command::Line {
        from: pt(30.0, 40.0),
        to: pt(30.0, 120.0),
        width: 1.0,
        color: BLUE,
    })
    .unwrap();
    b.push(Command::Line {
        from: pt(10.0, 10.0),
        to: pt(50.0, 50.0),
        width: 1.0,
        color: GREEN,
    })
    .unwrap();
    b.push(Command::Line {
        from: pt(10.0, 140.0),
        to: pt(100.0, 140.0),
        width: 2.0,
        color: INK,
    })
    .unwrap();
    let list = b.finish().unwrap();

    let mut r1 = RendererInner::new(FakeBackend::default());
    let mut t1 = RecordingTarget::default();
    r1.draw_into(&mut t1, &list, 1.0, list.size().rect())
        .unwrap();
    assert_eq!(
        t1.calls[1],
        RecordedCall::Line {
            from: SysPoint { x: 10.0, y: 20.5 },
            to: SysPoint { x: 100.0, y: 20.5 },
            width: 1.0,
            color: to_sys_rgba(RED),
        }
    );
    assert_eq!(
        t1.calls[2],
        RecordedCall::Line {
            from: SysPoint { x: 30.5, y: 40.0 },
            to: SysPoint { x: 30.5, y: 120.0 },
            width: 1.0,
            color: to_sys_rgba(BLUE),
        }
    );
    assert_eq!(
        t1.calls[3],
        RecordedCall::Line {
            from: SysPoint { x: 10.0, y: 10.0 },
            to: SysPoint { x: 50.0, y: 50.0 },
            width: 1.01,
            color: to_sys_rgba(GREEN),
        }
    );
    assert_eq!(
        t1.calls[4],
        RecordedCall::Line {
            from: SysPoint { x: 10.0, y: 140.0 },
            to: SysPoint { x: 100.0, y: 140.0 },
            width: 2.0,
            color: to_sys_rgba(INK),
        }
    );

    let mut t2 = RecordingTarget::default();
    r1.draw_into(&mut t2, &list, 2.0, list.size().rect())
        .unwrap();
    assert_eq!(
        t2.calls[1],
        RecordedCall::Line {
            from: SysPoint { x: 10.0, y: 20.25 },
            to: SysPoint { x: 100.0, y: 20.25 },
            width: 0.5,
            color: to_sys_rgba(RED),
        }
    );
    assert_eq!(
        t2.calls[2],
        RecordedCall::Line {
            from: SysPoint { x: 30.25, y: 40.0 },
            to: SysPoint { x: 30.25, y: 120.0 },
            width: 0.5,
            color: to_sys_rgba(BLUE),
        }
    );
    assert_eq!(
        t2.calls[3],
        RecordedCall::Line {
            from: SysPoint { x: 10.0, y: 10.0 },
            to: SysPoint { x: 50.0, y: 50.0 },
            width: 0.505,
            color: to_sys_rgba(GREEN),
        }
    );
    assert_eq!(
        t2.calls[4],
        RecordedCall::Line {
            from: SysPoint { x: 10.0, y: 140.0 },
            to: SysPoint { x: 100.0, y: 140.0 },
            width: 2.0,
            color: to_sys_rgba(INK),
        }
    );

    let _alone = draw_alone();
    let mut real = Renderer::new().unwrap();
    let png2 = real.png(&list, 2).unwrap();
    let dec = decode_png(&png2).unwrap();
    assert_rgba_near(dec.pixel(100, 39).unwrap(), WHITE, "2x above hline");
    assert_rgba_near(dec.pixel(100, 40).unwrap(), RED, "2x on hline");
    assert_rgba_near(dec.pixel(100, 41).unwrap(), WHITE, "2x below hline");
    assert_rgba_near(dec.pixel(59, 140).unwrap(), WHITE, "2x left vline");
    assert_rgba_near(dec.pixel(60, 140).unwrap(), BLUE, "2x on vline");
    assert_rgba_near(dec.pixel(61, 140).unwrap(), WHITE, "2x right vline");
}

#[test]
fn invalid_background_scale_and_png_limits_reject_before_allocation_or_drawing() {
    let empty = Builder::new(size(200.0, 200.0)).unwrap().finish().unwrap();
    let mut non_fill = Builder::new(size(200.0, 200.0)).unwrap();
    non_fill
        .push(Command::Line {
            from: pt(0.0, 0.0),
            to: pt(10.0, 0.0),
            width: 1.0,
            color: INK,
        })
        .unwrap();
    let non_fill = non_fill.finish().unwrap();

    let mut translucent = Builder::new(size(200.0, 200.0)).unwrap();
    translucent
        .push(Command::Fill {
            rect: rect(0.0, 0.0, 200.0, 200.0),
            radius: 0.0,
            color: Rgba::new(255, 255, 255, 254),
        })
        .unwrap();
    let translucent = translucent.finish().unwrap();

    let mut rounded = Builder::new(size(200.0, 200.0)).unwrap();
    rounded
        .push(Command::Fill {
            rect: rect(0.0, 0.0, 200.0, 200.0),
            radius: 1.0,
            color: WHITE,
        })
        .unwrap();
    let rounded = rounded.finish().unwrap();

    let mut partial = Builder::new(size(200.0, 200.0)).unwrap();
    partial
        .push(Command::Fill {
            rect: rect(0.0, 0.0, 199.0, 200.0),
            radius: 0.0,
            color: WHITE,
        })
        .unwrap();
    let partial = partial.finish().unwrap();

    let mut shifted = Builder::new(size(200.0, 200.0)).unwrap();
    shifted
        .push(Command::Fill {
            rect: rect(1.0, 0.0, 200.0, 200.0),
            radius: 0.0,
            color: WHITE,
        })
        .unwrap();
    let shifted = shifted.finish().unwrap();

    let mut renderer = RendererInner::new(FakeBackend::default());
    for bad in [
        &empty,
        &non_fill,
        &translucent,
        &rounded,
        &partial,
        &shifted,
    ] {
        let mut target = RecordingTarget::default();
        assert_eq!(
            renderer.draw_into(&mut target, bad, 1.0, bad.size().rect()),
            Err(Error::Invalid("background"))
        );
        assert!(target.calls.is_empty());

        let allocs = Cell::new(0usize);
        let png_res = renderer.png_with::<()>(bad, 1, |_, _| {
            allocs.set(allocs.get() + 1);
            Ok(())
        });
        assert_eq!(png_res, Err(Error::Invalid("background")));
        assert_eq!(allocs.get(), 0);
    }

    let valid = fixed_clip_scene();
    for bad_scale in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        0.0,
        -0.0,
        -1.0,
        f64::from_bits(1),
    ] {
        let mut target = RecordingTarget::default();
        assert_eq!(
            renderer.draw_into(&mut target, &valid, bad_scale, valid.size().rect()),
            Err(Error::Invalid("scale"))
        );
        assert!(target.calls.is_empty());
    }

    let rejected_png = [
        (200.0, 200.0, 0u8, Error::Invalid("scale")),
        (200.0, 200.0, 3, Error::Invalid("scale")),
        (200.0, 200.0, 255, Error::Invalid("scale")),
        (199.0, 200.0, 1, Error::Invalid("png size")),
        (200.0, 199.0, 1, Error::Invalid("png size")),
        (200.5, 200.0, 1, Error::Invalid("png size")),
        (200.0, 200.25, 2, Error::Invalid("png size")),
        (4097.0, 200.0, 1, Error::Limit("png size")),
        (200.0, 4097.0, 1, Error::Limit("png size")),
        (4000.0, 2501.0, 2, Error::Limit("png pixels")),
        (2501.0, 4000.0, 2, Error::Limit("png pixels")),
        (4096.0, 4096.0, 2, Error::Limit("png pixels")),
    ];
    for (w, h, scale, expected) in rejected_png {
        let mut b = Builder::new(size(w, h)).unwrap();
        b.push(Command::Fill {
            rect: rect(0.0, 0.0, w, h),
            radius: 0.0,
            color: WHITE,
        })
        .unwrap();
        let list = b.finish().unwrap();
        let allocs = Cell::new(0usize);
        let res = renderer.png_with::<()>(&list, scale, |_, _| {
            allocs.set(allocs.get() + 1);
            Ok(())
        });
        assert_eq!(res, Err(expected), "({w}, {h}, {scale})");
        assert_eq!(allocs.get(), 0, "({w}, {h}, {scale})");
    }

    for (w, h, scale) in [
        (200.0, 200.0, 1u8),
        (200.0, 200.0, 2),
        (4096.0, 4096.0, 1),
        (4000.0, 2500.0, 2),
        (2500.0, 4000.0, 2),
    ] {
        assert_eq!(
            validate_png_spec(size(w, h), scale),
            Ok(PngSpec {
                width: w as u32,
                height: h as u32,
                scale,
            })
        );
    }

    let mut overflow_line = Builder::new(size(200.0, 200.0)).unwrap();
    overflow_line
        .push(Command::Fill {
            rect: rect(0.0, 0.0, 200.0, 200.0),
            radius: 0.0,
            color: WHITE,
        })
        .unwrap();
    overflow_line
        .push(Command::Line {
            from: pt(0.0, f64::MAX),
            to: pt(10.0, f64::MAX),
            width: 1.0,
            color: INK,
        })
        .unwrap();
    let overflow_line = overflow_line.finish().unwrap();
    let mut target = RecordingTarget::default();
    assert_eq!(
        renderer.draw_into(
            &mut target,
            &overflow_line,
            2.0,
            overflow_line.size().rect()
        ),
        Err(Error::Invalid("line"))
    );
    assert!(target.calls.is_empty());

    let mut min_b = Builder::new(size(200.0, 200.0)).unwrap();
    min_b
        .push(Command::Fill {
            rect: rect(0.0, 0.0, 200.0, 200.0),
            radius: 0.0,
            color: BLUE,
        })
        .unwrap();
    let min_list = min_b.finish().unwrap();
    let _alone = draw_alone();
    let mut real = Renderer::new().unwrap();
    let min_png = real.png(&min_list, 1).unwrap();
    let decoded = decode_png(&min_png).unwrap();
    assert_eq!((decoded.width, decoded.height), (200, 200));
    assert_rgba_near(decoded.pixel(100, 100).unwrap(), BLUE, "min-200x200");

    assert!(decode_png(&[]).is_err());
    assert!(decode_png(b"\x89PNG\r\n\x1a\n").is_err());
    let mut bad_crc = min_png.clone();
    let last_idat = bad_crc.len() - 18;
    bad_crc[last_idat] ^= 0xFF;
    assert!(decode_png(&bad_crc).is_err());
}

#[test]
fn renderer_line_cache_evicts_over_512_distinct_lines_in_single_frame() {
    let mut b = Builder::new(size(240.0, 200.0)).unwrap();
    b.push(Command::Fill {
        rect: rect(0.0, 0.0, 240.0, 200.0),
        radius: 0.0,
        color: WHITE,
    })
    .unwrap();
    let f = font(Face::System, 13.0);
    for i in 0..520 {
        b.push(Command::Text {
            origin: pt(10.0, 20.0),
            font: f,
            color: INK,
            text: format!("row-{i}"),
        })
        .unwrap();
    }
    let list = b.finish().unwrap();

    let mut renderer = RendererInner::new(FakeBackend::default());
    let mut target = RecordingTarget::default();
    renderer
        .draw_into(&mut target, &list, 1.0, list.size().rect())
        .unwrap();
    assert_eq!(renderer.lines.len(), MAX_CACHE_LINES);
    assert_eq!(renderer.backend.line_calls.len(), 520);
    assert!(renderer.lines.get(f, "row-0").is_none());
    assert!(renderer.lines.get(f, "row-7").is_none());
    assert!(renderer.lines.get(f, "row-8").is_some());
    assert!(renderer.lines.get(f, "row-519").is_some());
}

#[test]
fn picture_pixel_limits_are_inclusive() {
    for (w, h, scale) in [
        (1., 1., 2),
        (5000., 2000., 2),
        (5000., 2001., 1),
        (10000., 4000., 1),
    ] {
        assert_eq!(Renderer::picture_scale(size(w, h)).unwrap(), scale);
    }
    for (w, h) in [(10000., 4001.), (10001., 1.), (1., 10001.), (0., 1.)] {
        assert!(Renderer::picture_scale(size(w, h)).is_err());
    }
}

#[test]
fn picture_keeps_top_and_bottom_in_both_render_paths() {
    let _alone = draw_alone();
    let mut renderer = Renderer::new().unwrap();
    let source = renderer.png(&fixed_clip_scene(), 1).unwrap();
    let image = kestrel_sys::apple::picture::thumbnail(&source, 240.).unwrap();
    let mut b = Builder::new(size(240., 200.)).unwrap();
    let rect = rect(0., 0., 240., 200.);
    b.push(Command::Fill {
        rect,
        radius: 0.,
        color: WHITE,
    })
    .unwrap();
    b.push(Command::Picture {
        rect,
        picture: kestrel_ui::Picture(Rc::new(image)),
    })
    .unwrap();
    let list = b.finish().unwrap();
    let mut bitmap = Bitmap::new(240, 200, 1).unwrap();
    renderer
        .draw(&mut bitmap.canvas(), &list, 1., rect)
        .unwrap();
    let png = renderer.png(&list, 1).unwrap();
    assert_eq!(bitmap.png().unwrap(), png);
    let decoded = decode_png(&png).unwrap();
    assert_rgba_near(decoded.pixel(15, 15).unwrap(), RED, "top");
    assert_rgba_near(decoded.pixel(15, 185).unwrap(), BLUE, "bottom");
}
