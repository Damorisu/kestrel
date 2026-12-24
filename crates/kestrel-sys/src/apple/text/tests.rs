use super::*;
use crate::apple::{Bitmap, Rect, Rgba, Size};
use std::cell::Cell;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDictionaryGetValue(dict: CfNonNull, key: CfRaw) -> CfRaw;
}

const ANYWHERE: Rect = Rect {
    origin: Point { x: 0.0, y: 0.0 },
    size: Size {
        width: 4096.0,
        height: 4096.0,
    },
};
const WHITE: Rgba = Rgba {
    r: 255,
    g: 255,
    b: 255,
    a: 255,
};
const RED: Rgba = Rgba {
    r: 220,
    g: 30,
    b: 20,
    a: 255,
};
const BLUE: Rgba = Rgba {
    r: 20,
    g: 80,
    b: 220,
    a: 255,
};
const GREEN: Rgba = Rgba {
    r: 20,
    g: 180,
    b: 50,
    a: 255,
};
const BLACK: Rgba = Rgba {
    r: 0,
    g: 0,
    b: 0,
    a: 255,
};

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect {
        origin: Point { x, y },
        size: Size {
            width: w,
            height: h,
        },
    }
}

fn bgra(color: Rgba) -> [u8; 4] {
    [color.b, color.g, color.r, color.a]
}

fn count_non_white(bitmap: &Bitmap, x0: usize, x1: usize, y0: usize, y1: usize) -> usize {
    let white = bgra(WHITE);
    let mut count = 0usize;
    for y in y0..y1 {
        for x in x0..x1 {
            if bitmap.pixel(x, y) != Some(white) {
                count += 1;
            }
        }
    }
    count
}

#[test]
fn stacked_marks_stay_inside_the_area_of_their_text() {
    let font = Font::new(Face::System, 16.0).unwrap();
    let line = Line::new(&font, &format!("e{}", "\u{0301}".repeat(40))).unwrap();
    let ink_above = |area: Rect| {
        let mut bitmap = Bitmap::new(200, 200, 1).unwrap();
        {
            let mut canvas = bitmap.canvas();
            canvas
                .fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, WHITE)
                .unwrap();
            canvas
                .text(&line, Point { x: 40.0, y: 180.0 }, area, BLACK)
                .unwrap();
        }
        assert!(count_non_white(&bitmap, 0, 200, 148, 196) > 0);
        count_non_white(&bitmap, 0, 200, 0, 148)
    };
    assert!(ink_above(ANYWHERE) > 0);
    assert_eq!(ink_above(rect(24.0, 148.0, 176.0, 48.0)), 0);
}

#[test]
fn font_size_and_metrics_bounds_reject_before_call() {
    let rejected = [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        -100.0,
        -1.0,
        -0.0,
        0.0,
        f64::MIN_POSITIVE,
        0.999_999,
        256.000_001,
        257.0,
        f64::MAX,
    ];
    for face in [Face::System, Face::Emphasis, Face::Slanted, Face::Mono] {
        for bad_pt in rejected {
            let calls = Cell::new(0usize);
            let res = create_font_with(face, bad_pt, |_, _| {
                calls.set(calls.get() + 1);
                Ok(())
            });
            assert_eq!(res, Err(Error::Invalid("font size")), "{face:?} {bad_pt}");
            assert_eq!(calls.get(), 0, "{face:?} {bad_pt}");
            assert_eq!(
                Font::new(face, bad_pt).err(),
                Some(Error::Invalid("font size")),
                "{face:?} {bad_pt}"
            );
        }

        let mut prev_ascent = 0.0;
        for pt in [1.0, 13.5, 48.0, 256.0] {
            let calls = Cell::new(0usize);
            let checked = create_font_with(face, pt, |ui_type, checked_pt| {
                calls.set(calls.get() + 1);
                Ok((ui_type, checked_pt))
            });
            assert_eq!(checked, Ok((face.ui_font_type(), pt)));
            assert_eq!(calls.get(), 1);

            let font = Font::new(face, pt).unwrap();
            let metrics = font.metrics().unwrap();
            assert_eq!(metrics.width, 0.0);
            assert!(metrics.width.is_sign_positive());
            assert!(metrics.ascent > prev_ascent, "{face:?} {pt} {metrics:?}");
            assert!(metrics.descent >= 0.0);
            assert!(metrics.leading >= 0.0);
            assert!(metrics.ascent.is_finite());
            assert!(metrics.descent.is_finite());
            assert!(metrics.leading.is_finite());
            prev_ascent = metrics.ascent;
        }
    }

    let mono = Font::new(Face::Mono, 14.0).unwrap();
    let mono_i = Line::new(&mono, "iiii").unwrap().metrics().unwrap().width;
    let mono_w = Line::new(&mono, "WWWW").unwrap().metrics().unwrap().width;
    assert!((mono_i - mono_w).abs() < 1e-6, "mono {mono_i} vs {mono_w}");

    let sys = Font::new(Face::System, 14.0).unwrap();
    let sys_i = Line::new(&sys, "iiii").unwrap().metrics().unwrap().width;
    let sys_w = Line::new(&sys, "WWWW").unwrap().metrics().unwrap().width;
    assert!(sys_w > sys_i + 10.0, "sys {sys_i} vs {sys_w}");

    let emp = Font::new(Face::Emphasis, 14.0).unwrap();
    let sys_sample = Line::new(&sys, "MMMMMMMMMM")
        .unwrap()
        .metrics()
        .unwrap()
        .width;
    let emp_sample = Line::new(&emp, "MMMMMMMMMM")
        .unwrap()
        .metrics()
        .unwrap()
        .width;
    assert!(emp_sample > 0.0 && sys_sample > 0.0);
    assert_ne!(sys_sample, emp_sample);
}

#[test]
fn empty_line_has_zero_width_and_no_error() {
    for face in [Face::System, Face::Emphasis, Face::Slanted, Face::Mono] {
        let font = Font::new(face, 14.0).unwrap();
        let line = Line::new(&font, "").unwrap();
        let metrics = line.metrics().unwrap();
        assert_eq!(
            metrics,
            Metrics {
                width: 0.0,
                ascent: 0.0,
                descent: 0.0,
                leading: 0.0,
            }
        );
        assert!(metrics.width.is_sign_positive());
        assert_eq!(line.offset(0), Ok(0.0));
        assert!(line.offset(0).unwrap().is_sign_positive());
        assert_eq!(line.offset(1), Err(Error::Invalid("utf16 offset")));
        assert_eq!(line.offset(usize::MAX), Err(Error::Invalid("utf16 offset")));
        assert_eq!(line.index(0.0), Ok(None));
        assert_eq!(line.index(-0.0), Ok(None));
        assert_eq!(line.index(-10.0), Ok(None));
        assert_eq!(line.index(10.0), Ok(None));
        for bad_x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(line.index(bad_x), Err(Error::Invalid("x coordinate")));
        }

        let mut bitmap = Bitmap::new(200, 200, 1).unwrap();
        {
            let mut canvas = bitmap.canvas();
            canvas
                .fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, WHITE)
                .unwrap();
        }
        let baseline = bitmap.pixels().to_vec();
        {
            let mut canvas = bitmap.canvas();
            canvas
                .text(&line, Point { x: 20.0, y: 40.0 }, ANYWHERE, BLACK)
                .unwrap();
            assert_eq!(
                canvas.text(
                    &line,
                    Point {
                        x: f64::NAN,
                        y: 40.0
                    },
                    ANYWHERE,
                    BLACK
                ),
                Err(Error::Invalid("point"))
            );
        }
        assert_eq!(bitmap.pixels(), baseline.as_slice());
    }
}

#[test]
fn mixed_hangul_and_latin_positive_width_and_monotonic_offsets() {
    let sample = "Hello 한글 0123 가나다";
    let utf16_len: usize = sample.chars().map(char::len_utf16).sum();
    assert_eq!(utf16_len, 17);

    for face in [Face::System, Face::Emphasis, Face::Slanted, Face::Mono] {
        let font = Font::new(face, 16.0).unwrap();
        let line = Line::new(&font, sample).unwrap();
        let metrics = line.metrics().unwrap();
        assert!(metrics.width > 0.0, "{face:?}");
        assert!(metrics.ascent > 0.0, "{face:?}");
        assert!(metrics.descent >= 0.0, "{face:?}");
        assert!(metrics.leading >= 0.0, "{face:?}");

        let mut offsets = Vec::with_capacity(utf16_len + 1);
        for unit in 0..=utf16_len {
            offsets.push(line.offset(unit).unwrap());
        }
        assert_eq!(offsets.first().copied(), Some(0.0));
        assert!(
            (offsets.last().copied().unwrap() - metrics.width).abs() < 1e-6,
            "{face:?}: end {:?} vs width {}",
            offsets.last(),
            metrics.width
        );
        for pair in offsets.windows(2) {
            assert!(pair[1] > pair[0], "{face:?}: {:?} not increasing", pair);
        }

        assert_eq!(
            line.offset(utf16_len + 1),
            Err(Error::Invalid("utf16 offset"))
        );
        assert_eq!(line.index(-10.0), Ok(Some(0)));
        assert_eq!(line.index(0.0), Ok(Some(0)));
        assert_eq!(line.index(-0.0), Ok(Some(0)));
        assert_eq!(line.index(metrics.width + 50.0), Ok(Some(utf16_len)));

        let mut prev_hit = 0usize;
        for (i, pair) in offsets.windows(2).enumerate() {
            let mid = (pair[0] + pair[1]) * 0.5;
            let hit = line.index(mid).unwrap().unwrap();
            assert!(hit >= prev_hit, "{face:?} i={i}: {hit} < {prev_hit}");
            assert!(
                hit == i || hit == i + 1,
                "{face:?} i={i} mid={mid}: got {hit}"
            );
            prev_hit = hit;
        }
        for bad_x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(line.index(bad_x), Err(Error::Invalid("x coordinate")));
        }
    }

    let font = Font::new(Face::System, 15.0).unwrap();
    for special in [
        "\u{1100}\u{1161}",
        "AB e\u{0301} C",
        "a\0한",
        "a\nb",
        "\u{D7FF}\u{E000}\u{FFFF}",
    ] {
        let line = Line::new(&font, special).unwrap();
        let metrics = line.metrics().unwrap();
        assert!(metrics.width > 0.0, "{special:?}");
        let end: usize = special.chars().map(char::len_utf16).sum();
        assert_eq!(line.offset(0), Ok(0.0));
        assert!(line.offset(end).unwrap() > 0.0);
        assert_eq!(line.offset(end + 1), Err(Error::Invalid("utf16 offset")));
    }
    let newline_line = Line::new(&font, "a\nb").unwrap();
    assert!(newline_line.offset(3).unwrap() > newline_line.offset(1).unwrap());
}

#[test]
fn trailing_surrogate_pair_interior_rejected() {
    let font = Font::new(Face::System, 16.0).unwrap();

    let trailing = "Hello 한글 \u{1F600}";
    let line = Line::new(&font, trailing).unwrap();
    let metrics = line.metrics().unwrap();
    assert!(metrics.width > 0.0);
    assert_eq!(line.utf16_len, 11);
    assert_eq!(line.surrogate_mids, [10]);
    let x9 = line.offset(9).unwrap();
    let x11 = line.offset(11).unwrap();
    assert!(x9 > 0.0);
    assert!(x11 > x9);
    assert!((x11 - metrics.width).abs() < 1e-6);
    assert_eq!(line.offset(10), Err(Error::Invalid("utf16 offset")));
    assert_eq!(line.offset(12), Err(Error::Invalid("utf16 offset")));
    assert_eq!(line.index(metrics.width + 20.0), Ok(Some(11)));

    let single = Line::new(&font, "\u{1F600}").unwrap();
    assert_eq!(single.utf16_len, 2);
    assert_eq!(single.offset(0), Ok(0.0));
    assert_eq!(single.offset(1), Err(Error::Invalid("utf16 offset")));
    assert!(single.offset(2).unwrap() > 0.0);
    assert_eq!(single.offset(3), Err(Error::Invalid("utf16 offset")));

    let multi = Line::new(&font, "\u{1F600}a\u{1F980}").unwrap();
    assert_eq!(multi.utf16_len, 5);
    assert_eq!(multi.surrogate_mids, [1, 4]);
    let mut prev = -1.0;
    for valid in [0, 2, 3, 5] {
        let x = multi.offset(valid).unwrap();
        assert!(x > prev, "valid={valid}: {x} <= {prev}");
        prev = x;
    }
    for invalid in [1, 4, 6, usize::MAX] {
        assert_eq!(
            multi.offset(invalid),
            Err(Error::Invalid("utf16 offset")),
            "invalid={invalid}"
        );
    }

    let zwj = Line::new(&font, "\u{1F469}\u{200D}\u{1F4BB}").unwrap();
    assert_eq!(zwj.utf16_len, 5);
    assert_eq!(zwj.surrogate_mids, [1, 4]);
    assert_eq!(zwj.offset(1), Err(Error::Invalid("utf16 offset")));
    assert_eq!(zwj.offset(4), Err(Error::Invalid("utf16 offset")));
    assert_eq!(zwj.offset(6), Err(Error::Invalid("utf16 offset")));
    assert!(zwj.offset(0).is_ok());
    assert!(zwj.offset(2).is_ok());
    assert!(zwj.offset(3).is_ok());
    assert!(zwj.offset(5).unwrap() > 0.0);
}

#[test]
fn typesetter_options_disable_unbounded_layout_and_attributes_match_spec() {
    let font = Font::new(Face::System, 14.0).unwrap();
    let opts = create_typesetter_options().unwrap();
    let unbounded_key = unsafe { kCTTypesetterOptionAllowUnboundedLayout };
    let cf_false = unsafe { kCFBooleanFalse };
    let cf_true = unsafe { kCFBooleanTrue };
    let unbounded_val = unsafe { CFDictionaryGetValue(opts.as_ptr(), unbounded_key) };
    assert_eq!(unbounded_val, cf_false);
    assert_ne!(unbounded_val, cf_true);

    let attrs = create_attributes(&font).unwrap();
    let font_key = unsafe { kCTFontAttributeName };
    let color_key = unsafe { kCTForegroundColorFromContextAttributeName };
    let font_val = unsafe { CFDictionaryGetValue(attrs.as_ptr(), font_key) };
    let color_val = unsafe { CFDictionaryGetValue(attrs.as_ptr(), color_key) };
    assert_eq!(font_val, font.0.as_ptr().as_ptr().cast_const());
    assert_eq!(color_val, cf_true);
}

thread_local! {
    static FAIL_NEXT: Cell<&'static str> = const { Cell::new("") };
}

pub(super) fn inject_null(
    stage: &'static str,
    create: impl FnOnce() -> CfRaw,
) -> impl FnOnce() -> CfRaw {
    move || {
        if FAIL_NEXT.get() == stage {
            FAIL_NEXT.set("");
            ptr::null()
        } else {
            create()
        }
    }
}

#[test]
fn typesetting_null_failure_returns_framework_error() {
    FAIL_NEXT.set("font");
    assert_eq!(
        Font::new(Face::System, 14.0).err(),
        Some(Error::Framework("CTFontCreateUIFontForLanguage"))
    );
    FAIL_NEXT.set("slant");
    assert_eq!(
        Font::new(Face::Slanted, 14.0).err(),
        Some(Error::Framework("CTFontCreateCopyWithAttributes"))
    );
    let font = Font::new(Face::System, 14.0).unwrap();
    for text in ["합성 한글 text", ""] {
        FAIL_NEXT.set("typesetter");
        assert_eq!(
            Line::new(&font, text).err(),
            Some(Error::Framework(
                "CTTypesetterCreateWithAttributedStringAndOptions"
            ))
        );
        FAIL_NEXT.set("line");
        assert_eq!(
            Line::new(&font, text).err(),
            Some(Error::Framework("CTTypesetterCreateLine"))
        );
        assert!(Line::new(&font, text).is_ok());
    }

    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.001] {
        assert_eq!(
            validate_metrics(bad, 10.0, 2.0, 0.0, "CTLineGetTypographicBounds"),
            Err(Error::Framework("CTLineGetTypographicBounds"))
        );
        assert_eq!(
            validate_metrics(10.0, bad, 2.0, 0.0, "CTLineGetTypographicBounds"),
            Err(Error::Framework("CTLineGetTypographicBounds"))
        );
        assert_eq!(
            validate_metrics(10.0, 10.0, bad, 0.0, "CTLineGetTypographicBounds"),
            Err(Error::Framework("CTLineGetTypographicBounds"))
        );
        assert_eq!(
            validate_metrics(10.0, 10.0, 2.0, bad, "CTLineGetTypographicBounds"),
            Err(Error::Framework("CTLineGetTypographicBounds"))
        );
    }
    let zero_norm = validate_metrics(-0.0, -0.0, -0.0, -0.0, "CTLineGetTypographicBounds").unwrap();
    assert!(zero_norm.width.is_sign_positive());
    assert!(zero_norm.ascent.is_sign_positive());
    assert!(zero_norm.descent.is_sign_positive());
    assert!(zero_norm.leading.is_sign_positive());

    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            validate_offset(bad),
            Err(Error::Framework("CTLineGetOffsetForStringIndex"))
        );
    }
    assert!(validate_offset(-0.0).unwrap().is_sign_positive());

    assert_eq!(parse_hit_index(CF_NOT_FOUND, 5), Ok(None));
    assert_eq!(parse_hit_index(0, 5), Ok(Some(0)));
    assert_eq!(parse_hit_index(5, 5), Ok(Some(5)));
    assert_eq!(
        parse_hit_index(-2, 5),
        Err(Error::Framework("CTLineGetStringIndexForPosition"))
    );
    assert_eq!(
        parse_hit_index(CFIndex::MIN, 5),
        Err(Error::Framework("CTLineGetStringIndexForPosition"))
    );
    assert_eq!(
        parse_hit_index(6, 5),
        Err(Error::Framework("CTLineGetStringIndexForPosition"))
    );
}

#[test]
fn line_byte_limit_64kib_accepts_exact_and_rejects_over_before_cf_call() {
    assert_eq!(MAX_LINE_BYTES, 65_536);
    let font = Font::new(Face::System, 13.0).unwrap();

    let over_ascii = "a".repeat(MAX_LINE_BYTES + 1);
    let calls = Cell::new(0usize);
    assert_eq!(
        create_line_with(&over_ascii, |_, _| {
            calls.set(calls.get() + 1);
            Ok(())
        }),
        Err(Error::Limit("line bytes"))
    );
    assert_eq!(calls.get(), 0);
    assert_eq!(
        Line::new(&font, &over_ascii).err(),
        Some(Error::Limit("line bytes"))
    );

    let exact_ascii = "aaaaaaa ".repeat(MAX_LINE_BYTES / 8);
    assert_eq!(exact_ascii.len(), MAX_LINE_BYTES);
    assert_eq!(
        create_line_with(&exact_ascii, |_, layout| {
            calls.set(calls.get() + 1);
            Ok(layout.utf16_len)
        }),
        Ok(MAX_LINE_BYTES)
    );
    assert_eq!(calls.get(), 1);
    assert!(matches!(
        Line::new(&font, &exact_ascii),
        Ok(_)
            | Err(Error::Framework(
                "CTTypesetterCreateWithAttributedStringAndOptions"
            ))
    ));

    let mut exact_hangul = "가나다 ".repeat(MAX_LINE_BYTES / 10);
    exact_hangul.push_str("가나");
    assert_eq!(exact_hangul.len(), MAX_LINE_BYTES);
    assert!(matches!(
        Line::new(&font, &exact_hangul),
        Ok(_)
            | Err(Error::Framework(
                "CTTypesetterCreateWithAttributedStringAndOptions"
            ))
    ));
    exact_hangul.push('b');
    assert_eq!(
        Line::new(&font, &exact_hangul).err(),
        Some(Error::Limit("line bytes"))
    );

    let long_hangul = "가나다라 ".repeat(600);
    let line_hangul = Line::new(&font, &long_hangul).unwrap();
    assert!(line_hangul.metrics().unwrap().width > 0.0);

    let mut long_non_bmp = "aaaaaaa ".repeat(511);
    long_non_bmp.push_str("aaaa\u{1F600}");
    assert_eq!(long_non_bmp.len(), 4096);
    let line_non_bmp = Line::new(&font, &long_non_bmp).unwrap();
    let expected_u16 = 4094;
    assert_eq!(line_non_bmp.utf16_len, expected_u16);
    assert_eq!(
        line_non_bmp.offset(expected_u16 - 1),
        Err(Error::Invalid("utf16 offset"))
    );
    assert!(line_non_bmp.offset(expected_u16).unwrap() > 0.0);
    assert_eq!(
        line_non_bmp.offset(expected_u16 + 1),
        Err(Error::Invalid("utf16 offset"))
    );
}

#[test]
fn consecutive_lines_have_independent_baselines_and_upright_orientation() {
    let font = Font::new(Face::System, 22.0).unwrap();
    let first_line = Line::new(&font, "WWWWWW 한글 첫째").unwrap();
    let second_line = Line::new(&font, "TTT 둘째").unwrap();

    let mut combined = Bitmap::new(260, 200, 1).unwrap();
    {
        let mut canvas = combined.canvas();
        canvas
            .fill(rect(0.0, 0.0, 260.0, 200.0), 0.0, WHITE)
            .unwrap();
        canvas
            .text(&first_line, Point { x: 16.0, y: 44.0 }, ANYWHERE, RED)
            .unwrap();
        canvas
            .text(&second_line, Point { x: 48.0, y: 108.0 }, ANYWHERE, BLUE)
            .unwrap();
    }

    let mut only_second = Bitmap::new(260, 200, 1).unwrap();
    {
        let mut canvas = only_second.canvas();
        canvas
            .fill(rect(0.0, 0.0, 260.0, 200.0), 0.0, WHITE)
            .unwrap();
        canvas
            .text(&second_line, Point { x: 48.0, y: 108.0 }, ANYWHERE, BLUE)
            .unwrap();
    }

    for y in 74..136 {
        for x in 0..260 {
            assert_eq!(
                combined.pixel(x, y),
                only_second.pixel(x, y),
                "second line pixel mismatch at ({x}, {y})"
            );
        }
    }

    let mut red_ink = 0usize;
    for y in 16..52 {
        for x in 14..180 {
            let [b, _, r, _] = combined.pixel(x, y).unwrap();
            if r > b.saturating_add(40) {
                red_ink += 1;
            }
        }
    }
    assert!(red_ink > 50, "first line red ink={red_ink}");

    assert_eq!(count_non_white(&combined, 0, 46, 74, 136), 0);
    let mut blue_ink = 0usize;
    for y in 80..114 {
        for x in 48..155 {
            let [b, _, r, _] = combined.pixel(x, y).unwrap();
            if b > r.saturating_add(40) {
                blue_ink += 1;
            }
        }
    }
    assert!(blue_ink > 40, "second line blue ink={blue_ink}");
    assert_eq!(count_non_white(&only_second, 0, 260, 120, 160), 0);

    let mut reused = Bitmap::new(260, 200, 1).unwrap();
    {
        let mut canvas = reused.canvas();
        canvas
            .fill(rect(0.0, 0.0, 260.0, 200.0), 0.0, WHITE)
            .unwrap();
        canvas
            .text(&second_line, Point { x: 16.0, y: 44.0 }, ANYWHERE, RED)
            .unwrap();
        canvas
            .text(&second_line, Point { x: 48.0, y: 108.0 }, ANYWHERE, BLUE)
            .unwrap();
    }
    for y in 74..136 {
        for x in 0..260 {
            assert_eq!(reused.pixel(x, y), only_second.pixel(x, y));
        }
    }
    let mut reused_red = 0usize;
    for y in 16..52 {
        for x in 48..155 {
            let [b, _, r, _] = reused.pixel(x, y).unwrap();
            if r > b.saturating_add(40) {
                reused_red += 1;
            }
        }
    }
    assert!(reused_red > 40, "reused line red ink={reused_red}");

    let t_line = Line::new(&font, "TTTT").unwrap();
    let mut upright = Bitmap::new(200, 200, 1).unwrap();
    {
        let mut canvas = upright.canvas();
        canvas
            .fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, WHITE)
            .unwrap();
        canvas
            .text(&t_line, Point { x: 20.0, y: 60.0 }, ANYWHERE, BLACK)
            .unwrap();
    }
    let top_bar = count_non_white(&upright, 16, 120, 42, 48);
    let stem = count_non_white(&upright, 16, 120, 52, 58);
    assert!(top_bar > stem * 2, "top_bar={top_bar} stem={stem}");
    assert_eq!(count_non_white(&upright, 16, 120, 64, 90), 0);

    let emoji_line = Line::new(&font, "한글 \u{1F600}").unwrap();
    let mut clipped = Bitmap::new(260, 200, 1).unwrap();
    {
        let mut canvas = clipped.canvas();
        canvas
            .fill(rect(0.0, 0.0, 260.0, 200.0), 0.0, WHITE)
            .unwrap();
        canvas.push_clip(rect(10.0, 10.0, 180.0, 50.0)).unwrap();
        canvas
            .text(&first_line, Point { x: 16.0, y: 44.0 }, ANYWHERE, RED)
            .unwrap();
        canvas.pop_clip().unwrap();
        canvas
            .text(&second_line, Point { x: 48.0, y: 108.0 }, ANYWHERE, BLUE)
            .unwrap();
        canvas
            .text(&emoji_line, Point { x: 16.0, y: 160.0 }, ANYWHERE, BLACK)
            .unwrap();
        canvas
            .fill(rect(200.0, 160.0, 12.0, 12.0), 0.0, GREEN)
            .unwrap();
    }
    for y in 74..136 {
        for x in 0..260 {
            assert_eq!(clipped.pixel(x, y), only_second.pixel(x, y));
        }
    }
    assert_eq!(count_non_white(&clipped, 195, 255, 10, 60), 0);
    assert_eq!(clipped.pixel(205, 165), Some(bgra(GREEN)));

    let mut retina = Bitmap::new(200, 200, 2).unwrap();
    {
        let mut canvas = retina.canvas();
        canvas
            .fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, WHITE)
            .unwrap();
        canvas
            .text(&t_line, Point { x: 20.0, y: 60.0 }, ANYWHERE, BLACK)
            .unwrap();
    }
    assert!(count_non_white(&retina, 36, 200, 80, 120) > 200);
    assert_eq!(count_non_white(&retina, 36, 200, 130, 180), 0);
}

#[test]
fn canvas_text_rejects_non_finite_origin_without_modifying_bitmap() {
    let font = Font::new(Face::System, 16.0).unwrap();
    let line = Line::new(&font, "합성 글").unwrap();

    let mut bitmap = Bitmap::new(200, 200, 1).unwrap();
    {
        let mut canvas = bitmap.canvas();
        canvas
            .fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, WHITE)
            .unwrap();
    }
    let baseline = bitmap.pixels().to_vec();

    {
        let mut canvas = bitmap.canvas();
        for bad in [
            Point {
                x: f64::NAN,
                y: 40.0,
            },
            Point {
                x: f64::INFINITY,
                y: 40.0,
            },
            Point {
                x: f64::NEG_INFINITY,
                y: 40.0,
            },
            Point {
                x: 20.0,
                y: f64::NAN,
            },
            Point {
                x: 20.0,
                y: f64::INFINITY,
            },
            Point {
                x: 20.0,
                y: f64::NEG_INFINITY,
            },
        ] {
            assert_eq!(
                canvas.text(&line, bad, ANYWHERE, BLACK),
                Err(Error::Invalid("point"))
            );
        }
    }
    assert_eq!(bitmap.pixels(), baseline.as_slice());

    let mut neg_zero = Bitmap::new(200, 200, 1).unwrap();
    {
        let mut canvas = neg_zero.canvas();
        canvas
            .fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, WHITE)
            .unwrap();
        canvas
            .text(&line, Point { x: -0.0, y: 40.0 }, ANYWHERE, BLACK)
            .unwrap();
    }
    let mut pos_zero = Bitmap::new(200, 200, 1).unwrap();
    {
        let mut canvas = pos_zero.canvas();
        canvas
            .fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, WHITE)
            .unwrap();
        canvas
            .text(&line, Point { x: 0.0, y: 40.0 }, ANYWHERE, BLACK)
            .unwrap();
    }
    assert_eq!(neg_zero.pixels(), pos_zero.pixels());
}

#[test]
fn slanted_matches_system_metrics_and_width_with_distinct_bitmap() {
    for pt in [13.0, 22.0] {
        let system = Font::new(Face::System, pt).unwrap();
        let slanted = Font::new(Face::Slanted, pt).unwrap();
        assert_eq!(slanted.metrics().unwrap(), system.metrics().unwrap());
        let sample = "Hello 한글 HHH";
        let sys_line = Line::new(&system, sample).unwrap();
        let slant_line = Line::new(&slanted, sample).unwrap();
        assert_eq!(slant_line.metrics().unwrap(), sys_line.metrics().unwrap());
    }

    let system = Font::new(Face::System, 22.0).unwrap();
    let slanted = Font::new(Face::Slanted, 22.0).unwrap();
    let sample = "Hello 한글 HHH";
    let sys_line = Line::new(&system, sample).unwrap();
    let slant_line = Line::new(&slanted, sample).unwrap();

    let render = |line: &Line| {
        let mut bitmap = Bitmap::new(260, 200, 1).unwrap();
        {
            let mut canvas = bitmap.canvas();
            canvas
                .fill(rect(0.0, 0.0, 260.0, 200.0), 0.0, WHITE)
                .unwrap();
            canvas
                .text(line, Point { x: 20.0, y: 60.0 }, ANYWHERE, BLACK)
                .unwrap();
        }
        bitmap.pixels().to_vec()
    };
    assert_ne!(render(&sys_line), render(&slant_line));
}

#[test]
fn slanted_letters_lean_to_the_right_as_they_are_drawn() {
    let middle = |face: Face, sample: &str, rows: std::ops::Range<usize>| {
        let line = Line::new(&Font::new(face, 60.0).unwrap(), sample).unwrap();
        let mut bitmap = Bitmap::new(260, 200, 1).unwrap();
        {
            let mut canvas = bitmap.canvas();
            canvas
                .fill(rect(0.0, 0.0, 260.0, 200.0), 0.0, WHITE)
                .unwrap();
            canvas
                .text(&line, Point { x: 40.0, y: 80.0 }, ANYWHERE, BLACK)
                .unwrap();
        }
        let (mut sum, mut mass) = (0.0, 0.0);
        for y in rows {
            for x in 0..260 {
                let [_, g, ..] = bitmap.pixel(x, y).unwrap();
                let ink = 255.0 - f64::from(g);
                sum += ink * x as f64;
                mass += ink;
            }
        }
        assert!(mass > 0.0, "{sample}");
        sum / mass
    };
    for sample in ["l", "ㅣ"] {
        let lean = |face| middle(face, sample, 42..52) - middle(face, sample, 66..76);
        assert!(lean(Face::System).abs() < 1.0, "{sample}");
        let slanted = lean(Face::Slanted);
        assert!((3.5..6.5).contains(&slanted), "{sample} {slanted}");
    }
}
