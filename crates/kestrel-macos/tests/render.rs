use kestrel_macos::{
    CoreMeasure, Error, MAX_CACHE_BYTES, MAX_CACHE_LINES, MAX_PNG_PIXELS, MAX_PNG_SIDE,
    MIN_PNG_SIDE, Renderer,
};
use kestrel_sys::apple::Bitmap;
use kestrel_ui::{
    Builder, Command, Error as UiError, Face, Fixed, Font, Measure, Point, Rect, Rgba, Size,
};

const BG: Rgba = Rgba::rgb(245, 245, 245);
const INK: Rgba = Rgba::rgb(11, 11, 11);
const ACCENT: Rgba = Rgba::rgb(15, 74, 150);

fn sample_list(w: f64, h: f64) -> kestrel_ui::Result<kestrel_ui::DisplayList> {
    let mut b = Builder::new(Size::new(w, h)?)?;
    b.push(Command::Fill {
        rect: Rect::new(0.0, 0.0, w, h)?,
        radius: 0.0,
        color: BG,
    })?;
    b.push(Command::Line {
        from: Point::new(16.0, 44.0)?,
        to: Point::new(w - 16.0, 44.0)?,
        width: 1.0,
        color: ACCENT,
    })?;
    b.push(Command::Text {
        origin: Point::new(16.0, 72.0)?,
        font: Font::new(Face::System, 14.0)?,
        color: INK,
        text: "Kestrel 합성 화면".to_owned(),
    })?;
    b.finish()
}

#[test]
fn public_api_constants_and_error_display_omit_external_text() {
    assert_eq!(MIN_PNG_SIDE, 200);
    assert_eq!(MAX_PNG_SIDE, 4096);
    assert_eq!(MAX_PNG_PIXELS, 40_000_000);
    assert_eq!(MAX_CACHE_LINES, 512);
    assert_eq!(MAX_CACHE_BYTES, 4_194_304);

    let err_invalid = Error::Invalid("scale");
    assert_eq!(err_invalid.to_string(), "invalid scale");
    let err_limit = Error::Limit("png pixels");
    assert_eq!(err_limit.to_string(), "png pixels limit exceeded");
    let err_clip = Error::Clipboard("read");
    assert_eq!(err_clip.to_string(), "clipboard read failed");
    let err_ui = Error::from(UiError::Measure("line"));
    assert_eq!(err_ui.to_string(), "measure line failed");
}

#[test]
fn public_renderer_draw_and_png_agree_and_reject_invalid_inputs() {
    let mut renderer = Renderer::new().unwrap();
    let list = sample_list(320.0, 240.0).unwrap();

    let mut bitmap = Bitmap::new(320, 240, 2).unwrap();
    {
        let mut canvas = bitmap.canvas();
        renderer
            .draw(&mut canvas, &list, 2.0, list.size().rect())
            .unwrap();
    }
    let via_draw = bitmap.png().unwrap();
    let via_png = renderer.png(&list, 2).unwrap();
    assert_eq!(via_draw, via_png);

    let bad_size = sample_list(199.0, 200.0).unwrap();
    assert_eq!(renderer.png(&bad_size, 1), Err(Error::Invalid("png size")));
    assert_eq!(renderer.png(&list, 0), Err(Error::Invalid("scale")));
    assert_eq!(renderer.png(&list, 3), Err(Error::Invalid("scale")));

    let mut canvas_bm = Bitmap::new(320, 240, 1).unwrap();
    let mut canvas = canvas_bm.canvas();
    assert_eq!(
        renderer.draw(&mut canvas, &list, 0.0, list.size().rect()),
        Err(Error::Invalid("scale"))
    );
    assert_eq!(
        renderer.draw(&mut canvas, &list, f64::NAN, list.size().rect()),
        Err(Error::Invalid("scale"))
    );
}

#[test]
fn public_core_measure_and_fixed_satisfy_measure_trait_contract() {
    let core = CoreMeasure::new().unwrap();
    let fixed = Fixed;
    let font = Font::new(Face::Mono, 13.0).unwrap();
    let text = "한글 A e\u{0301} \u{1F600}";

    let measurers: [&dyn Measure; 2] = [&core, &fixed];
    for m in measurers {
        let empty = m.metrics(font, "").unwrap();
        let filled = m.metrics(font, text).unwrap();
        assert_eq!(empty.width, 0.0);
        assert!(filled.width > 0.0);
        assert_eq!(
            empty.ascent + empty.descent + empty.leading,
            filled.ascent + filled.descent + filled.leading
        );
        assert_eq!(m.x(font, text, 0), Ok(0.0));
        assert!(m.x(font, text, text.len()).unwrap() > 0.0);
        assert_eq!(m.x(font, text, 1), Err(UiError::Invalid("text offset")));
        assert_eq!(m.hit(font, "", 0.0), Ok(0));
        assert_eq!(m.hit(font, text, -5.0), Ok(0));
        assert_eq!(m.hit(font, text, filled.width + 20.0), Ok(text.len()));
    }
}
