use kestrel_ui::{
    Builder, Command, Error, Face, Fixed, Font, Id, MAX_CLIP_DEPTH, MAX_COMMANDS, MAX_FONT_PT,
    MAX_TEXT_BYTES, MAX_TOTAL_TEXT_BYTES, MIN_FONT_PT, Measure, Metrics, Point, Rect, Result, Rgba,
    Size, visible,
};

fn system_font() -> Result<Font> {
    Font::new(Face::System, 13.0)
}

fn is_spec_hidden(ch: char) -> bool {
    let code = u32::from(ch);
    code <= 0x001F
        || (0x007F..=0x009F).contains(&code)
        || code == 0x061C
        || code == 0x200E
        || code == 0x200F
        || (0x2028..=0x202E).contains(&code)
        || (0x2066..=0x2069).contains(&code)
}

#[test]
fn geometry_adjacent_rects_hit_right_and_bottom_only() -> Result<()> {
    let left = Rect::new(0.0, 0.0, 10.0, 10.0)?;
    let right = Rect::new(10.0, 0.0, 10.0, 10.0)?;
    let bottom = Rect::new(0.0, 10.0, 10.0, 10.0)?;

    let horizontal_edge = Point::new(10.0, 5.0)?;
    assert!(!left.contains(horizontal_edge));
    assert!(right.contains(horizontal_edge));

    let vertical_edge = Point::new(5.0, 10.0)?;
    assert!(!left.contains(vertical_edge));
    assert!(bottom.contains(vertical_edge));

    assert!(left.contains(Point::new(0.0, 0.0)?));
    assert!(!left.contains(Point::new(10.0, 10.0)?));
    assert_eq!(left.intersect(right), None);
    assert_eq!(left.intersect(bottom), None);

    let zero_w = Rect::new(5.0, 5.0, 0.0, 10.0)?;
    let zero_h = Rect::new(5.0, 5.0, 10.0, 0.0)?;
    assert!(!zero_w.contains(Point::new(5.0, 7.0)?));
    assert!(!zero_h.contains(Point::new(7.0, 5.0)?));
    assert_eq!(left.intersect(zero_w), None);
    assert_eq!(left.intersect(zero_h), None);
    Ok(())
}

#[test]
fn geometry_rejects_non_finite_negative_and_overflow() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(matches!(Point::new(bad, 0.0), Err(Error::Invalid(_))));
        assert!(matches!(Point::new(0.0, bad), Err(Error::Invalid(_))));
        assert!(matches!(Size::new(bad, 1.0), Err(Error::Invalid(_))));
        assert!(matches!(Size::new(1.0, bad), Err(Error::Invalid(_))));
        assert!(matches!(
            Rect::new(bad, 0.0, 1.0, 1.0),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            Rect::new(0.0, bad, 1.0, 1.0),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            Rect::new(0.0, 0.0, bad, 1.0),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            Rect::new(0.0, 0.0, 1.0, bad),
            Err(Error::Invalid(_))
        ));
    }
    assert!(matches!(Size::new(-0.001, 1.0), Err(Error::Invalid(_))));
    assert!(matches!(Size::new(1.0, -0.001), Err(Error::Invalid(_))));
    assert!(matches!(
        Rect::new(0.0, 0.0, -1.0, 10.0),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        Rect::new(0.0, 0.0, 10.0, -1.0),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        Rect::new(f64::MAX, 0.0, f64::MAX, 1.0),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        Rect::new(0.0, f64::MAX, 1.0, f64::MAX),
        Err(Error::Invalid(_))
    ));
    let origin = Point::new(f64::MAX, 0.0).unwrap();
    let size = Size::new(f64::MAX, 1.0).unwrap();
    assert!(matches!(
        Rect::from_origin_size(origin, size),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn geometry_accepts_boundaries_and_intersects() -> Result<()> {
    let origin = Point::new(-12.5, -0.0)?;
    let size = Size::new(0.0, -0.0)?;
    let empty = Rect::from_origin_size(origin, size)?;
    assert_eq!(empty.origin(), origin);
    assert_eq!(empty.size(), size);
    assert_eq!(empty.right(), -12.5);
    assert_eq!(empty.bottom(), 0.0);

    let a = Rect::new(10.0, 20.0, 100.0, 80.0)?;
    let b = Rect::new(50.0, 40.0, 100.0, 80.0)?;
    assert_eq!(a.intersect(b), Some(Rect::new(50.0, 40.0, 60.0, 60.0)?));
    assert_eq!(b.intersect(a), Some(Rect::new(50.0, 40.0, 60.0, 60.0)?));

    let wide = Rect::new(-1.0e308, 0.0, f64::MAX, 10.0)?;
    assert_eq!(wide.intersect(wide), Some(wide));
    Ok(())
}

#[test]
fn font_size_bounds_and_faces() -> Result<()> {
    for face in [Face::System, Face::Emphasis, Face::Mono] {
        let min = Font::new(face, MIN_FONT_PT)?;
        let max = Font::new(face, MAX_FONT_PT)?;
        assert_eq!(min.face(), face);
        assert_eq!(min.pt(), 1.0);
        assert_eq!(max.pt(), 256.0);
        for bad in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            -1.0,
            0.0,
            0.999999,
            256.000001,
        ] {
            assert!(matches!(Font::new(face, bad), Err(Error::Invalid(_))));
        }
    }
    Ok(())
}

#[test]
fn fixed_measure_nfd_and_combining_accent_and_rejects_interior() -> Result<()> {
    let text = "\u{1100}\u{1161}\u{11A8}e\u{0301}";
    assert_eq!(text.len(), 12);
    let measure: &dyn Measure = &Fixed;

    for (face, pt) in [
        (Face::System, 1.0),
        (Face::Emphasis, 13.0),
        (Face::Mono, 256.0),
    ] {
        let font = Font::new(face, pt)?;
        assert_eq!(
            measure.metrics(font, text)?,
            Metrics {
                width: 16.0,
                ascent: 12.0,
                descent: 4.0,
                leading: 0.0,
            }
        );
        assert_eq!(measure.x(font, text, 0)?, 0.0);
        assert_eq!(measure.x(font, text, 9)?, 8.0);
        assert_eq!(measure.x(font, text, 12)?, 16.0);
        for interior in [1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 13] {
            assert!(
                matches!(measure.x(font, text, interior), Err(Error::Invalid(_))),
                "offset {interior}"
            );
        }
        assert_eq!(measure.hit(font, text, -5.0)?, 0);
        assert_eq!(measure.hit(font, text, 0.0)?, 0);
        assert_eq!(measure.hit(font, text, 4.0)?, 0);
        assert_eq!(measure.hit(font, text, 4.0001)?, 9);
        assert_eq!(measure.hit(font, text, 8.0)?, 9);
        assert_eq!(measure.hit(font, text, 12.0)?, 9);
        assert_eq!(measure.hit(font, text, 12.0001)?, 12);
        assert_eq!(measure.hit(font, text, 100.0)?, 12);
    }
    Ok(())
}

#[test]
fn fixed_measure_empty_zwj_flags_and_limits() -> Result<()> {
    let font = system_font()?;
    assert_eq!(
        Fixed.metrics(font, "")?,
        Metrics {
            width: 0.0,
            ascent: 12.0,
            descent: 4.0,
            leading: 0.0,
        }
    );
    assert_eq!(Fixed.x(font, "", 0)?, 0.0);
    assert!(matches!(Fixed.x(font, "", 1), Err(Error::Invalid(_))));
    for x in [-10.0, -0.0, 0.0, 10.0] {
        assert_eq!(Fixed.hit(font, "", x)?, 0);
    }
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(matches!(Fixed.hit(font, "", bad), Err(Error::Invalid(_))));
        assert!(matches!(Fixed.hit(font, "a", bad), Err(Error::Invalid(_))));
    }

    let zwj = "\u{1F469}\u{200D}\u{1F4BB}";
    let flag = "\u{1F1F0}\u{1F1F7}";
    let crlf = "\r\n";
    for cluster in [zwj, flag, crlf] {
        assert_eq!(Fixed.metrics(font, cluster)?.width, 8.0);
        assert_eq!(Fixed.x(font, cluster, 0)?, 0.0);
        assert_eq!(Fixed.x(font, cluster, cluster.len())?, 8.0);
        for offset in 1..cluster.len() {
            assert!(matches!(
                Fixed.x(font, cluster, offset),
                Err(Error::Invalid(_))
            ));
        }
    }

    let before = "a".repeat(MAX_TEXT_BYTES - 1);
    let width = before.len() as f64 * 8.0;
    assert_eq!(Fixed.metrics(font, &before)?.width, width);
    assert_eq!(Fixed.x(font, &before, before.len())?, width);
    assert_eq!(Fixed.hit(font, &before, width)?, before.len());
    let exact = "a".repeat(MAX_TEXT_BYTES);
    assert_eq!(
        Fixed.metrics(font, &exact)?.width,
        MAX_TEXT_BYTES as f64 * 8.0
    );
    assert_eq!(
        Fixed.x(font, &exact, MAX_TEXT_BYTES)?,
        MAX_TEXT_BYTES as f64 * 8.0
    );
    assert_eq!(Fixed.hit(font, &exact, 1.0e9)?, MAX_TEXT_BYTES);

    let over = "a".repeat(MAX_TEXT_BYTES + 1);
    assert!(matches!(Fixed.metrics(font, &over), Err(Error::Limit(_))));
    assert!(matches!(Fixed.x(font, &over, 0), Err(Error::Limit(_))));
    assert!(matches!(Fixed.hit(font, &over, 0.0), Err(Error::Limit(_))));
    Ok(())
}

#[test]
fn limit_clip_depth_bounds_and_stack_errors() -> Result<()> {
    assert_eq!(MAX_CLIP_DEPTH, 64);
    let size = Size::new(100.0, 100.0)?;
    let clip = Rect::new(0.0, 0.0, 100.0, 100.0)?;

    for depth in [MAX_CLIP_DEPTH - 1, MAX_CLIP_DEPTH] {
        let mut builder = Builder::new(size)?;
        for _ in 0..depth {
            builder.push(Command::PushClip(clip))?;
        }
        for _ in 0..depth {
            builder.push(Command::PopClip)?;
        }
        let list = builder.finish()?;
        assert_eq!(list.commands().len(), depth * 2);
    }

    let mut over = Builder::new(size)?;
    for _ in 0..MAX_CLIP_DEPTH {
        over.push(Command::PushClip(clip))?;
    }
    assert!(matches!(
        over.push(Command::PushClip(clip)),
        Err(Error::Limit(_))
    ));
    for _ in 0..MAX_CLIP_DEPTH {
        over.push(Command::PopClip)?;
    }
    assert!(matches!(
        over.push(Command::PopClip),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(over.finish(), Err(Error::Limit(_))));

    let mut under = Builder::new(size)?;
    assert!(matches!(
        under.push(Command::PopClip),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(under.finish(), Err(Error::Invalid(_))));

    let mut unclosed = Builder::new(size)?;
    unclosed.push(Command::PushClip(clip))?;
    assert!(matches!(unclosed.finish(), Err(Error::Invalid(_))));
    Ok(())
}

#[test]
fn limit_command_count_bounds_including_clips_and_offscreen() -> Result<()> {
    assert_eq!(MAX_COMMANDS, 100_000);
    let size = Size::new(100.0, 100.0)?;
    let offscreen_clip = Rect::new(500.0, 500.0, 10.0, 10.0)?;
    let offscreen_fill = Command::Fill {
        rect: Rect::new(600.0, 600.0, 10.0, 10.0)?,
        radius: 0.0,
        color: Rgba::rgb(0, 0, 0),
    };

    for count in [MAX_COMMANDS - 1, MAX_COMMANDS] {
        let mut builder = Builder::new(size)?;
        builder.push(Command::PushClip(offscreen_clip))?;
        for _ in 0..count - 2 {
            builder.push(offscreen_fill.clone())?;
        }
        builder.push(Command::PopClip)?;
        let list = builder.finish()?;
        assert_eq!(list.commands().len(), count);
    }

    let mut over = Builder::new(size)?;
    over.push(Command::PushClip(offscreen_clip))?;
    for _ in 0..MAX_COMMANDS - 2 {
        over.push(offscreen_fill.clone())?;
    }
    over.push(Command::PopClip)?;
    assert!(matches!(over.push(offscreen_fill), Err(Error::Limit(_))));
    assert!(matches!(over.finish(), Err(Error::Limit(_))));
    Ok(())
}

#[test]
fn limit_single_text_bytes_bounds_and_visible_expansion() -> Result<()> {
    assert_eq!(MAX_TEXT_BYTES, 65_536);
    let size = Size::new(100.0, 100.0)?;
    let origin = Point::new(0.0, 12.0)?;
    let font = system_font()?;
    let color = Rgba::rgb(0x0B, 0x0B, 0x0B);

    for len in [MAX_TEXT_BYTES - 1, MAX_TEXT_BYTES] {
        let text = "x".repeat(len);
        assert_eq!(visible(&text)?.len(), len);
        let mut builder = Builder::new(size)?;
        builder.push(Command::Text {
            origin,
            font,
            color,
            text,
        })?;
        let list = builder.finish()?;
        assert_eq!(list.commands().len(), 1);
    }

    let over_text = "x".repeat(MAX_TEXT_BYTES + 1);
    assert!(matches!(visible(&over_text), Err(Error::Limit(_))));
    let mut over = Builder::new(size)?;
    assert!(matches!(
        over.push(Command::Text {
            origin,
            font,
            color,
            text: over_text,
        }),
        Err(Error::Limit(_))
    ));
    assert!(matches!(over.finish(), Err(Error::Limit(_))));

    let before_expanded = format!("{}{}", "\0".repeat(8_191), "a".repeat(7));
    assert_eq!(visible(&before_expanded)?.len(), MAX_TEXT_BYTES - 1);

    let exact_expanded = "\0".repeat(8_192);
    assert_eq!(visible(&exact_expanded)?.len(), MAX_TEXT_BYTES);

    let over_expanded_by_one = format!("{}{}", "\0".repeat(8_191), "a".repeat(9));
    assert!(matches!(
        visible(&over_expanded_by_one),
        Err(Error::Limit(_))
    ));
    assert!(matches!(visible(&"\0".repeat(8_193)), Err(Error::Limit(_))));
    Ok(())
}

#[test]
fn limit_total_text_bytes_sixty_four_chunks_and_plus_one() -> Result<()> {
    assert_eq!(MAX_TOTAL_TEXT_BYTES, 4_194_304);
    let size = Size::new(100.0, 100.0)?;
    let origin = Point::new(5000.0, 5000.0)?;
    let font = system_font()?;
    let color = Rgba::rgb(0x0B, 0x0B, 0x0B);
    let chunk = "a".repeat(MAX_TEXT_BYTES);
    assert_eq!(MAX_TEXT_BYTES * 64, MAX_TOTAL_TEXT_BYTES);

    let mut before = Builder::new(size)?;
    for _ in 0..63 {
        before.push(Command::Text {
            origin,
            font,
            color,
            text: chunk.clone(),
        })?;
    }
    before.push(Command::Text {
        origin,
        font,
        color,
        text: "a".repeat(MAX_TEXT_BYTES - 1),
    })?;
    assert_eq!(before.finish()?.commands().len(), 64);

    let mut exact = Builder::new(size)?;
    exact.push(Command::PushClip(Rect::ZERO))?;
    for _ in 0..64 {
        exact.push(Command::Text {
            origin,
            font,
            color,
            text: chunk.clone(),
        })?;
    }
    exact.push(Command::PopClip)?;
    assert_eq!(exact.finish()?.commands().len(), 66);

    let mut over = Builder::new(size)?;
    for _ in 0..64 {
        over.push(Command::Text {
            origin,
            font,
            color,
            text: chunk.clone(),
        })?;
    }
    assert!(matches!(
        over.push(Command::Text {
            origin,
            font,
            color,
            text: "z".to_string(),
        }),
        Err(Error::Limit(_))
    ));
    over.push(Command::Text {
        origin,
        font,
        color,
        text: String::new(),
    })?;
    assert!(matches!(over.finish(), Err(Error::Limit(_))));

    let mut partial_budget = Builder::new(size)?;
    for _ in 0..63 {
        partial_budget.push(Command::Text {
            origin,
            font,
            color,
            text: chunk.clone(),
        })?;
    }
    partial_budget.push(Command::Text {
        origin,
        font,
        color,
        text: "a".repeat(MAX_TEXT_BYTES - 4),
    })?;
    assert!(matches!(
        partial_budget.push(Command::Text {
            origin,
            font,
            color,
            text: "12345".to_string(),
        }),
        Err(Error::Limit(_))
    ));
    assert!(matches!(
        partial_budget.push(Command::Text {
            origin,
            font,
            color,
            text: "\0".to_string(),
        }),
        Err(Error::Invalid(_))
    ));
    partial_budget.push(Command::Text {
        origin,
        font,
        color,
        text: "1234".to_string(),
    })?;
    assert!(matches!(partial_budget.finish(), Err(Error::Limit(_))));
    Ok(())
}

#[test]
fn command_radius_line_width_and_state_preserved_after_failure() -> Result<()> {
    let size = Size::new(100.0, 100.0)?;
    let rect = Rect::new(0.0, 0.0, 10.0, 20.0)?;
    let from = Point::new(0.0, 0.0)?;
    let to = Point::new(10.0, 10.0)?;
    let color = Rgba::rgb(1, 2, 3);

    for radius in [-0.0, 0.0, 4.999, 5.0] {
        let mut builder = Builder::new(size)?;
        builder.push(Command::Fill {
            rect,
            radius,
            color,
        })?;
        assert_eq!(builder.finish()?.commands().len(), 1);
    }
    for bad_radius in [-0.001, 5.001, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut builder = Builder::new(size)?;
        assert!(matches!(
            builder.push(Command::Fill {
                rect,
                radius: bad_radius,
                color,
            }),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(builder.finish(), Err(Error::Invalid(_))));
    }
    let zero_rect = Rect::new(0.0, 0.0, 0.0, 10.0)?;
    let mut zero_ok = Builder::new(size)?;
    zero_ok.push(Command::Fill {
        rect: zero_rect,
        radius: 0.0,
        color,
    })?;
    assert_eq!(zero_ok.finish()?.commands().len(), 1);
    let mut zero_bad = Builder::new(size)?;
    assert!(matches!(
        zero_bad.push(Command::Fill {
            rect: zero_rect,
            radius: 0.001,
            color,
        }),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(zero_bad.finish(), Err(Error::Invalid(_))));

    for width in [f64::MIN_POSITIVE, 0.5, 1.0] {
        let mut builder = Builder::new(size)?;
        builder.push(Command::Line {
            from,
            to,
            width,
            color,
        })?;
        assert_eq!(builder.finish()?.commands().len(), 1);
    }
    for bad_width in [0.0, -0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut builder = Builder::new(size)?;
        assert!(matches!(
            builder.push(Command::Line {
                from,
                to,
                width: bad_width,
                color,
            }),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(builder.finish(), Err(Error::Invalid(_))));
    }

    let mut preserved = Builder::new(size)?;
    preserved.push(Command::PushClip(rect))?;
    assert!(matches!(
        preserved.push(Command::Text {
            origin: from,
            font: system_font()?,
            color,
            text: "bad\u{202E}".to_string(),
        }),
        Err(Error::Invalid(_))
    ));
    preserved.push(Command::PopClip)?;
    assert!(matches!(
        preserved.push(Command::PopClip),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(preserved.finish(), Err(Error::Invalid(_))));
    Ok(())
}

#[test]
fn visible_and_text_exhaustive_unicode_scalars() -> Result<()> {
    let size = Size::new(100.0, 100.0)?;
    let origin = Point::new(0.0, 12.0)?;
    let font = system_font()?;
    let color = Rgba::rgb(0, 0, 0);

    let mut hidden_count = 0usize;
    let mut allowed_batch = String::new();
    for code in 0u32..=0x10_FFFF {
        let Some(ch) = char::from_u32(code) else {
            continue;
        };
        let mut buf = [0u8; 4];
        let s: &str = ch.encode_utf8(&mut buf);
        let out = visible(s)?;
        if is_spec_hidden(ch) {
            hidden_count += 1;
            assert_eq!(out, format!("<U+{code:04X}>"));
            let mut builder = Builder::new(size)?;
            assert!(matches!(
                builder.push(Command::Text {
                    origin,
                    font,
                    color,
                    text: s.to_string(),
                }),
                Err(Error::Invalid(_))
            ));
            let mut ok_builder = Builder::new(size)?;
            ok_builder.push(Command::Text {
                origin,
                font,
                color,
                text: out,
            })?;
            assert_eq!(ok_builder.finish()?.commands().len(), 1);
        } else {
            assert_eq!(out, s);
            if allowed_batch.len() + s.len() > MAX_TEXT_BYTES {
                let mut builder = Builder::new(size)?;
                builder.push(Command::Text {
                    origin,
                    font,
                    color,
                    text: std::mem::take(&mut allowed_batch),
                })?;
                assert_eq!(builder.finish()?.commands().len(), 1);
            }
            allowed_batch.push_str(s);
        }
    }
    if !allowed_batch.is_empty() {
        let mut builder = Builder::new(size)?;
        builder.push(Command::Text {
            origin,
            font,
            color,
            text: allowed_batch,
        })?;
        assert_eq!(builder.finish()?.commands().len(), 1);
    }
    assert_eq!(hidden_count, 79);

    assert_eq!(
        visible("https://example.invalid/\x07\t\r\n")?,
        "https://example.invalid/<U+0007><U+0009><U+000D><U+000A>"
    );
    Ok(())
}

#[test]
fn snapshot_matches_handwritten_expected_bytes() -> Result<()> {
    let mut builder = Builder::new(Size::new(320.0, 200.0)?)?;
    builder.push(Command::Fill {
        rect: Rect::new(-0.0, 0.0, 320.0, 200.0)?,
        radius: -0.0,
        color: Rgba::rgb(0xFF, 0xFF, 0xFF),
    })?;
    builder.push(Command::PushClip(Rect::new(10.0, 10.0, 100.0, 80.0)?))?;
    builder.push(Command::PushClip(Rect::new(50.0, 30.0, 100.0, 80.0)?))?;
    builder.push(Command::Line {
        from: Point::new(-0.0, 12.0625)?,
        to: Point::new(100.1875, 12.0625)?,
        width: 1.0,
        color: Rgba::new(0x0F, 0x4A, 0x96, 0x80),
    })?;
    builder.push(Command::Text {
        origin: Point::new(54.0, 48.0)?,
        font: Font::new(Face::Mono, 13.5)?,
        color: Rgba::rgb(0x0B, 0x0B, 0x0B),
        text: visible("a\"b\\c\u{202E}d")?,
    })?;
    builder.push(Command::PopClip)?;
    builder.push(Command::PopClip)?;

    let list = builder.finish()?;
    assert_eq!(list.size(), Size::new(320.0, 200.0)?);
    let actual = list.snapshot();
    let expected = concat!(
        "display 1 320.000 200.000\n",
        "fill 0.000 0.000 320.000 200.000 0.000 #FFFFFFFF\n",
        "clip 10.000 10.000 100.000 80.000\n",
        "clip 50.000 30.000 60.000 60.000\n",
        "line 0.000 12.062 100.188 12.062 1.000 #0F4A9680\n",
        "text 54.000 48.000 mono 13.500 #0B0B0BFF \"a\\\"b\\\\c<U+202E>d\"\n",
        "pop\n",
        "pop\n",
    );
    assert_eq!(actual.as_bytes(), expected.as_bytes());
    Ok(())
}

#[test]
fn snapshot_rounding_ties_even_negative_zero_and_disjoint_clip() -> Result<()> {
    let mut builder = Builder::new(Size::new(-0.0, 0.0)?)?;
    builder.push(Command::PushClip(Rect::new(0.0, 0.0, 10.0, 10.0)?))?;
    builder.push(Command::PushClip(Rect::new(20.0, 20.0, 10.0, 10.0)?))?;
    builder.push(Command::Line {
        from: Point::new(-0.0625, -0.1875)?,
        to: Point::new(0.3125, -0.0004)?,
        width: 0.4375,
        color: Rgba::new(0, 0, 0, 0),
    })?;
    builder.push(Command::Text {
        origin: Point::new(0.0, 0.0)?,
        font: Font::new(Face::System, 1.0)?,
        color: Rgba::rgb(0x12, 0xAB, 0xCD),
        text: String::new(),
    })?;
    builder.push(Command::Text {
        origin: Point::new(1.0, 2.0)?,
        font: Font::new(Face::Emphasis, 256.0)?,
        color: Rgba::rgb(0xFF, 0x00, 0x00),
        text: "한글".to_string(),
    })?;
    builder.push(Command::PopClip)?;
    builder.push(Command::PopClip)?;

    let expected = concat!(
        "display 1 0.000 0.000\n",
        "clip 0.000 0.000 10.000 10.000\n",
        "clip 0.000 0.000 0.000 0.000\n",
        "line -0.062 -0.188 0.312 0.000 0.438 #00000000\n",
        "text 0.000 0.000 system 1.000 #12ABCDFF \"\"\n",
        "text 1.000 2.000 emphasis 256.000 #FF0000FF \"한글\"\n",
        "pop\n",
        "pop\n",
    );
    assert_eq!(builder.finish()?.snapshot().as_bytes(), expected.as_bytes());
    Ok(())
}

#[test]
fn error_display_and_id_rgba_format() {
    use std::error::Error as _;

    for err in [
        Error::Invalid("point"),
        Error::Limit("commands"),
        Error::Measure("line"),
    ] {
        assert!(!err.to_string().is_empty());
        assert!(err.source().is_none());
    }
    assert_eq!(Id(7).0, 7);
    assert_eq!(Rgba::new(0x01, 0x23, 0xAB, 0xEF).to_string(), "#0123ABEF");
    assert_eq!(Rgba::rgb(0x00, 0xFF, 0x10).to_string(), "#00FF10FF");
}

#[test]
fn polygon_limits_clip_and_changes() -> Result<()> {
    let size = Size::new(100., 100.)?;
    let p = [
        Point::new(4., 7.)?,
        Point::new(40., 30.)?,
        Point::new(5., 25.)?,
    ];
    for n in [0, 1, 2, 3, 16, 17] {
        let mut b = Builder::new(size)?;
        let poly = Command::Polygon {
            points: p.iter().copied().cycle().take(n).collect(),
            color: Rgba::rgb(0, 0, 0),
        };
        let ok = (3..=16).contains(&n);
        assert_eq!(b.push(poly).is_ok(), ok);
        if ok {
            let list = b.finish()?;
            assert!(list.snapshot().contains("polygon #000000FF 4.000 7.000"));
            assert_eq!(
                list.changes(&Builder::new(size)?.finish()?).around(),
                Some(Rect::new(4., 7., 36., 23.)?)
            );
            assert_eq!(
                list.commands()[0].area(Rect::new(10., 0., 50., 20.)?),
                Some(Rect::new(10., 7., 30., 13.)?)
            );
        } else {
            assert!(b.finish().is_err())
        }
    }
    Ok(())
}

#[test]
fn export_uses_the_whole_list_and_rejects_overflow() -> Result<()> {
    let size = Size::new(1., 1.)?;
    let mut builder = Builder::for_export(size)?;
    let fill = Command::Fill {
        rect: size.rect(),
        radius: 0.,
        color: Rgba::new(0, 0, 0, 255),
    };
    for _ in 0..MAX_COMMANDS {
        builder.push(fill.clone())?;
        assert!(!builder.is_crowded());
    }
    assert_eq!(builder.push(fill), Err(Error::Limit("commands")));
    assert!(builder.finish().is_err());
    Ok(())
}
