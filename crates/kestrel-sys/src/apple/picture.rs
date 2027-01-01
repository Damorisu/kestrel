use super::{
    Boolean, CFIndex,
    cf::{Cf, CfDictionaryTag, CfNonNull, CfRaw, CfRef, CfString, CfStringTag, CfType, dictionary},
    code::NUMBER_INT64,
    png::CgImageTag,
};
use std::{ptr, sync::OnceLock};

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeArrayCallBacks: u8;
    static kCFBooleanTrue: CfRaw;
    fn CFArrayCreate(
        allocator: CfRaw,
        values: *const CfRaw,
        count: CFIndex,
        callbacks: CfRaw,
    ) -> CfRaw;
    fn CFDataCreate(allocator: CfRaw, bytes: *const u8, count: CFIndex) -> CfRaw;
    fn CFDictionaryGetValue(dictionary: CfNonNull, key: CfRaw) -> CfRaw;
    fn CFNumberCreate(allocator: CfRaw, kind: CFIndex, value: *const i32) -> CfRaw;
    fn CFNumberGetValue(number: CfNonNull, kind: CFIndex, value: *mut std::ffi::c_void) -> Boolean;
    safe fn CFNumberGetTypeID() -> usize;
    fn CFGetTypeID(value: CfNonNull) -> usize;
}

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCGImagePropertyPixelWidth: CfRaw;
    static kCGImagePropertyPixelHeight: CfRaw;
    static kCGImagePropertyOrientation: CfRaw;
    static kCGImageSourceThumbnailMaxPixelSize: CfRaw;
    static kCGImageSourceCreateThumbnailFromImageAlways: CfRaw;
    static kCGImageSourceCreateThumbnailWithTransform: CfRaw;
    static kCGImageSourceShouldCacheImmediately: CfRaw;
    fn CGImageSourceSetAllowableTypes(types: CfNonNull) -> i32;
    fn CGImageSourceCreateWithData(data: CfNonNull, options: CfRaw) -> CfRaw;
    fn CGImageSourceGetType(source: CfNonNull) -> CfRaw;
    fn CGImageSourceCopyPropertiesAtIndex(source: CfNonNull, index: usize, options: CfRaw)
    -> CfRaw;
    fn CGImageSourceCreateThumbnailAtIndex(
        source: CfNonNull,
        index: usize,
        options: CfNonNull,
    ) -> CfRaw;
    fn CGImageSourceGetStatusAtIndex(source: CfNonNull, index: usize) -> i32;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGImageGetBytesPerRow(image: CfNonNull) -> usize;
    fn CGImageGetHeight(image: CfNonNull) -> usize;
    fn CGImageGetWidth(image: CfNonNull) -> usize;
}

const NUMBER_INT32: CFIndex = 3;

enum Array {}
enum Data {}
enum Source {}
enum Number {}
impl CfType for Array {}
impl CfType for Data {}
impl CfType for Source {}
impl CfType for Number {}

pub struct Picture {
    pub(super) image: Cf<CgImageTag>,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
}

unsafe impl Send for Picture {}

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    Format,
    Bytes,
    Dimensions,
    Read,
}

pub(super) fn allow() -> Result<(), &'static str> {
    static GATE: OnceLock<Result<(), &'static str>> = OnceLock::new();
    *GATE.get_or_init(|| {
        let png = CfString::new("public.png").map_err(|_| "png")?;
        let jpeg = CfString::new("public.jpeg").map_err(|_| "jpeg")?;
        let values = [
            png.as_ptr().as_ptr().cast_const(),
            jpeg.as_ptr().as_ptr().cast_const(),
        ];
        let callbacks = ptr::addr_of!(kCFTypeArrayCallBacks).cast();
        let raw = unsafe { CFArrayCreate(ptr::null(), values.as_ptr(), 2, callbacks) };
        let array =
            unsafe { Cf::<Array>::from_create(raw, "CFArrayCreate") }.map_err(|_| "array")?;
        let status = unsafe { CGImageSourceSetAllowableTypes(array.as_ptr()) };
        (status == 0)
            .then_some(())
            .ok_or("CGImageSourceSetAllowableTypes")
    })
}

fn property(props: &Cf<CfDictionaryTag>, key: CfRaw) -> Option<u32> {
    let value = unsafe { CFDictionaryGetValue(props.as_ptr(), key) };
    let value = CfNonNull::new(value.cast_mut())?;
    let kind = unsafe { CFGetTypeID(value) };
    if kind != CFNumberGetTypeID() {
        return None;
    }
    let mut n = 0i64;
    let ok = unsafe { CFNumberGetValue(value, NUMBER_INT64, ptr::from_mut(&mut n).cast()) };
    (ok != 0).then_some(())?;
    u32::try_from(n).ok()
}

fn crc(data: &[u8]) -> u32 {
    let mut n = u32::MAX;
    for b in data {
        n ^= u32::from(*b);
        for _ in 0..8 {
            n = (n >> 1) ^ (0xedb88320 & (n & 1).wrapping_neg());
        }
    }
    !n
}

fn has_png_end(mut chunks: &[u8]) -> Option<()> {
    loop {
        let (len, rest) = chunks.split_first_chunk::<4>()?;
        let (body, tail) = rest.split_at_checked(u32::from_be_bytes(*len) as usize + 4)?;
        let (sum, next) = tail.split_first_chunk::<4>()?;
        if crc(body) != u32::from_be_bytes(*sum) {
            return None;
        }
        if body == b"IEND" {
            return Some(());
        }
        chunks = next;
    }
}

fn source(bytes: &[u8]) -> Result<(Cf<Source>, u32, u32), Failure> {
    use Failure::*;
    if bytes.len() > 20_000_000 {
        return Err(Bytes);
    }
    let expected = if let Some(chunks) = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n") {
        has_png_end(chunks).ok_or(Read)?;
        "public.png"
    } else if bytes.starts_with(&[255, 216, 255]) {
        if !bytes.windows(2).any(|pair| pair == [255, 217]) {
            return Err(Read);
        }
        "public.jpeg"
    } else {
        return Err(Format);
    };
    allow().map_err(|_| Read)?;
    let raw = unsafe { CFDataCreate(ptr::null(), bytes.as_ptr(), bytes.len() as isize) };
    let data = unsafe { Cf::<Data>::from_create(raw, "CFDataCreate") }.map_err(|_| Read)?;
    let raw = unsafe { CGImageSourceCreateWithData(data.as_ptr(), ptr::null()) };
    let src = unsafe { Cf::<Source>::from_create(raw, "CGImageSourceCreateWithData") }
        .map_err(|_| Read)?;
    let raw = unsafe { CGImageSourceGetType(src.as_ptr()) };
    let uti =
        unsafe { CfRef::<CfStringTag>::from_get(raw, "CGImageSourceGetType") }.map_err(|_| Read)?;
    if uti.to_utf8(64).map_err(|_| Read)? != expected {
        return Err(Format);
    }
    let raw = unsafe { CGImageSourceCopyPropertiesAtIndex(src.as_ptr(), 0, ptr::null()) };
    let props =
        unsafe { Cf::<CfDictionaryTag>::from_create(raw, "properties") }.map_err(|_| Read)?;
    let w = property(&props, unsafe { kCGImagePropertyPixelWidth }).ok_or(Read)?;
    let h = property(&props, unsafe { kCGImagePropertyPixelHeight }).ok_or(Read)?;
    if w.max(h) > 10000 {
        return Err(Dimensions);
    }
    if w.min(h) == 0 {
        return Err(Read);
    }
    let rotated = matches!(
        property(&props, unsafe { kCGImagePropertyOrientation }),
        Some(5..=8)
    );
    Ok(if rotated { (src, h, w) } else { (src, w, h) })
}

pub fn thumbnail(bytes: &[u8], width_pt: f64) -> Result<Picture, Failure> {
    use Failure::Read;
    let (src, width, height) = source(bytes)?;
    if !width_pt.is_finite() || width_pt <= 0. {
        return Err(Read);
    }
    let scale = (width_pt.clamp(1., 720.) / f64::from(width)).min(2000. / f64::from(height));
    let longest = (f64::from(width.max(height)) * scale * 2.)
        .ceil()
        .clamp(1., 4000.) as i32;
    let raw = unsafe { CFNumberCreate(ptr::null(), NUMBER_INT32, &longest) };
    let number = unsafe { Cf::<Number>::from_create(raw, "CFNumberCreate") }.map_err(|_| Read)?;
    let yes = unsafe { kCFBooleanTrue };
    let pairs = [
        (
            unsafe { kCGImageSourceThumbnailMaxPixelSize },
            number.as_ptr().as_ptr().cast_const(),
        ),
        (unsafe { kCGImageSourceCreateThumbnailFromImageAlways }, yes),
        (unsafe { kCGImageSourceCreateThumbnailWithTransform }, yes),
        (unsafe { kCGImageSourceShouldCacheImmediately }, yes),
    ];
    let options = unsafe { dictionary(pairs) }.map_err(|_| Read)?;
    let raw = unsafe { CGImageSourceCreateThumbnailAtIndex(src.as_ptr(), 0, options.as_ptr()) };
    let image = unsafe { Cf::<CgImageTag>::from_create(raw, "thumbnail") }.map_err(|_| Read)?;
    if unsafe { CGImageSourceGetStatusAtIndex(src.as_ptr(), 0) } != 0 {
        return Err(Read);
    }
    let row = unsafe { CGImageGetBytesPerRow(image.as_ptr()) };
    let h = unsafe { CGImageGetHeight(image.as_ptr()) };
    let w = unsafe { CGImageGetWidth(image.as_ptr()) };
    if w.max(h) > longest as usize {
        return Err(Read);
    }
    let bytes = row.checked_mul(h).filter(|n| *n <= 64 << 20).ok_or(Read)?;
    Ok(Picture {
        image,
        width,
        height,
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const JPEG: &[u8] = include_bytes!("png/steps.jpg");

    fn png() -> Vec<u8> {
        super::super::Bitmap::new(300, 200, 1)
            .unwrap()
            .png()
            .unwrap()
    }

    #[test]
    fn guarded_sources() {
        let mut data = png();
        for bytes in [&data[..], JPEG] {
            let p = thumbnail(bytes, 60.).unwrap();
            assert!(p.bytes > 0);
            assert!(thumbnail(&bytes[..bytes.len() - 3], 60.).is_err());
            assert!(thumbnail(&[bytes, &[7; 99]].concat(), 60.).is_ok());
        }
        for bytes in [b"GIF89a".as_slice(), b"\0\0\0\x18ftypheic", b"<svg/>"] {
            assert!(matches!(thumbnail(bytes, 60.), Err(Failure::Format)));
        }
        assert!(thumbnail(b"\x89PNG\r\n\x1a\ntrash", 60.).is_err());
        data[29] ^= 1;
        assert!(thumbnail(&data, 60.).is_err());
        let mut big = vec![0; 20_000_000];
        assert!(matches!(thumbnail(&big, 60.), Err(Failure::Format)));
        big.push(0);
        assert!(matches!(thumbnail(&big, 60.), Err(Failure::Bytes)));
    }

    #[test]
    fn dimensions_before_decode() {
        let mut bytes = png();
        for offset in [16, 20] {
            for n in [10000u32, 10001] {
                bytes[offset..offset + 4].copy_from_slice(&n.to_be_bytes());
                let sum = crc(&bytes[12..29]);
                bytes[29..33].copy_from_slice(&sum.to_be_bytes());
                if n == 10000 {
                    assert!(source(&bytes).is_ok())
                } else {
                    assert!(matches!(source(&bytes), Err(Failure::Dimensions)))
                }
            }
            bytes = png();
        }
    }

    #[test]
    fn mutated_pictures() {
        let png = png();
        let mut state = 7421u64;
        let mut next = || {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            (state >> 32) as usize
        };
        for i in 0..2000 {
            let mut bytes = match i % 3 {
                0 => png.clone(),
                1 => JPEG.to_vec(),
                _ => (0..1 + next() % 512).map(|_| next() as u8).collect(),
            };
            let at = next() % bytes.len();
            bytes[at] ^= 1 << (next() % 8);
            let _ = thumbnail(&bytes, 48.);
        }
    }
}
