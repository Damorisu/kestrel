use super::*;
use crate::apple::{AffineTransform, Bitmap, Rgba};
unsafe extern "C-unwind" {
    fn CGContextGetCTM(context: Id) -> AffineTransform;
    fn CGContextGetClipBoundingBox(context: Id) -> Rect;
}
fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        origin: Point { x, y },
        size: Size { width, height },
    }
}
#[test]
fn dirty_intersection_excludes_title_and_empty_regions() {
    let bounds = rect(0., 0., 320., 240.);
    assert_eq!(
        intersection(bounds, rect(0., -32., 320., 272.)),
        Some(bounds)
    );
    assert_eq!(
        intersection(bounds, rect(310., 230., 40., 40.)),
        Some(rect(310., 230., 10., 10.))
    );
    for dirty in [
        rect(0., -32., 320., 32.),
        rect(320., 0., 1., 1.),
        rect(f64::NAN, 0., 1., 1.),
    ] {
        assert_eq!(intersection(bounds, dirty), None)
    }
}
fn graphics(ctx: Id) -> (AffineTransform, Rect) {
    let transform = unsafe { CGContextGetCTM(ctx) };
    let clip = unsafe { CGContextGetClipBoundingBox(ctx) };
    (transform, clip)
}
#[test]
fn two_draws_restore_context_and_protect_outside_pixels() {
    let bitmap = Bitmap::new(200, 200, 1).unwrap();
    let ctx = bitmap.context();
    let before = graphics(ctx);
    let frame = rect(50., 50., 100., 100.);
    let outside = bitmap.pixel(49, 100);
    for _ in 0..2 {
        let paint = |canvas: &mut Canvas<'_>| {
            assert_eq!(graphics(ctx), (before.0, frame));
            assert!(canvas.pop_clip().is_err());
            canvas
                .fill(
                    rect(0., 0., 200., 200.),
                    0.,
                    Rgba {
                        r: 255,
                        g: 0,
                        b: 0,
                        a: 255,
                    },
                )
                .unwrap();
            for _ in 0..64 {
                canvas.push_clip(rect(90., 90., 10., 10.)).unwrap()
            }
            assert!(canvas.push_clip(frame).is_err());
        };
        unsafe { Canvas::with_context(ctx, frame, paint) };
        assert_eq!(graphics(ctx), before);
        assert_eq!(bitmap.pixel(49, 100), outside);
        assert_eq!(bitmap.pixel(100, 100), Some([0, 0, 255, 255]));
    }
}
