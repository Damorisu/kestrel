use super::{
    Bitmap, CFIndex,
    cf::{Cf, CfNonNull, CfRaw, CfString, CfType},
};
use crate::{Error, Result};
use std::ptr::{self, NonNull};

#[cfg(test)]
pub(super) type OsStatus = i32;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataCreateMutable(alloc: CfRaw, capacity: CFIndex) -> CfRaw;
    fn CFDataGetLength(data: CfNonNull) -> CFIndex;
    fn CFDataGetBytePtr(data: CfNonNull) -> *const u8;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGBitmapContextCreateImage(context: CfNonNull) -> CfRaw;
    fn CGImageRelease(image: CfNonNull);
}

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    fn CGImageDestinationCreateWithData(
        data: CfNonNull,
        uti: CfNonNull,
        count: usize,
        options: CfRaw,
    ) -> CfRaw;
    fn CGImageDestinationAddImage(dst: CfNonNull, image: CfNonNull, properties: CfRaw);
    fn CGImageDestinationFinalize(dst: CfNonNull) -> bool;
}

enum CfMutableDataTag {}
impl CfType for CfMutableDataTag {}

pub(super) enum CgImageTag {}
impl CfType for CgImageTag {
    unsafe fn release(ptr: CfNonNull) {
        unsafe { CGImageRelease(ptr) }
    }
}

enum CgImageDestinationTag {}
impl CfType for CgImageDestinationTag {}

trait PngOps {
    type Data;
    type Image;
    type Uti;
    type Dest;

    fn create_data(&mut self) -> Result<Self::Data>;
    fn create_image(&mut self) -> Result<Self::Image>;
    fn create_uti(&mut self) -> Result<Self::Uti>;
    fn create_destination(&mut self, data: &Self::Data, uti: &Self::Uti) -> Result<Self::Dest>;
    fn add_image(&mut self, dst: &Self::Dest, image: &Self::Image);
    fn finalize(&mut self, dst: &Self::Dest) -> bool;
    fn data_length(&mut self, data: &Self::Data) -> CFIndex;
    fn data_ptr(&mut self, data: &Self::Data) -> *const u8;
    unsafe fn copy_bytes(&mut self, data: &Self::Data, ptr: NonNull<u8>, len: usize) -> Vec<u8>;
}

struct SystemPng<'a> {
    bitmap: &'a Bitmap,
}

impl PngOps for SystemPng<'_> {
    type Data = Cf<CfMutableDataTag>;
    type Image = Cf<CgImageTag>;
    type Uti = CfString;
    type Dest = Cf<CgImageDestinationTag>;

    fn create_data(&mut self) -> Result<Self::Data> {
        let raw = unsafe { CFDataCreateMutable(ptr::null(), 0) };
        unsafe { Cf::from_create(raw, "CFDataCreateMutable") }
    }

    fn create_image(&mut self) -> Result<Self::Image> {
        let raw = unsafe { CGBitmapContextCreateImage(self.bitmap.context()) };
        unsafe { Cf::from_create(raw, "CGBitmapContextCreateImage") }
    }

    fn create_uti(&mut self) -> Result<Self::Uti> {
        CfString::new("public.png")
    }

    fn create_destination(&mut self, data: &Self::Data, uti: &Self::Uti) -> Result<Self::Dest> {
        let raw = unsafe {
            CGImageDestinationCreateWithData(data.as_ptr(), uti.as_ptr(), 1, ptr::null())
        };
        unsafe { Cf::from_create(raw, "CGImageDestinationCreateWithData") }
    }

    fn add_image(&mut self, dst: &Self::Dest, image: &Self::Image) {
        unsafe { CGImageDestinationAddImage(dst.as_ptr(), image.as_ptr(), ptr::null()) };
    }

    fn finalize(&mut self, dst: &Self::Dest) -> bool {
        unsafe { CGImageDestinationFinalize(dst.as_ptr()) }
    }

    fn data_length(&mut self, data: &Self::Data) -> CFIndex {
        unsafe { CFDataGetLength(data.as_ptr()) }
    }

    fn data_ptr(&mut self, data: &Self::Data) -> *const u8 {
        unsafe { CFDataGetBytePtr(data.as_ptr()) }
    }

    unsafe fn copy_bytes(&mut self, _data: &Self::Data, ptr: NonNull<u8>, len: usize) -> Vec<u8> {
        let bytes = unsafe { std::slice::from_raw_parts(ptr.as_ptr(), len) };
        bytes.to_vec()
    }
}

impl Bitmap {
    pub fn png(&self) -> Result<Vec<u8>> {
        let mut ops = SystemPng { bitmap: self };
        encode_png_with(&mut ops)
    }
}

fn encode_png_with<O: PngOps>(ops: &mut O) -> Result<Vec<u8>> {
    let data = ops.create_data()?;
    let image = ops.create_image()?;
    let uti = ops.create_uti()?;
    let dst = ops.create_destination(&data, &uti)?;
    ops.add_image(&dst, &image);
    if !ops.finalize(&dst) {
        return Err(Error::Framework("CGImageDestinationFinalize"));
    }
    let byte_len = validate_data_length(ops.data_length(&data))?;
    let non_null = validate_data_ptr(ops.data_ptr(&data))?;
    Ok(unsafe { ops.copy_bytes(&data, non_null, byte_len) })
}

fn validate_data_length(len: CFIndex) -> Result<usize> {
    match usize::try_from(len) {
        Ok(n) if n > 0 => Ok(n),
        _ => Err(Error::Framework("CFDataGetLength")),
    }
}

fn validate_data_ptr(ptr: *const u8) -> Result<NonNull<u8>> {
    NonNull::new(ptr.cast_mut()).ok_or(Error::Framework("CFDataGetBytePtr"))
}

#[cfg(test)]
mod tests;
