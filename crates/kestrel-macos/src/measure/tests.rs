use super::*;
use kestrel_sys::apple::Font as SysFont;
use kestrel_text::segment::grapheme_indices;
use kestrel_ui::{Face, Font, MAX_TEXT_BYTES, Measure};

fn ui_font(face: Face, pt: f64) -> Font {
    Font::new(face, pt).unwrap()
}

fn grapheme_boundaries(text: &str) -> Vec<usize> {
    let mut bounds: Vec<usize> = grapheme_indices(text).map(|(i, _)| i).collect();
    bounds.push(text.len());
    bounds
}

fn line_height(m: UiMetrics) -> f64 {
    m.ascent + m.descent + m.leading
}

#[test]
fn empty_and_mixed_lines_share_exact_fixed_line_height_per_font() {
    let measure = CoreMeasure::new().unwrap();
    let samples = [
        "",
        "Hello World",
        "한글 문장 테스트",
        "Hello 한글 0123",
        "AB \u{1100}\u{1161} e\u{0301} \u{1F600}",
        "\u{1F469}\u{200D}\u{1F4BB}",
    ];

    for face in [Face::System, Face::Emphasis, Face::Slanted, Face::Mono] {
        for pt in [12.0, 13.0, 18.0, 24.0] {
            let font = ui_font(face, pt);
            let sys_font = SysFont::new(to_sys_face(face), pt).unwrap();
            let raw = sys_font.metrics().unwrap();
            let expected_h = ((raw.ascent + raw.descent + raw.leading) * 1.25).ceil();

            let empty = measure.metrics(font, "").unwrap();
            assert_eq!(empty.width, 0.0);
            assert!(empty.width.is_sign_positive());
            assert_eq!(line_height(empty), expected_h, "{face:?} {pt}");

            for &sample in &samples[1..] {
                let m = measure.metrics(font, sample).unwrap();
                assert!(m.width > 0.0, "{face:?} {pt} {sample:?}");
                assert_eq!(m.ascent, empty.ascent, "{face:?} {pt} {sample:?}");
                assert_eq!(m.descent, empty.descent, "{face:?} {pt} {sample:?}");
                assert_eq!(m.leading, empty.leading, "{face:?} {pt} {sample:?}");
                assert_eq!(line_height(m), expected_h, "{face:?} {pt} {sample:?}");
            }
        }
    }
}

#[test]
fn hangul_latin_nfd_combining_and_trailing_non_bmp_hit_and_x_stay_on_grapheme_boundaries() {
    let measure = CoreMeasure::new().unwrap();
    let samples = [
        "Hello 한글 0123",
        "AB \u{1100}\u{1161} C",
        "\u{1100}\u{1161}\u{11A8}",
        "AB e\u{0301} C",
        "Hello 한글 \u{1F600}",
        "\u{1F600}",
        "AB \u{1F469}\u{200D}\u{1F4BB} C",
    ];

    for face in [Face::System, Face::Emphasis, Face::Slanted, Face::Mono] {
        let font = ui_font(face, 16.0);
        assert_eq!(measure.x(font, "", 0), Ok(0.0));
        assert_eq!(measure.x(font, "", 1), Err(UiError::Invalid("text offset")));
        assert_eq!(measure.hit(font, "", 0.0), Ok(0));
        assert_eq!(measure.hit(font, "", -10.0), Ok(0));
        assert_eq!(measure.hit(font, "", 100.0), Ok(0));

        for sample in samples {
            let bounds = grapheme_boundaries(sample);
            let metrics = measure.metrics(font, sample).unwrap();
            let mut xs = Vec::with_capacity(bounds.len());
            for &b in &bounds {
                let x = measure.x(font, sample, b).unwrap();
                xs.push(x);
            }
            assert_eq!(xs.first().copied(), Some(0.0));
            assert!(
                (xs.last().copied().unwrap() - metrics.width).abs() < 1e-6,
                "{face:?} {sample:?}"
            );
            for pair in xs.windows(2) {
                assert!(pair[1] >= pair[0], "{face:?} {sample:?}: {pair:?}");
            }

            for byte in 0..=sample.len() {
                if !bounds.contains(&byte) {
                    assert_eq!(
                        measure.x(font, sample, byte),
                        Err(UiError::Invalid("text offset")),
                        "{face:?} {sample:?} byte={byte}"
                    );
                }
            }
            assert_eq!(
                measure.x(font, sample, sample.len() + 1),
                Err(UiError::Invalid("text offset"))
            );

            assert_eq!(measure.hit(font, sample, -20.0), Ok(0));
            assert_eq!(measure.hit(font, sample, 0.0), Ok(0));
            assert_eq!(
                measure.hit(font, sample, metrics.width + 50.0),
                Ok(sample.len())
            );

            let steps = 40usize;
            for step in 0..=steps {
                let probe = metrics.width * (step as f64 / steps as f64);
                let hit = measure.hit(font, sample, probe).unwrap();
                assert!(
                    bounds.contains(&hit),
                    "{face:?} {sample:?} probe={probe} hit={hit} not in {bounds:?}"
                );
            }
        }
    }
}

#[test]
fn limits_and_non_finite_inputs_rejected_before_coretext() {
    let measure = CoreMeasure::new().unwrap();
    let font = ui_font(Face::System, 14.0);
    let over = "a".repeat(MAX_TEXT_BYTES + 1);
    assert_eq!(
        measure.metrics(font, &over),
        Err(UiError::Limit("text bytes"))
    );
    assert_eq!(measure.x(font, &over, 0), Err(UiError::Limit("text bytes")));
    assert_eq!(
        measure.hit(font, &over, 0.0),
        Err(UiError::Limit("text bytes"))
    );

    for bad_x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            measure.hit(font, "", bad_x),
            Err(UiError::Invalid("x coordinate"))
        );
        assert_eq!(
            measure.hit(font, "합성 글", bad_x),
            Err(UiError::Invalid("x coordinate"))
        );
    }
}

struct MockLine {
    offsets: Vec<(usize, f64)>,
    hit_result: Option<usize>,
    width: f64,
}

struct MockBackend {
    font_metrics: SysMetrics,
    fail_line: bool,
    fail_font: bool,
    line_template: Option<MockLine>,
}

impl MeasureBackend for MockBackend {
    type Font = ();
    type Line = MockLine;

    fn font(&mut self, _font: UiFont) -> std::result::Result<Self::Font, kestrel_sys::Error> {
        if self.fail_font {
            return Err(kestrel_sys::Error::Framework(
                "CTFontCreateUIFontForLanguage",
            ));
        }
        Ok(())
    }

    fn font_metrics(
        &self,
        _font: &Self::Font,
    ) -> std::result::Result<SysMetrics, kestrel_sys::Error> {
        Ok(self.font_metrics)
    }

    fn line(
        &mut self,
        _font: &Self::Font,
        _text: &str,
    ) -> std::result::Result<Self::Line, kestrel_sys::Error> {
        if self.fail_line {
            return Err(kestrel_sys::Error::Framework(
                "CTTypesetterCreateWithAttributedStringAndOptions",
            ));
        }
        let template = self.line_template.as_ref().unwrap();
        Ok(MockLine {
            offsets: template.offsets.clone(),
            hit_result: template.hit_result,
            width: template.width,
        })
    }

    fn line_metrics(
        &self,
        line: &Self::Line,
    ) -> std::result::Result<SysMetrics, kestrel_sys::Error> {
        Ok(SysMetrics {
            width: line.width,
            ascent: 99.0,
            descent: 99.0,
            leading: 99.0,
        })
    }

    fn line_offset(
        &self,
        line: &Self::Line,
        unit: usize,
    ) -> std::result::Result<f64, kestrel_sys::Error> {
        line.offsets
            .iter()
            .find(|(u, _)| *u == unit)
            .map(|(_, x)| *x)
            .ok_or(kestrel_sys::Error::Invalid("utf16 offset"))
    }

    fn line_index(
        &self,
        line: &Self::Line,
        _x: f64,
    ) -> std::result::Result<Option<usize>, kestrel_sys::Error> {
        Ok(line.hit_result)
    }
}

#[test]
fn hit_resolves_grapheme_and_surrogate_interiors_with_front_tie_break_and_errors_on_none() {
    let font = ui_font(Face::System, 14.0);
    let base_metrics = SysMetrics {
        width: 0.0,
        ascent: 12.0,
        descent: 4.0,
        leading: 0.0,
    };

    let nfd = "A\u{1100}\u{1161}B";
    let make_inner = |offsets: Vec<(usize, f64)>, hit_result| {
        CoreMeasureInner::new(MockBackend {
            font_metrics: base_metrics,
            fail_line: false,
            fail_font: false,
            line_template: Some(MockLine {
                offsets,
                hit_result,
                width: 40.0,
            }),
        })
    };

    let mut inner = make_inner(vec![(0, 0.0), (1, 10.0), (3, 30.0), (4, 40.0)], Some(2));
    assert_eq!(inner.hit(font, nfd, 15.0), Ok(1));
    assert_eq!(inner.hit(font, nfd, 20.0), Ok(1));
    assert_eq!(inner.hit(font, nfd, 20.1), Ok(7));
    assert_eq!(inner.hit(font, nfd, f64::MAX), Ok(7));
    assert_eq!(inner.hit(font, nfd, f64::MIN), Ok(1));

    let emoji = "A\u{1F600}";
    let mut inner_surr = make_inner(vec![(0, 0.0), (1, 10.0), (3, 30.0)], Some(2));
    assert_eq!(inner_surr.hit(font, emoji, 15.0), Ok(1));
    assert_eq!(inner_surr.hit(font, emoji, 20.0), Ok(1));
    assert_eq!(inner_surr.hit(font, emoji, 25.0), Ok(5));

    let zwj = "\u{1F469}\u{200D}\u{1F4BB}";
    let mut inner_zwj = make_inner(vec![(0, 0.0), (5, 24.0)], Some(4));
    assert_eq!(inner_zwj.hit(font, zwj, 12.0), Ok(0));
    assert_eq!(inner_zwj.hit(font, zwj, 13.0), Ok(zwj.len()));

    let mut inner_none = make_inner(vec![(0, 0.0), (1, 10.0)], None);
    assert_eq!(
        inner_none.hit(font, "a", 5.0),
        Err(UiError::Measure("CTLineGetStringIndexForPosition"))
    );

    let mut inner_fail = CoreMeasureInner::new(MockBackend {
        font_metrics: base_metrics,
        fail_line: true,
        fail_font: false,
        line_template: None,
    });
    assert_eq!(
        inner_fail.metrics(font, "a"),
        Err(UiError::Measure(
            "CTTypesetterCreateWithAttributedStringAndOptions"
        ))
    );
    assert_eq!(
        inner_fail.x(font, "a", 0),
        Err(UiError::Measure(
            "CTTypesetterCreateWithAttributedStringAndOptions"
        ))
    );
    assert_eq!(
        inner_fail.hit(font, "a", 1.0),
        Err(UiError::Measure(
            "CTTypesetterCreateWithAttributedStringAndOptions"
        ))
    );

    assert_eq!(pick_closer_boundary(15.0, 0, 20.0, 4, 10.0), 0);
    assert_eq!(pick_closer_boundary(12.0, 0, 20.0, 4, 10.0), 4);
    assert_eq!(pick_closer_boundary(5.0, 0, 10.0, 4, 10.0), 0);

    assert_eq!(
        fixed_line_metrics(SysMetrics {
            width: 0.0,
            ascent: f64::MAX,
            descent: 4.0,
            leading: 0.0,
        }),
        Err(UiError::Measure("font metrics"))
    );

    let mut font_fail = CoreMeasureInner::new(MockBackend {
        font_metrics: base_metrics,
        fail_line: false,
        fail_font: true,
        line_template: None,
    });
    assert_eq!(
        font_fail.metrics(font, ""),
        Err(UiError::Measure("CTFontCreateUIFontForLanguage"))
    );
}

#[test]
fn real_overlong_line_returns_measure_error_without_fallback() {
    let long = "a".repeat(32_768);
    let sys_font = SysFont::new(to_sys_face(Face::System), 13.0).unwrap();
    if SysLine::new(&sys_font, &long).is_ok() {
        return;
    }
    let measure = CoreMeasure::new().unwrap();
    let font = ui_font(Face::System, 13.0);
    assert!(matches!(
        measure.metrics(font, &long),
        Err(UiError::Measure(_))
    ));
    assert!(matches!(
        measure.x(font, &long, 0),
        Err(UiError::Measure(_))
    ));
    assert!(matches!(
        measure.hit(font, &long, 0.0),
        Err(UiError::Measure(_))
    ));
}

#[test]
fn midpoint_prefers_front_even_when_core_text_returns_a_boundary() {
    let measure = CoreMeasure::new().unwrap();
    let font = ui_font(Face::Mono, 16.0);
    for text in ["a", "한", "e\u{301}", "\u{1F600}"] {
        let mid = measure.x(font, text, text.len()).unwrap() / 2.0;
        assert_eq!(measure.hit(font, text, mid), Ok(0), "{text}");
        assert_eq!(measure.hit(font, text, mid + 0.1), Ok(text.len()), "{text}");
    }
}
