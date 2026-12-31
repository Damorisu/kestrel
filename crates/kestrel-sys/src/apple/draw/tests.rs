use super::*;
use std::cell::Cell;

const WHITE: Rgba = Rgba {
    r: 255,
    g: 255,
    b: 255,
    a: 255,
};
const RED: Rgba = Rgba {
    r: 220,
    g: 40,
    b: 20,
    a: 255,
};
const GREEN: Rgba = Rgba {
    r: 20,
    g: 200,
    b: 60,
    a: 255,
};
const BLUE: Rgba = Rgba {
    r: 30,
    g: 120,
    b: 230,
    a: 255,
};
const YELLOW: Rgba = Rgba {
    r: 240,
    g: 210,
    b: 10,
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

#[test]
fn odd_width_row_distinguishes_top_and_bottom_colors() {
    let mut bitmap = Bitmap::new(201, 200, 1).unwrap();
    assert_eq!(bitmap.px_size(), (201, 200));
    assert!(bitmap.bytes_per_row() > 201 * BYTES_PER_PIXEL);
    assert_eq!(bitmap.pixels().len(), bitmap.bytes_per_row() * 200);

    {
        let mut canvas = bitmap.canvas();
        canvas.fill(rect(0.0, 0.0, 201.0, 100.0), 0.0, RED).unwrap();
        canvas
            .fill(rect(0.0, 100.0, 201.0, 100.0), 0.0, BLUE)
            .unwrap();
        canvas.fill(rect(0.0, 0.0, 1.0, 1.0), 0.0, GREEN).unwrap();
        canvas
            .fill(rect(200.0, 0.0, 1.0, 1.0), 0.0, YELLOW)
            .unwrap();
        canvas
            .fill(rect(0.0, 199.0, 1.0, 1.0), 0.0, YELLOW)
            .unwrap();
        canvas
            .fill(rect(200.0, 199.0, 1.0, 1.0), 0.0, GREEN)
            .unwrap();
    }

    assert_eq!(bitmap.pixel(0, 0), Some(bgra(GREEN)));
    assert_eq!(bitmap.pixel(200, 0), Some(bgra(YELLOW)));
    assert_eq!(bitmap.pixel(0, 199), Some(bgra(YELLOW)));
    assert_eq!(bitmap.pixel(200, 199), Some(bgra(GREEN)));
    assert_eq!(bitmap.pixel(1, 0), Some(bgra(RED)));
    assert_eq!(bitmap.pixel(100, 1), Some(bgra(RED)));
    assert_eq!(bitmap.pixel(200, 1), Some(bgra(RED)));
    assert_eq!(bitmap.pixel(200, 99), Some(bgra(RED)));
    assert_eq!(bitmap.pixel(0, 100), Some(bgra(BLUE)));
    assert_eq!(bitmap.pixel(100, 150), Some(bgra(BLUE)));
    assert_eq!(bitmap.pixel(200, 100), Some(bgra(BLUE)));
    assert_eq!(bitmap.pixel(199, 199), Some(bgra(BLUE)));
    assert_eq!(bitmap.pixel(201, 0), None);
    assert_eq!(bitmap.pixel(0, 200), None);
}

#[test]
fn scale_two_maps_one_pt_fill_to_two_by_two_pixels() {
    let mut hi = Bitmap::new(200, 200, 2).unwrap();
    assert_eq!(hi.px_size(), (400, 400));
    {
        let mut canvas = hi.canvas();
        canvas
            .fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, WHITE)
            .unwrap();
        canvas.fill(rect(10.0, 5.0, 1.0, 1.0), 0.0, RED).unwrap();
        canvas
            .line(
                Point { x: 10.0, y: 20.5 },
                Point { x: 30.0, y: 20.5 },
                1.0,
                BLUE,
            )
            .unwrap();
        canvas
            .line(
                Point { x: 10.0, y: 30.25 },
                Point { x: 30.0, y: 30.25 },
                0.5,
                GREEN,
            )
            .unwrap();
    }

    for y in 9..=12 {
        for x in 19..=22 {
            let expected = if (20..=21).contains(&x) && (10..=11).contains(&y) {
                bgra(RED)
            } else {
                bgra(WHITE)
            };
            assert_eq!(hi.pixel(x, y), Some(expected), "({x}, {y})");
        }
    }

    assert_eq!(hi.pixel(30, 39), Some(bgra(WHITE)));
    assert_eq!(hi.pixel(30, 40), Some(bgra(BLUE)));
    assert_eq!(hi.pixel(30, 41), Some(bgra(BLUE)));
    assert_eq!(hi.pixel(30, 42), Some(bgra(WHITE)));

    assert_eq!(hi.pixel(30, 59), Some(bgra(WHITE)));
    assert_eq!(hi.pixel(30, 60), Some(bgra(GREEN)));
    assert_eq!(hi.pixel(30, 61), Some(bgra(WHITE)));

    let mut lo = Bitmap::new(200, 200, 1).unwrap();
    assert_eq!(lo.px_size(), (200, 200));
    {
        let mut canvas = lo.canvas();
        canvas
            .fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, WHITE)
            .unwrap();
        canvas.fill(rect(10.0, 5.0, 1.0, 1.0), 0.0, RED).unwrap();
    }
    for y in 4..=6 {
        for x in 9..=11 {
            let expected = if x == 10 && y == 5 {
                bgra(RED)
            } else {
                bgra(WHITE)
            };
            assert_eq!(lo.pixel(x, y), Some(expected), "1x ({x}, {y})");
        }
    }
}

#[test]
fn oversized_and_negative_radius_clamped_and_non_finite_rejected() {
    let render = |box_rect: Rect, radius: f64| {
        let mut bitmap = Bitmap::new(200, 200, 1).unwrap();
        {
            let mut canvas = bitmap.canvas();
            canvas
                .fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, WHITE)
                .unwrap();
            canvas.fill(box_rect, radius, RED).unwrap();
        }
        bitmap
    };

    let wide = rect(20.0, 20.0, 100.0, 40.0);
    assert_eq!(clamp_radius(wide, 19.5), Ok(19.5));
    assert_eq!(clamp_radius(wide, 20.5), Ok(20.0));
    assert_eq!(clamp_radius(wide, -1.0), Ok(0.0));
    let exact_wide = render(wide, 20.0);
    assert_eq!(exact_wide.pixel(20, 20), Some(bgra(WHITE)));
    assert_eq!(exact_wide.pixel(70, 40), Some(bgra(RED)));
    for oversized in [20.5, 25.0, 100.0, 1e9, f64::MAX] {
        let clamped = render(wide, oversized);
        assert_eq!(clamped.pixels(), exact_wide.pixels(), "wide r={oversized}");
    }

    let tall = rect(20.0, 20.0, 40.0, 100.0);
    let exact_tall = render(tall, 20.0);
    assert_eq!(exact_tall.pixel(20, 20), Some(bgra(WHITE)));
    assert_eq!(exact_tall.pixel(40, 70), Some(bgra(RED)));
    let clamped_tall = render(tall, 60.0);
    assert_eq!(clamped_tall.pixels(), exact_tall.pixels());

    let sharp = render(wide, 0.0);
    assert_eq!(sharp.pixel(20, 20), Some(bgra(RED)));
    assert_ne!(sharp.pixels(), exact_wide.pixels());
    for negative in [-0.0, -0.5, -5.0, -1e9] {
        let clamped = render(wide, negative);
        assert_eq!(clamped.pixels(), sharp.pixels(), "neg r={negative}");
    }

    let mut subnormal = Bitmap::new(200, 200, 1).unwrap();
    {
        let mut canvas = subnormal.canvas();
        canvas.fill(rect(10.0, 10.0, 100.0, 0.3), 1.0, RED).unwrap();
        canvas
            .fill(rect(10.0, 20.0, f64::from_bits(3), 10.0), 1.0, RED)
            .unwrap();
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(canvas.fill(wide, bad, RED), Err(Error::Invalid("radius")));
        }
    }
}

#[test]
fn clip_restore_empty_stack_rejection_and_depth_65_bounds() {
    let mut bitmap = Bitmap::new(200, 200, 1).unwrap();
    {
        let mut canvas = bitmap.canvas();
        assert_eq!(canvas.pop_clip(), Err(Error::Invalid("empty clip stack")));
        canvas
            .fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, WHITE)
            .unwrap();
        canvas.push_clip(rect(10.0, 10.0, 40.0, 40.0)).unwrap();
        canvas.fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, RED).unwrap();

        canvas.push_clip(rect(30.0, 30.0, 40.0, 40.0)).unwrap();
        canvas
            .fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, GREEN)
            .unwrap();

        canvas.pop_clip().unwrap();
        canvas.fill(rect(15.0, 15.0, 5.0, 5.0), 0.0, BLUE).unwrap();
        canvas
            .fill(rect(55.0, 55.0, 5.0, 5.0), 0.0, YELLOW)
            .unwrap();

        canvas.pop_clip().unwrap();
        assert_eq!(canvas.pop_clip(), Err(Error::Invalid("empty clip stack")));
        canvas
            .fill(rect(55.0, 55.0, 5.0, 5.0), 0.0, YELLOW)
            .unwrap();
    }

    assert_eq!(bitmap.pixel(5, 5), Some(bgra(WHITE)));
    assert_eq!(bitmap.pixel(12, 12), Some(bgra(RED)));
    assert_eq!(bitmap.pixel(17, 17), Some(bgra(BLUE)));
    assert_eq!(bitmap.pixel(40, 40), Some(bgra(GREEN)));
    assert_eq!(bitmap.pixel(57, 57), Some(bgra(YELLOW)));
    assert_eq!(bitmap.pixel(190, 190), Some(bgra(WHITE)));

    let mut zero_clip = Bitmap::new(200, 200, 1).unwrap();
    {
        let mut canvas = zero_clip.canvas();
        canvas
            .fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, WHITE)
            .unwrap();
        for empty in [
            rect(10.0, 10.0, 0.0, 50.0),
            rect(10.0, 10.0, 50.0, 0.0),
            rect(0.0, 0.0, 0.0, 0.0),
        ] {
            canvas.push_clip(empty).unwrap();
            canvas.fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, RED).unwrap();
            canvas
                .line(
                    Point { x: 0.0, y: 20.5 },
                    Point { x: 100.0, y: 20.5 },
                    4.0,
                    BLUE,
                )
                .unwrap();
            canvas.pop_clip().unwrap();
        }
        canvas.push_clip(rect(0.0, 0.0, 50.0, 50.0)).unwrap();
        canvas.push_clip(rect(10.0, 10.0, 0.0, 20.0)).unwrap();
        canvas.push_clip(rect(0.0, 0.0, 200.0, 200.0)).unwrap();
        canvas.fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, RED).unwrap();
        canvas.pop_clip().unwrap();
        canvas.pop_clip().unwrap();
        canvas.pop_clip().unwrap();
        canvas.fill(rect(5.0, 5.0, 4.0, 4.0), 0.0, GREEN).unwrap();
    }
    assert_eq!(zero_clip.pixel(20, 20), Some(bgra(WHITE)));
    assert_eq!(zero_clip.pixel(6, 6), Some(bgra(GREEN)));

    let mut deep = Bitmap::new(200, 200, 1).unwrap();
    {
        let mut canvas = deep.canvas();
        canvas
            .fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, WHITE)
            .unwrap();
        for i in 0..64 {
            let inset = f64::from(i);
            canvas
                .push_clip(rect(inset, inset, 200.0 - inset * 2.0, 200.0 - inset * 2.0))
                .unwrap();
        }
        assert_eq!(canvas.clip_depth, 64);
        canvas.push_clip(rect(64.0, 64.0, 72.0, 72.0)).unwrap();
        assert_eq!(canvas.clip_depth, 65);
        assert_eq!(
            canvas.push_clip(rect(65.0, 65.0, 70.0, 70.0)),
            Err(Error::Limit("clip depth"))
        );
        assert_eq!(canvas.clip_depth, 65);
        canvas.fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, RED).unwrap();
        for _ in 0..65 {
            canvas.pop_clip().unwrap();
        }
        assert_eq!(canvas.clip_depth, 0);
        assert_eq!(canvas.pop_clip(), Err(Error::Invalid("empty clip stack")));
        canvas.fill(rect(0.0, 0.0, 10.0, 10.0), 0.0, BLUE).unwrap();
    }
    assert_eq!(deep.pixel(5, 5), Some(bgra(BLUE)));
    assert_eq!(deep.pixel(63, 63), Some(bgra(WHITE)));
    assert_eq!(deep.pixel(64, 64), Some(bgra(RED)));
    assert_eq!(deep.pixel(135, 135), Some(bgra(RED)));
    assert_eq!(deep.pixel(136, 136), Some(bgra(WHITE)));

    let mut reuse = Bitmap::new(200, 200, 2).unwrap();
    {
        let mut first = reuse.canvas();
        first
            .fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, WHITE)
            .unwrap();
        first.push_clip(rect(10.0, 10.0, 10.0, 10.0)).unwrap();
        first.push_clip(rect(0.0, 0.0, 0.0, 0.0)).unwrap();
    }
    {
        let mut second = reuse.canvas();
        second.fill(rect(100.0, 10.0, 1.0, 1.0), 0.0, RED).unwrap();
    }
    assert_eq!(reuse.pixel(200, 20), Some(bgra(RED)));
    assert_eq!(reuse.pixel(201, 21), Some(bgra(RED)));
    assert_eq!(reuse.pixel(200, 380), Some(bgra(WHITE)));
}

#[test]
fn bitmap_limits_reject_before_creation_call() {
    let rejected = [
        (0, 200, 1, Error::Invalid("bitmap size")),
        (199, 200, 1, Error::Invalid("bitmap size")),
        (200, 0, 1, Error::Invalid("bitmap size")),
        (200, 199, 1, Error::Invalid("bitmap size")),
        (4097, 200, 1, Error::Limit("bitmap size")),
        (200, 4097, 1, Error::Limit("bitmap size")),
        (u32::MAX, 200, 1, Error::Limit("bitmap size")),
        (200, u32::MAX, 2, Error::Limit("bitmap size")),
        (200, 200, 0, Error::Invalid("bitmap scale")),
        (200, 200, 3, Error::Invalid("bitmap scale")),
        (200, 200, 255, Error::Invalid("bitmap scale")),
        (4000, 2501, 2, Error::Limit("bitmap pixels")),
        (2501, 4000, 2, Error::Limit("bitmap pixels")),
        (3163, 3162, 2, Error::Limit("bitmap pixels")),
        (4096, 4096, 2, Error::Limit("bitmap pixels")),
    ];

    for (w, h, scale, expected) in rejected {
        let calls = Cell::new(0usize);
        let res = create_bitmap_with(w, h, scale, |_| {
            calls.set(calls.get() + 1);
            Ok(())
        });
        assert_eq!(res.as_ref(), Err(&expected), "({w}, {h}, {scale})");
        assert_eq!(calls.get(), 0, "creation called for ({w}, {h}, {scale})");
        assert_eq!(Bitmap::new(w, h, scale).err().as_ref(), Some(&expected));
    }

    let accepted = [
        (200, 200, 1, 200, 200),
        (200, 200, 2, 400, 400),
        (4096, 4096, 1, 4096, 4096),
        (4000, 2500, 2, 8000, 5000),
        (2500, 4000, 2, 5000, 8000),
    ];
    for (w, h, scale, px_w, px_h) in accepted {
        let calls = Cell::new(0usize);
        let res = create_bitmap_with(w, h, scale, |spec| {
            calls.set(calls.get() + 1);
            assert_eq!((spec.px_width, spec.px_height), (px_w, px_h));
            Ok(spec)
        });
        assert!(res.is_ok(), "({w}, {h}, {scale})");
        assert_eq!(calls.get(), 1);
    }

    let min = Bitmap::new(200, 200, 1).unwrap();
    assert_eq!(min.px_size(), (200, 200));
    let max_1x = Bitmap::new(4096, 4096, 1).unwrap();
    assert_eq!(max_1x.px_size(), (4096, 4096));
    let exact_40m = Bitmap::new(4000, 2500, 2).unwrap();
    assert_eq!(exact_40m.px_size(), (8000, 5000));

    let mut dummy = 0u8;
    let non_null = (&raw mut dummy).cast::<c_void>();
    assert_eq!(
        validate_buffer(ptr::null_mut(), 800, 200, 200),
        Err(Error::Framework("CGBitmapContextGetData"))
    );
    assert_eq!(
        validate_buffer(non_null, 0, 200, 200),
        Err(Error::Framework("CGBitmapContextGetBytesPerRow"))
    );
    assert_eq!(
        validate_buffer(non_null, 799, 200, 200),
        Err(Error::Framework("CGBitmapContextGetBytesPerRow"))
    );
    assert_eq!(
        validate_buffer(non_null, usize::MAX, 200, 200),
        Err(Error::Framework("CGBitmapContextGetBytesPerRow"))
    );
    assert_eq!(
        validate_buffer(non_null, (isize::MAX as usize) / 200 + 1, 200, 200),
        Err(Error::Framework("CGBitmapContextGetBytesPerRow"))
    );
    assert_eq!(validate_buffer(non_null, 800, 200, 200), Ok(160_000));
    assert_eq!(validate_buffer(non_null, 832, 201, 200), Ok(166_400));
}

#[test]
fn invalid_draw_inputs_preserve_state_and_valid_paths_stay_isolated() {
    let mut bitmap = Bitmap::new(200, 200, 1).unwrap();
    {
        let mut canvas = bitmap.canvas();
        canvas
            .fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, WHITE)
            .unwrap();
        canvas.fill(rect(20.0, 20.0, 30.0, 30.0), 8.0, RED).unwrap();
    }
    let baseline = bitmap.pixels().to_vec();

    let bad_rects = [
        rect(f64::NAN, 0.0, 10.0, 10.0),
        rect(0.0, f64::INFINITY, 10.0, 10.0),
        rect(0.0, 0.0, f64::NEG_INFINITY, 10.0),
        rect(0.0, 0.0, 10.0, f64::NAN),
        rect(0.0, 0.0, -1.0, 10.0),
        rect(0.0, 0.0, 10.0, -0.001),
        rect(0.0, 0.0, 0.0, -1.0),
        rect(1e308, 0.0, 1e308, 10.0),
        rect(0.0, 1e308, 10.0, 1e308),
    ];

    {
        let mut canvas = bitmap.canvas();
        for bad in bad_rects {
            assert_eq!(canvas.fill(bad, 0.0, BLUE), Err(Error::Invalid("rect")));
            assert_eq!(canvas.push_clip(bad), Err(Error::Invalid("rect")));
            assert_eq!(canvas.clip_depth, 0);
        }
        assert_eq!(
            canvas.fill(rect(0.0, 0.0, 0.0, 10.0), f64::NAN, BLUE),
            Err(Error::Invalid("radius"))
        );
        for empty in [
            rect(10.0, 10.0, 0.0, 50.0),
            rect(10.0, 10.0, 50.0, 0.0),
            rect(10.0, 10.0, 0.0, 0.0),
        ] {
            assert_eq!(canvas.fill(empty, 5.0, BLUE), Ok(()));
        }
        for (from, to, width, expected) in [
            (
                Point {
                    x: f64::NAN,
                    y: 0.0,
                },
                Point { x: 10.0, y: 0.0 },
                1.0,
                Error::Invalid("point"),
            ),
            (
                Point {
                    x: 0.0,
                    y: f64::INFINITY,
                },
                Point { x: 10.0, y: 0.0 },
                1.0,
                Error::Invalid("point"),
            ),
            (
                Point { x: 0.0, y: 0.0 },
                Point {
                    x: f64::NEG_INFINITY,
                    y: 0.0,
                },
                1.0,
                Error::Invalid("point"),
            ),
            (
                Point { x: 0.0, y: 0.0 },
                Point {
                    x: 10.0,
                    y: f64::NAN,
                },
                1.0,
                Error::Invalid("point"),
            ),
            (
                Point { x: 0.0, y: 0.0 },
                Point { x: 10.0, y: 0.0 },
                0.0,
                Error::Invalid("line width"),
            ),
            (
                Point { x: 0.0, y: 0.0 },
                Point { x: 10.0, y: 0.0 },
                -0.0,
                Error::Invalid("line width"),
            ),
            (
                Point { x: 0.0, y: 0.0 },
                Point { x: 10.0, y: 0.0 },
                -2.0,
                Error::Invalid("line width"),
            ),
            (
                Point { x: 0.0, y: 0.0 },
                Point { x: 10.0, y: 0.0 },
                f64::NAN,
                Error::Invalid("line width"),
            ),
            (
                Point { x: 0.0, y: 0.0 },
                Point { x: 10.0, y: 0.0 },
                f64::INFINITY,
                Error::Invalid("line width"),
            ),
        ] {
            assert_eq!(canvas.line(from, to, width, BLUE), Err(expected));
        }
    }
    assert_eq!(bitmap.pixels(), baseline.as_slice());

    {
        let mut canvas = bitmap.canvas();
        canvas
            .fill(rect(-5.0, -5.0, 15.0, 15.0), 0.0, GREEN)
            .unwrap();
        canvas
            .fill(rect(60.0, 20.0, 30.0, 30.0), 10.0, RED)
            .unwrap();
        canvas
            .line(
                Point { x: 100.0, y: 100.5 },
                Point { x: 150.0, y: 100.5 },
                1.0,
                BLUE,
            )
            .unwrap();
        canvas
            .line(
                Point { x: 160.0, y: 160.0 },
                Point { x: 160.0, y: 160.0 },
                2.0,
                YELLOW,
            )
            .unwrap();
        canvas
            .fill(
                rect(80.0, 140.0, 20.0, 20.0),
                0.0,
                Rgba {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 128,
                },
            )
            .unwrap();
    }

    assert_eq!(bitmap.pixel(5, 5), Some(bgra(GREEN)));
    assert_eq!(bitmap.pixel(10, 10), Some(bgra(WHITE)));
    assert_eq!(bitmap.pixel(60, 20), Some(bgra(WHITE)));
    assert_eq!(bitmap.pixel(75, 35), Some(bgra(RED)));
    assert_eq!(bitmap.pixel(75, 19), Some(bgra(WHITE)));
    assert_eq!(bitmap.pixel(125, 100), Some(bgra(BLUE)));
    assert_eq!(bitmap.pixel(125, 99), Some(bgra(WHITE)));
    assert_eq!(bitmap.pixel(125, 101), Some(bgra(WHITE)));
    assert_eq!(bitmap.pixel(20, 20), Some(bgra(WHITE)));
    assert_eq!(bitmap.pixel(35, 35), Some(bgra(RED)));
    let blended = bitmap.pixel(90, 150).unwrap();
    assert_eq!(blended[3], 255);
    assert!(blended[0] > 100 && blended[0] < 160);
    assert_eq!(blended[0], blended[1]);
    assert_eq!(blended[1], blended[2]);

    let mut premul = Bitmap::new(200, 200, 1).unwrap();
    assert_eq!(premul.pixel(10, 10), Some([0, 0, 0, 0]));
    {
        let mut canvas = premul.canvas();
        canvas
            .fill(
                rect(0.0, 0.0, 20.0, 20.0),
                0.0,
                Rgba {
                    r: 200,
                    g: 100,
                    b: 50,
                    a: 128,
                },
            )
            .unwrap();
    }
    let px = premul.pixel(10, 10).unwrap();
    assert_eq!(px[3], 128);
    assert!((24..=26).contains(&px[0]), "b={}", px[0]);
    assert!((49..=51).contains(&px[1]), "g={}", px[1]);
    assert!((99..=101).contains(&px[2]), "r={}", px[2]);
}

#[test]
fn fractional_fill_antialiases_the_edge() {
    let mut bitmap = Bitmap::new(200, 200, 1).unwrap();
    bitmap
        .canvas()
        .fill(rect(1.5, 1.0, 5.0, 5.0), 0.0, WHITE)
        .unwrap();
    let [_, _, _, alpha] = bitmap.pixel(1, 2).unwrap();
    assert!((1..255).contains(&alpha));
    assert_eq!(bitmap.pixel(2, 2), Some(bgra(WHITE)));
}

#[test]
fn picture_sizes_are_checked_in_pixels() {
    let bitmap = Bitmap::picture(1, 5000, 2).unwrap();
    assert_eq!((bitmap.px_width, bitmap.px_height), (2, 10000));
    for (w, h, scale) in [
        (0, 1, 1),
        (1, 1, 0),
        (1, 1, 3),
        (5001, 1, 2),
        (1, 10001, 1),
        (4001, 10000, 1),
    ] {
        assert!(Bitmap::picture(w, h, scale).is_err());
    }
}
