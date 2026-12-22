use super::*;
use crate::apple::{
    Point, Rect, Rgba, Size,
    cf::{CfRef, CfStringTag},
};
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    rc::Rc,
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

const SYNTHETIC_GIF89A: &[u8] = &[
    b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, 0, 0, 0, 255, 255, 255, b',', 0, 0,
    0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 0x01, 0, b';',
];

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

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeArrayCallBacks: u8;
    fn CFDataCreate(alloc: CfRaw, bytes: *const u8, length: CFIndex) -> CfRaw;
    fn CFArrayCreate(
        alloc: CfRaw,
        values: *const CfRaw,
        num_values: CFIndex,
        callbacks: CfRaw,
    ) -> CfRaw;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGImageGetWidth(image: CfNonNull) -> usize;
    fn CGImageGetHeight(image: CfNonNull) -> usize;
    fn CGContextDrawImage(context: CfNonNull, rect: Rect, image: CfNonNull);
}

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    fn CGImageSourceSetAllowableTypes(allowable_types: CfNonNull) -> OsStatus;
    fn CGImageSourceCreateWithData(data: CfNonNull, options: CfRaw) -> CfRaw;
    fn CGImageSourceGetType(source: CfNonNull) -> CfRaw;
    fn CGImageSourceGetCount(source: CfNonNull) -> usize;
    fn CGImageSourceCreateImageAtIndex(source: CfNonNull, index: usize, options: CfRaw) -> CfRaw;
}

enum CfDataTag {}
impl CfType for CfDataTag {}

enum CfArrayTag {}
impl CfType for CfArrayTag {}

enum CgImageSourceTag {}
impl CfType for CgImageSourceTag {}

struct AllowableGate(OnceLock<std::result::Result<(), &'static str>>);

impl AllowableGate {
    const fn new() -> Self {
        Self(OnceLock::new())
    }

    fn ensure(&self, init: impl FnOnce() -> std::result::Result<(), &'static str>) -> Result<()> {
        match *self.0.get_or_init(init) {
            Ok(()) => Ok(()),
            Err(call) => Err(Error::Framework(call)),
        }
    }
}

fn check_allowable_status(status: OsStatus) -> std::result::Result<(), &'static str> {
    if status == 0 {
        Ok(())
    } else {
        Err("CGImageSourceSetAllowableTypes")
    }
}

fn set_allowable_png_type() -> std::result::Result<(), &'static str> {
    let uti = CfString::new("public.png").map_err(|_| "CFStringCreateWithBytes")?;
    let values = [uti.as_ptr().as_ptr().cast_const()];
    let callbacks = ptr::addr_of!(kCFTypeArrayCallBacks).cast::<c_void>();
    let raw_array = unsafe { CFArrayCreate(ptr::null(), values.as_ptr(), 1, callbacks) };
    let array = unsafe { Cf::<CfArrayTag>::from_create(raw_array, "CFArrayCreate") }
        .map_err(|_| "CFArrayCreate")?;
    ALLOWABLE_CALLS.fetch_add(1, Ordering::Relaxed);
    let status = unsafe { CGImageSourceSetAllowableTypes(array.as_ptr()) };
    check_allowable_status(status)
}

static ALLOWABLE_PNG: AllowableGate = AllowableGate::new();
static ALLOWABLE_CALLS: AtomicUsize = AtomicUsize::new(0);

fn ensure_allowable_png() -> Result<()> {
    ALLOWABLE_PNG.ensure(set_allowable_png_type)
}

fn decode_with_gate<T>(
    gate: &AllowableGate,
    init: impl FnOnce() -> std::result::Result<(), &'static str>,
    decode: impl FnOnce() -> Result<T>,
) -> Result<T> {
    gate.ensure(init)?;
    decode()
}

fn decode_png(bytes: &[u8]) -> Result<Bitmap> {
    decode_with_gate(&ALLOWABLE_PNG, set_allowable_png_type, || {
        decode_png_bytes(bytes)
    })
}

fn decode_png_bytes(bytes: &[u8]) -> Result<Bitmap> {
    let len = CFIndex::try_from(bytes.len()).map_err(|_| Error::Limit("cf data"))?;
    let ptr = if bytes.is_empty() {
        &0u8
    } else {
        bytes.as_ptr()
    };
    let raw_data = unsafe { CFDataCreate(ptr::null(), ptr, len) };
    let data = unsafe { Cf::<CfDataTag>::from_create(raw_data, "CFDataCreate") }?;
    let raw_src = unsafe { CGImageSourceCreateWithData(data.as_ptr(), ptr::null()) };
    let src =
        unsafe { Cf::<CgImageSourceTag>::from_create(raw_src, "CGImageSourceCreateWithData") }?;
    let raw_type = unsafe { CGImageSourceGetType(src.as_ptr()) };
    let uti = unsafe { CfRef::<CfStringTag>::from_get(raw_type, "CGImageSourceGetType") }?;
    if uti.to_utf8(64)? != "public.png" {
        return Err(Error::Invalid("image type"));
    }
    let count = unsafe { CGImageSourceGetCount(src.as_ptr()) };
    if count != 1 {
        return Err(Error::Framework("CGImageSourceGetCount"));
    }
    let raw_img = unsafe { CGImageSourceCreateImageAtIndex(src.as_ptr(), 0, ptr::null()) };
    let img = unsafe { Cf::<CgImageTag>::from_create(raw_img, "CGImageSourceCreateImageAtIndex") }?;
    let width = unsafe { CGImageGetWidth(img.as_ptr()) };
    let height = unsafe { CGImageGetHeight(img.as_ptr()) };
    let w_u32 = u32::try_from(width).map_err(|_| Error::Limit("bitmap size"))?;
    let h_u32 = u32::try_from(height).map_err(|_| Error::Limit("bitmap size"))?;
    let bitmap = Bitmap::new(w_u32, h_u32, 1)?;
    let rect = Rect {
        origin: Point { x: 0.0, y: 0.0 },
        size: Size {
            width: width as f64,
            height: height as f64,
        },
    };
    unsafe { CGContextDrawImage(bitmap.context(), rect, img.as_ptr()) };
    Ok(bitmap)
}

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

fn parse_png_chunks(bytes: &[u8]) -> (u32, u32) {
    assert!(bytes.len() >= 8 + 25 + 12);
    assert_eq!(&bytes[..8], PNG_SIGNATURE);
    let mut pos = 8usize;
    let mut chunks = Vec::new();
    let mut ihdr = None;
    while pos < bytes.len() {
        assert!(pos + 12 <= bytes.len());
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        let kind: [u8; 4] = bytes[pos + 4..pos + 8].try_into().unwrap();
        let data_start = pos + 8;
        let data_end = data_start.checked_add(len).unwrap();
        let next = data_end.checked_add(4).unwrap();
        assert!(next <= bytes.len());
        if kind == *b"IHDR" {
            assert_eq!(len, 13);
            let w = u32::from_be_bytes(bytes[data_start..data_start + 4].try_into().unwrap());
            let h = u32::from_be_bytes(bytes[data_start + 4..data_start + 8].try_into().unwrap());
            assert_eq!(bytes[data_start + 8], 8);
            ihdr = Some((w, h));
        }
        chunks.push(kind);
        pos = next;
    }
    assert_eq!(pos, bytes.len());
    assert_eq!(chunks.first(), Some(b"IHDR"));
    assert_eq!(chunks.last(), Some(b"IEND"));
    assert!(chunks.contains(b"IDAT"));
    for forbidden in [b"pHYs", b"tIME", b"tEXt", b"iTXt", b"zTXt"] {
        assert!(
            !chunks.contains(forbidden),
            "unexpected metadata chunk {:?}",
            std::str::from_utf8(forbidden)
        );
    }
    ihdr.unwrap()
}

#[test]
fn png_round_trip_signature_dimensions_and_top_bottom_colors() {
    let mut odd = Bitmap::new(201, 200, 1).unwrap();
    {
        let mut canvas = odd.canvas();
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

    let png = odd.png().unwrap();
    let (ihdr_w, ihdr_h) = parse_png_chunks(&png);
    assert_eq!((ihdr_w, ihdr_h), (201, 200));

    let decoded = decode_png(&png).unwrap();
    assert_eq!(decoded.px_size(), (201, 200));
    assert_eq!(decoded.pixel(0, 0), Some(bgra(GREEN)));
    assert_eq!(decoded.pixel(200, 0), Some(bgra(YELLOW)));
    assert_eq!(decoded.pixel(0, 199), Some(bgra(YELLOW)));
    assert_eq!(decoded.pixel(200, 199), Some(bgra(GREEN)));
    assert_eq!(decoded.pixel(1, 0), Some(bgra(RED)));
    assert_eq!(decoded.pixel(100, 1), Some(bgra(RED)));
    assert_eq!(decoded.pixel(200, 99), Some(bgra(RED)));
    assert_eq!(decoded.pixel(0, 100), Some(bgra(BLUE)));
    assert_eq!(decoded.pixel(100, 150), Some(bgra(BLUE)));
    assert_eq!(decoded.pixel(199, 199), Some(bgra(BLUE)));
    assert_ne!(decoded.pixel(100, 10), decoded.pixel(100, 180));

    {
        let mut canvas = odd.canvas();
        canvas
            .fill(rect(0.0, 0.0, 201.0, 200.0), 0.0, GREEN)
            .unwrap();
    }
    let after = odd.png().unwrap();
    let decoded_before = decode_png(&png).unwrap();
    assert_eq!(decoded_before.pixel(100, 10), Some(bgra(RED)));
    assert_eq!(decoded_before.pixel(100, 180), Some(bgra(BLUE)));
    let decoded_after = decode_png(&after).unwrap();
    assert_eq!(decoded_after.pixel(100, 10), Some(bgra(GREEN)));
    assert_eq!(decoded_after.pixel(100, 180), Some(bgra(GREEN)));

    let mut retina = Bitmap::new(200, 201, 2).unwrap();
    {
        let mut canvas = retina.canvas();
        canvas
            .fill(rect(0.0, 0.0, 200.0, 100.0), 0.0, BLUE)
            .unwrap();
        canvas
            .fill(rect(0.0, 100.0, 200.0, 101.0), 0.0, YELLOW)
            .unwrap();
        canvas.fill(rect(10.0, 5.0, 1.0, 1.0), 0.0, RED).unwrap();
    }
    let retina_png = retina.png().unwrap();
    let (rw, rh) = parse_png_chunks(&retina_png);
    assert_eq!((rw, rh), (400, 402));
    let decoded_retina = decode_png(&retina_png).unwrap();
    assert_eq!(decoded_retina.px_size(), (400, 402));
    assert_eq!(decoded_retina.pixel(20, 10), Some(bgra(RED)));
    assert_eq!(decoded_retina.pixel(21, 11), Some(bgra(RED)));
    assert_eq!(decoded_retina.pixel(19, 10), Some(bgra(BLUE)));
    assert_eq!(decoded_retina.pixel(200, 50), Some(bgra(BLUE)));
    assert_eq!(decoded_retina.pixel(200, 350), Some(bgra(YELLOW)));
    assert_eq!(ALLOWABLE_CALLS.load(Ordering::Relaxed), 1);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FailAt {
    None,
    CreateData,
    CreateImage,
    CreateUti,
    CreateDestination,
    FinalizeFalse,
    EmptyLength,
    NegativeLength,
    NullBytePtr,
}

struct TrackedHandle {
    name: &'static str,
    dropped: Rc<RefCell<Vec<&'static str>>>,
}

impl Drop for TrackedHandle {
    fn drop(&mut self) {
        self.dropped.borrow_mut().push(self.name);
    }
}

struct FakePng {
    fail: FailAt,
    dropped: Rc<RefCell<Vec<&'static str>>>,
    add_calls: usize,
    finalize_calls: usize,
    len_calls: usize,
    ptr_calls: usize,
    copy_calls: usize,
    payload: Vec<u8>,
}

impl FakePng {
    fn new(fail: FailAt, payload: Vec<u8>) -> Self {
        Self {
            fail,
            dropped: Rc::new(RefCell::new(Vec::new())),
            add_calls: 0,
            finalize_calls: 0,
            len_calls: 0,
            ptr_calls: 0,
            copy_calls: 0,
            payload,
        }
    }

    fn handle(&self, name: &'static str) -> TrackedHandle {
        TrackedHandle {
            name,
            dropped: Rc::clone(&self.dropped),
        }
    }
}

impl PngOps for FakePng {
    type Data = TrackedHandle;
    type Image = TrackedHandle;
    type Uti = TrackedHandle;
    type Dest = TrackedHandle;

    fn create_data(&mut self) -> Result<Self::Data> {
        if self.fail == FailAt::CreateData {
            return Err(Error::Framework("CFDataCreateMutable"));
        }
        Ok(self.handle("data"))
    }

    fn create_image(&mut self) -> Result<Self::Image> {
        if self.fail == FailAt::CreateImage {
            return Err(Error::Framework("CGBitmapContextCreateImage"));
        }
        Ok(self.handle("image"))
    }

    fn create_uti(&mut self) -> Result<Self::Uti> {
        if self.fail == FailAt::CreateUti {
            return Err(Error::Framework("CFStringCreateWithBytes"));
        }
        Ok(self.handle("uti"))
    }

    fn create_destination(&mut self, _data: &Self::Data, _uti: &Self::Uti) -> Result<Self::Dest> {
        if self.fail == FailAt::CreateDestination {
            return Err(Error::Framework("CGImageDestinationCreateWithData"));
        }
        Ok(self.handle("dst"))
    }

    fn add_image(&mut self, _dst: &Self::Dest, _image: &Self::Image) {
        self.add_calls += 1;
    }

    fn finalize(&mut self, _dst: &Self::Dest) -> bool {
        self.finalize_calls += 1;
        self.fail != FailAt::FinalizeFalse
    }

    fn data_length(&mut self, _data: &Self::Data) -> CFIndex {
        self.len_calls += 1;
        match self.fail {
            FailAt::EmptyLength => 0,
            FailAt::NegativeLength => -1,
            _ => CFIndex::try_from(self.payload.len()).unwrap(),
        }
    }

    fn data_ptr(&mut self, _data: &Self::Data) -> *const u8 {
        self.ptr_calls += 1;
        if self.fail == FailAt::NullBytePtr {
            ptr::null()
        } else {
            self.payload.as_ptr()
        }
    }

    unsafe fn copy_bytes(&mut self, _data: &Self::Data, ptr: NonNull<u8>, len: usize) -> Vec<u8> {
        self.copy_calls += 1;
        assert_eq!(ptr.as_ptr().cast_const(), self.payload.as_ptr());
        self.payload[..len].to_vec()
    }
}

#[test]
fn injected_creation_finalize_and_empty_failures_return_framework_and_release_in_reverse() {
    struct Case<'a> {
        fail: FailAt,
        expected: Result<Vec<u8>>,
        released: &'a [&'a str],
        add: usize,
        finalize: usize,
        len: usize,
        ptr: usize,
        copy: usize,
    }

    let sample = PNG_SIGNATURE.to_vec();
    let cases = [
        Case {
            fail: FailAt::CreateData,
            expected: Err(Error::Framework("CFDataCreateMutable")),
            released: &[],
            add: 0,
            finalize: 0,
            len: 0,
            ptr: 0,
            copy: 0,
        },
        Case {
            fail: FailAt::CreateImage,
            expected: Err(Error::Framework("CGBitmapContextCreateImage")),
            released: &["data"],
            add: 0,
            finalize: 0,
            len: 0,
            ptr: 0,
            copy: 0,
        },
        Case {
            fail: FailAt::CreateUti,
            expected: Err(Error::Framework("CFStringCreateWithBytes")),
            released: &["image", "data"],
            add: 0,
            finalize: 0,
            len: 0,
            ptr: 0,
            copy: 0,
        },
        Case {
            fail: FailAt::CreateDestination,
            expected: Err(Error::Framework("CGImageDestinationCreateWithData")),
            released: &["uti", "image", "data"],
            add: 0,
            finalize: 0,
            len: 0,
            ptr: 0,
            copy: 0,
        },
        Case {
            fail: FailAt::FinalizeFalse,
            expected: Err(Error::Framework("CGImageDestinationFinalize")),
            released: &["dst", "uti", "image", "data"],
            add: 1,
            finalize: 1,
            len: 0,
            ptr: 0,
            copy: 0,
        },
        Case {
            fail: FailAt::EmptyLength,
            expected: Err(Error::Framework("CFDataGetLength")),
            released: &["dst", "uti", "image", "data"],
            add: 1,
            finalize: 1,
            len: 1,
            ptr: 0,
            copy: 0,
        },
        Case {
            fail: FailAt::NegativeLength,
            expected: Err(Error::Framework("CFDataGetLength")),
            released: &["dst", "uti", "image", "data"],
            add: 1,
            finalize: 1,
            len: 1,
            ptr: 0,
            copy: 0,
        },
        Case {
            fail: FailAt::NullBytePtr,
            expected: Err(Error::Framework("CFDataGetBytePtr")),
            released: &["dst", "uti", "image", "data"],
            add: 1,
            finalize: 1,
            len: 1,
            ptr: 1,
            copy: 0,
        },
        Case {
            fail: FailAt::None,
            expected: Ok(sample.clone()),
            released: &["dst", "uti", "image", "data"],
            add: 1,
            finalize: 1,
            len: 1,
            ptr: 1,
            copy: 1,
        },
    ];

    for case in cases {
        let mut ops = FakePng::new(case.fail, sample.clone());
        let actual = encode_png_with(&mut ops);
        assert_eq!(actual, case.expected);
        assert_eq!(ops.dropped.borrow().as_slice(), case.released);
        assert_eq!(ops.add_calls, case.add);
        assert_eq!(ops.finalize_calls, case.finalize);
        assert_eq!(ops.len_calls, case.len);
        assert_eq!(ops.ptr_calls, case.ptr);
        assert_eq!(ops.copy_calls, case.copy);
    }

    assert_eq!(
        validate_data_length(0),
        Err(Error::Framework("CFDataGetLength"))
    );
    assert_eq!(
        validate_data_length(-1),
        Err(Error::Framework("CFDataGetLength"))
    );
    assert_eq!(
        validate_data_length(CFIndex::MIN),
        Err(Error::Framework("CFDataGetLength"))
    );
    assert_eq!(validate_data_length(1), Ok(1));
    assert_eq!(validate_data_length(CFIndex::MAX), Ok(isize::MAX as usize));

    assert_eq!(
        validate_data_ptr(ptr::null()),
        Err(Error::Framework("CFDataGetBytePtr"))
    );
    let byte = 0x89u8;
    let valid_ptr = validate_data_ptr(&raw const byte).unwrap();
    assert_eq!(valid_ptr.as_ptr().cast_const(), &raw const byte);
    assert_eq!(
        Error::Framework("CGImageDestinationFinalize").to_string(),
        "framework call failed in CGImageDestinationFinalize"
    );
}

#[test]
fn allowable_types_called_once_and_caches_failure_blocking_decode() {
    assert_eq!(check_allowable_status(0), Ok(()));
    assert_eq!(
        check_allowable_status(-50),
        Err("CGImageSourceSetAllowableTypes")
    );
    assert_eq!(
        check_allowable_status(-1),
        Err("CGImageSourceSetAllowableTypes")
    );
    assert_eq!(
        check_allowable_status(1),
        Err("CGImageSourceSetAllowableTypes")
    );

    let failed_gate = AllowableGate::new();
    let init_calls = Cell::new(0usize);
    let decode_calls = Cell::new(0usize);
    for _ in 0..3 {
        let res = decode_with_gate(
            &failed_gate,
            || {
                init_calls.set(init_calls.get() + 1);
                check_allowable_status(-50)
            },
            || {
                decode_calls.set(decode_calls.get() + 1);
                Ok(42usize)
            },
        );
        assert_eq!(res, Err(Error::Framework("CGImageSourceSetAllowableTypes")));
    }
    assert_eq!(init_calls.get(), 1);
    assert_eq!(decode_calls.get(), 0);

    let ok_gate = AllowableGate::new();
    let ok_init_calls = Cell::new(0usize);
    let ok_decode_calls = Cell::new(0usize);
    for i in 0..3 {
        let res = decode_with_gate(
            &ok_gate,
            || {
                ok_init_calls.set(ok_init_calls.get() + 1);
                check_allowable_status(0)
            },
            || {
                ok_decode_calls.set(ok_decode_calls.get() + 1);
                Ok(i)
            },
        );
        assert_eq!(res, Ok(i));
    }
    assert_eq!(ok_init_calls.get(), 1);
    assert_eq!(ok_decode_calls.get(), 3);

    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                assert_eq!(ensure_allowable_png(), Ok(()));
            });
        }
    });
    assert_eq!(ALLOWABLE_CALLS.load(Ordering::Relaxed), 1);
}

#[test]
fn non_png_and_corrupt_inputs_rejected_while_valid_png_accepted() {
    assert_eq!(
        decode_png(SYNTHETIC_GIF89A).err(),
        Some(Error::Framework("CGImageSourceGetType"))
    );
    assert!(decode_png(&[]).is_err());
    assert!(decode_png(b"\x89PNG").is_err());
    assert!(decode_png(b"\x89PNG\r\n\x1a\nnot-a-valid-chunk").is_err());

    let mut bitmap = Bitmap::new(200, 200, 1).unwrap();
    bitmap
        .canvas()
        .fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, BLUE)
        .unwrap();
    let png = bitmap.png().unwrap();
    let decoded = decode_png(&png).unwrap();
    assert_eq!(decoded.px_size(), (200, 200));
    assert_eq!(decoded.pixel(100, 100), Some(bgra(BLUE)));
    assert_eq!(ALLOWABLE_CALLS.load(Ordering::Relaxed), 1);
}

#[test]
fn unsupported_destination_returns_framework() {
    let bitmap = Bitmap::new(200, 200, 1).unwrap();
    let mut ops = SystemPng { bitmap: &bitmap };
    let data = ops.create_data().unwrap();
    let uti = CfString::new("org.example.unsupported").unwrap();
    assert_eq!(
        ops.create_destination(&data, &uti).err(),
        Some(Error::Framework("CGImageDestinationCreateWithData"))
    );
}
