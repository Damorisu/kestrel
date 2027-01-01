use super::cf::{CF_STRING_ENCODING_UTF8, CfRaw, CfStringEncoding};
use super::code::{DEBUGGABLE, DEBUGGED, DYNAMIC_INFORMATION, NUMBER_INT64, RUNTIME, VALID};
use super::draw::{
    BITMAP_INFO_BGRA8_PREMULTIPLIED, CG_IMAGE_ALPHA_PREMULTIPLIED_FIRST,
    CG_IMAGE_BYTE_ORDER_32_LITTLE, CgBitmapInfo,
};
use super::png::OsStatus;
use super::text::{
    CT_FONT_UI_FONT_EMPHASIZED_SYSTEM, CT_FONT_UI_FONT_SYSTEM, CT_FONT_UI_FONT_USER_FIXED_PITCH,
    CtFontUiFontType,
};
use super::{message::*, *};
use crate::{Error, tests::Temp};
use std::{fs, path::Path, process::Command, ptr};

const RECT: Rect = Rect {
    origin: Point { x: -1.25, y: 2.5 },
    size: Size {
        width: 33.75,
        height: 44.125,
    },
};

#[test]
fn nsvalue_round_trip() {
    with_rect(RECT, |v| {
        assert_eq!(v.rect(), RECT);
        assert!(v.super_identity().unwrap());
    })
    .unwrap();
    let range = Range16 {
        location: 1 << 40,
        length: 17,
    };
    assert_eq!(with_range(range, |v| v.range()), Ok(range));
    let last = Range16 {
        location: usize::MAX - 1,
        length: 1,
    };
    assert_eq!(with_range(last, |v| v.range()), Ok(last));
    assert_eq!(
        with_range(
            Range16 {
                location: usize::MAX,
                length: 1
            },
            |v| v.range()
        ),
        Err(Error::Invalid("range"))
    );
}

unsafe extern "C-unwind" {
    fn objc_initWeak(slot: *mut Raw, object: Id) -> Raw;
    fn objc_loadWeakRetained(slot: *mut Raw) -> Raw;
    fn objc_destroyWeak(slot: *mut Raw);
}

pub(super) struct WeakSlot(std::rc::Rc<std::cell::Cell<Raw>>);

impl WeakSlot {
    pub(super) fn new<T>(value: &Borrowed<'_, T>) -> Self {
        let slot = std::rc::Rc::new(std::cell::Cell::new(ptr::null_mut()));
        let weak = unsafe { objc_initWeak(slot.as_ptr(), value.0) };
        let guard = Self(slot);
        assert_eq!(weak, value.0.as_ptr());
        guard
    }

    pub(super) fn assert_last_owner<T>(self, owner: Owned<T>) {
        let live = unsafe { objc_loadWeakRetained(self.0.as_ptr()) };
        assert_eq!(live, owner.0.as_ptr());
        drop(Owned::<T>(Id::new(live).unwrap(), PhantomData));
        drop(owner);
        let dead = unsafe { objc_loadWeakRetained(self.0.as_ptr()) };
        assert!(dead.is_null());
    }
}

impl Drop for WeakSlot {
    fn drop(&mut self) {
        unsafe { objc_destroyWeak(self.0.as_ptr()) };
    }
}

#[test]
fn retained_across_pools_released_once() {
    let (slot, owned) =
        pool(|_| with_rect(RECT, |value| (WeakSlot::new(&value), value.retain())).unwrap());
    assert_eq!(owned.borrow().rect(), RECT);
    let other = owned.borrow().retain();
    drop(owned);
    slot.assert_last_owner(other);
}

#[test]
fn pool_borrow_cannot_escape() {
    let tmp = Temp::new("borrow");
    let compiler = Path::new(env!("CARGO")).with_file_name("rustc");
    let compile = |body: &str| {
        let source = tmp.0.join("check.rs");
        fs::write(
            &source,
            format!(
                r#"
use kestrel_sys::apple::{{Borrowed,Pool,pool}};
pub fn check(make:for<'p> fn(&'p Pool)->Borrowed<'p,()>) {{
 let mut kept=None;
 pool(|p|{{let value=make(p);kept=Some({body});}});
 drop(kept);
}}
"#
            ),
        )
        .unwrap();
        Command::new(&compiler)
            .current_dir(&tmp.0)
            .args([
                "--edition=2024",
                "--crate-type=lib",
                "--emit=metadata",
                "--error-format=json",
                "--extern",
                "kestrel_sys=libkestrel_sys.rmeta",
                "check.rs",
            ])
            .output()
            .unwrap()
    };
    let lib = Command::new(compiler.as_path())
        .current_dir(&tmp.0)
        .args([
            "--edition=2024",
            "--crate-name=kestrel_sys",
            "--crate-type=lib",
            "--emit=metadata",
        ])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs"))
        .output()
        .unwrap();
    assert!(
        lib.status.success(),
        "{}",
        String::from_utf8_lossy(&lib.stderr)
    );
    let good = compile("{let _=kestrel_sys::apple::Main::get();value.retain()}");
    assert!(
        good.status.success(),
        "{}",
        String::from_utf8_lossy(&good.stderr)
    );
    for ty in ["Pool", "kestrel_sys::apple::Main"] {
        for bound in ["Send", "Sync"] {
            let bad = compile(&format!(
                "{{ fn require<T: {bound}>() {{}} require::<{ty}>(); value.retain() }}"
            ));
            let diagnostics = String::from_utf8_lossy(&bad.stderr);
            assert!(
                !bad.status.success() && diagnostics.contains(r#""code":"E0277""#),
                "{ty} {bound} {diagnostics}"
            );
        }
    }
    let bad = compile("value");
    assert!(!bad.status.success());
    let diagnostics = String::from_utf8(bad.stderr).unwrap();
    assert!(diagnostics.contains(r#""code":"E0521""#), "{diagnostics}");
}

#[test]
fn sdk_layout_symbols_and_encodings() {
    let tmp = Temp::new("apple");
    let mut source = String::from(
        r#"
#import <Foundation/Foundation.h>
#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <ImageIO/ImageIO.h>
#import <CoreText/CoreText.h>
#import <Security/Security.h>
#import <UserNotifications/UserNotifications.h>
#import <Kernel/kern/cs_blobs.h>
#import <objc/message.h>
#import <objc/runtime.h>
#import <dlfcn.h>
#import <stddef.h>
#import <stdio.h>
#import <pthread.h>
#import <dispatch/dispatch.h>
#import <string.h>
static int check(Method method,const char *expected){
 if(!method)return 1;
 const char *actual=method_getTypeEncoding(method);
 if(!strcmp(actual,expected))return 0;
 fprintf(stderr,"%s != %s\n",actual,expected);
 return 1;
}
int main(void){
_Static_assert(_Alignof(void*)==(1<<3),"ivar alignment");
if(pthread_main_np()!=1 || dispatch_get_main_queue()!=(dispatch_queue_t)&_dispatch_main_q)return __LINE__;
void (*enqueue)(dispatch_queue_t,void*,dispatch_function_t)=dispatch_async_f;
dispatch_time_t (*dtime)(dispatch_time_t,int64_t)=dispatch_time;
void (*after)(dispatch_time_t,dispatch_queue_t,void*,dispatch_function_t)=dispatch_after_f;
_Static_assert(DISPATCH_TIME_NOW==0 && sizeof(dispatch_time_t)==8,"dispatch_time");
BOOL (*ivar)(Class,const char*,size_t,uint8_t,const char*)=class_addIvar;
BOOL (*method)(Class,SEL,IMP,const char*)=class_addMethod;
BOOL (*protocol)(Class,Protocol*)=class_addProtocol;
ptrdiff_t (*offset)(Ivar)=ivar_getOffset;
if(!enqueue || !dtime || !after || !ivar || !method || !protocol || !offset)return __LINE__;

_Static_assert(__OBJC_BOOL_IS_BOOL==1,"BOOL");
"#,
    );
    macro_rules! layout{
 ($rust:ty,$sdk:literal,$encoding:literal $(,$field:ident)*)=>{
 source.push_str(&format!(r#"
_Static_assert(sizeof({0})=={1} && _Alignof({0})=={2},"{0}");
if(strcmp(@encode({0}),"{3}"))return __LINE__;
"#,$sdk,size_of::<$rust>(),align_of::<$rust>(),$encoding));
 $(source.push_str(&format!("_Static_assert(offsetof({},{})=={},\"offset\");\n",$sdk,stringify!($field),std::mem::offset_of!($rust,$field)));)*
 }
 }
    layout!(BOOL, "BOOL", "B");
    layout!(Boolean, "Boolean", "C");
    layout!(CGFloat, "CGFloat", "d");
    layout!(NSInteger, "NSInteger", "q");
    layout!(NSUInteger, "NSUInteger", "Q");
    layout!(CFIndex, "CFIndex", "q");
    layout!(Id, "id", "@");
    layout!(Id, "SEL", ":");
    layout!(Id, "Class", "#");
    layout!(Raw, "void *", "^v");
    layout!(Point, "CGPoint", "{CGPoint=dd}", x, y);
    layout!(Size, "CGSize", "{CGSize=dd}", width, height);
    layout!(
        Rect,
        "CGRect",
        "{CGRect={CGPoint=dd}{CGSize=dd}}",
        origin,
        size
    );
    layout!(Range16, "NSRange", "{_NSRange=QQ}", location, length);
    layout!(CFRange, "CFRange", "{?=qq}", location, length);
    layout!(
        AffineTransform,
        "CGAffineTransform",
        "{CGAffineTransform=dddddd}",
        a,
        b,
        c,
        d,
        tx,
        ty
    );
    layout!(
        Super,
        "struct objc_super",
        "{objc_super=@#}",
        receiver,
        super_class
    );
    source.push_str(&format!(
        "_Static_assert(NSNotFound=={NS_NOT_FOUND} && kCFNotFound=={CF_NOT_FOUND},\"sentinels\");\n"
    ));
    source.push_str(&format!(
        "_Static_assert((NSWindowStyleMaskTitled|NSWindowStyleMaskClosable|NSWindowStyleMaskMiniaturizable|NSWindowStyleMaskResizable)=={} && NSBackingStoreBuffered=={} && NSViewLayerContentsRedrawOnSetNeedsDisplay=={},\"window\");\n",
        app::WINDOW_STYLE,
        app::BACKING_BUFFERED,
        app::REDRAW_ON_DEMAND
    ));
    layout!(CfStringEncoding, "CFStringEncoding", "I");
    layout!(u16, "UniChar", "S");
    layout!(CfRaw, "CFTypeRef", "^v");
    layout!(CfRaw, "CFAllocatorRef", "^{__CFAllocator=}");
    layout!(CfRaw, "CFStringRef", "^{__CFString=}");
    layout!(bool, "bool", "B");
    layout!(CgBitmapInfo, "CGBitmapInfo", "I");
    layout!(u32, "CGImageAlphaInfo", "I");
    layout!(u32, "CGImageByteOrderInfo", "I");
    layout!(CfRaw, "CGColorSpaceRef", "^{CGColorSpace=}");
    layout!(CfRaw, "CGContextRef", "^{CGContext=}");
    layout!(CfRaw, "CGColorRef", "^{CGColor=}");
    layout!(CfRaw, "CGPathRef", "^{CGPath=}");
    layout!(OsStatus, "OSStatus", "i");
    layout!(CfRaw, "CFDataRef", "^{__CFData=}");
    layout!(CfRaw, "CFMutableDataRef", "^{__CFData=}");
    layout!(CfRaw, "CFArrayRef", "^{__CFArray=}");
    layout!(CfRaw, "CFDictionaryRef", "^{__CFDictionary=}");
    layout!(CfRaw, "CGImageRef", "^{CGImage=}");
    layout!(CfRaw, "CGImageDestinationRef", "^{CGImageDestination=}");
    layout!(CfRaw, "CGImageSourceRef", "^{CGImageSource=}");
    layout!(CtFontUiFontType, "CTFontUIFontType", "I");
    layout!(CfRaw, "CFBooleanRef", "^{__CFBoolean=}");
    layout!(CfRaw, "CFAttributedStringRef", "^{__CFAttributedString=}");
    layout!(CfRaw, "CTFontRef", "^{__CTFont=}");
    layout!(CfRaw, "CTTypesetterRef", "^{__CTTypesetter=}");
    layout!(CfRaw, "CTLineRef", "^{__CTLine=}");
    source.push_str(&format!(
        r#"
_Static_assert(kCFStringEncodingUTF8 == {CF_STRING_ENCODING_UTF8}U, "utf8");
_Static_assert(kCGImageAlphaPremultipliedFirst == {CG_IMAGE_ALPHA_PREMULTIPLIED_FIRST}U, "alpha");
_Static_assert(kCGImageByteOrder32Little == {CG_IMAGE_BYTE_ORDER_32_LITTLE}U, "order32little");
_Static_assert((kCGImageAlphaPremultipliedFirst | kCGImageByteOrder32Little) == {BITMAP_INFO_BGRA8_PREMULTIPLIED}U, "bgra8");
_Static_assert(noErr == 0, "noErr");
_Static_assert(kSecCSDynamicInformation == {DYNAMIC_INFORMATION} && kCFNumberSInt64Type == {NUMBER_INT64}, "code information");
_Static_assert(kSecCodeStatusValid == {VALID} && kSecCodeStatusDebugged == {DEBUGGED}, "code status");
_Static_assert(kSecCodeSignatureRuntime == {RUNTIME} && CS_RUNTIME == {RUNTIME}, "code runtime");
_Static_assert(CS_GET_TASK_ALLOW == {DEBUGGABLE}, "code debuggable");
_Static_assert(kCTFontUIFontUserFixedPitch == {CT_FONT_UI_FONT_USER_FIXED_PITCH}U, "ui_fixed");
_Static_assert(kCTFontUIFontSystem == {CT_FONT_UI_FONT_SYSTEM}U, "ui_system");
_Static_assert(kCTFontUIFontEmphasizedSystem == {CT_FONT_UI_FONT_EMPHASIZED_SYSTEM}U, "ui_emphasis");
_Static_assert(sizeof(kCFTypeDictionaryKeyCallBacks) > 0 && sizeof(kCFTypeDictionaryValueCallBacks) > 0, "dict_cb");
if (kCFAllocatorDefault != NULL) return __LINE__;
if (kCGColorSpaceSRGB == NULL) return __LINE__;
const CFArrayCallBacks *f_array_cb = &kCFTypeArrayCallBacks;
if (!f_array_cb) return __LINE__;
if (kCFBooleanTrue == NULL || kCFBooleanFalse == NULL) return __LINE__;
if (kCTFontAttributeName == NULL || kCTForegroundColorFromContextAttributeName == NULL) return __LINE__;
if (kCTTypesetterOptionAllowUnboundedLayout == NULL) return __LINE__;
const CFDictionaryKeyCallBacks *kcb = &kCFTypeDictionaryKeyCallBacks;
const CFDictionaryValueCallBacks *vcb = &kCFTypeDictionaryValueCallBacks;
(void)kcb;
(void)vcb;
void (*f_release)(CFTypeRef) = CFRelease;
CFTypeRef (*f_retain)(CFTypeRef) = CFRetain;
CFIndex (*f_count)(CFTypeRef) = CFGetRetainCount;
CFStringRef (*f_create_bytes)(CFAllocatorRef, const UInt8 *, CFIndex, CFStringEncoding, Boolean) = CFStringCreateWithBytes;
CFStringRef (*f_create_chars)(CFAllocatorRef, const UniChar *, CFIndex) = CFStringCreateWithCharacters;
CFMutableStringRef (*f_mutable_copy)(CFAllocatorRef, CFIndex, CFStringRef) = CFStringCreateMutableCopy;
void (*f_normalize)(CFMutableStringRef, CFStringNormalizationForm) = CFStringNormalize;
_Static_assert(kCFStringNormalizationFormC == 2 && sizeof(CFStringNormalizationForm) == sizeof(CFIndex), "NFC");
if (!f_mutable_copy || !f_normalize) return __LINE__;
CFIndex (*f_get_len)(CFStringRef) = CFStringGetLength;
CFIndex (*f_get_bytes)(CFStringRef, CFRange, CFStringEncoding, UInt8, Boolean, UInt8 *, CFIndex, CFIndex *) = CFStringGetBytes;
CGColorSpaceRef (*f_cs_create)(CFStringRef) = CGColorSpaceCreateWithName;
void (*f_cs_release)(CGColorSpaceRef) = CGColorSpaceRelease;
CGContextRef (*f_bmp_create)(void *, size_t, size_t, size_t, size_t, CGColorSpaceRef, uint32_t) = CGBitmapContextCreate;
void *(*f_bmp_data)(CGContextRef) = CGBitmapContextGetData;
size_t (*f_bmp_bpr)(CGContextRef) = CGBitmapContextGetBytesPerRow;
void (*f_ctx_release)(CGContextRef) = CGContextRelease;
void (*f_save)(CGContextRef) = CGContextSaveGState;
void (*f_restore)(CGContextRef) = CGContextRestoreGState;
void (*f_scale)(CGContextRef, CGFloat, CGFloat) = CGContextScaleCTM;
void (*f_translate)(CGContextRef, CGFloat, CGFloat) = CGContextTranslateCTM;
void (*f_allow_aa)(CGContextRef, bool) = CGContextSetAllowsAntialiasing;
void (*f_should_aa)(CGContextRef, bool) = CGContextSetShouldAntialias;
void (*f_allow_smooth)(CGContextRef, bool) = CGContextSetAllowsFontSmoothing;
void (*f_should_smooth)(CGContextRef, bool) = CGContextSetShouldSmoothFonts;
void (*f_allow_subpos)(CGContextRef, bool) = CGContextSetAllowsFontSubpixelPositioning;
void (*f_should_subpos)(CGContextRef, bool) = CGContextSetShouldSubpixelPositionFonts;
void (*f_allow_subq)(CGContextRef, bool) = CGContextSetAllowsFontSubpixelQuantization;
void (*f_should_subq)(CGContextRef, bool) = CGContextSetShouldSubpixelQuantizeFonts;
CGColorRef (*f_color_srgb)(CGFloat, CGFloat, CGFloat, CGFloat) = CGColorCreateSRGB;
void (*f_color_release)(CGColorRef) = CGColorRelease;
CGPathRef (*f_path_round)(CGRect, CGFloat, CGFloat, const CGAffineTransform *) = CGPathCreateWithRoundedRect;
void (*f_path_release)(CGPathRef) = CGPathRelease;
void (*f_begin_path)(CGContextRef) = CGContextBeginPath;
void (*f_fill_color)(CGContextRef, CGColorRef) = CGContextSetFillColorWithColor;
void (*f_stroke_color)(CGContextRef, CGColorRef) = CGContextSetStrokeColorWithColor;
void (*f_line_width)(CGContextRef, CGFloat) = CGContextSetLineWidth;
void (*f_fill_rect)(CGContextRef, CGRect) = CGContextFillRect;
void (*f_add_path)(CGContextRef, CGPathRef) = CGContextAddPath;
void (*f_fill_path)(CGContextRef) = CGContextFillPath;
void (*f_move_to)(CGContextRef, CGFloat, CGFloat) = CGContextMoveToPoint;
void (*f_line_to)(CGContextRef, CGFloat, CGFloat) = CGContextAddLineToPoint;
void (*f_stroke_path)(CGContextRef) = CGContextStrokePath;
void (*f_clip_rect)(CGContextRef, CGRect) = CGContextClipToRect;
CFDataRef (*f_data_create)(CFAllocatorRef, const UInt8 *, CFIndex) = CFDataCreate;
CFMutableDataRef (*f_data_mut)(CFAllocatorRef, CFIndex) = CFDataCreateMutable;
CFIndex (*f_data_len)(CFDataRef) = CFDataGetLength;
const UInt8 *(*f_data_ptr)(CFDataRef) = CFDataGetBytePtr;
CFArrayRef (*f_array_create)(CFAllocatorRef, const void **, CFIndex, const CFArrayCallBacks *) = CFArrayCreate;
CGImageRef (*f_bmp_image)(CGContextRef) = CGBitmapContextCreateImage;
void (*f_img_release)(CGImageRef) = CGImageRelease;
size_t (*f_img_w)(CGImageRef) = CGImageGetWidth;
size_t (*f_img_h)(CGImageRef) = CGImageGetHeight;
void (*f_draw_img)(CGContextRef, CGRect, CGImageRef) = CGContextDrawImage;
CGImageDestinationRef (*f_dst_create)(CFMutableDataRef, CFStringRef, size_t, CFDictionaryRef) = CGImageDestinationCreateWithData;
void (*f_dst_add)(CGImageDestinationRef, CGImageRef, CFDictionaryRef) = CGImageDestinationAddImage;
bool (*f_dst_fin)(CGImageDestinationRef) = CGImageDestinationFinalize;
OSStatus (*f_src_allow)(CFArrayRef) = CGImageSourceSetAllowableTypes;
CGImageSourceRef (*f_src_create)(CFDataRef, CFDictionaryRef) = CGImageSourceCreateWithData;
CFStringRef (*f_src_type)(CGImageSourceRef) = CGImageSourceGetType;
size_t (*f_src_count)(CGImageSourceRef) = CGImageSourceGetCount;
CGImageRef (*f_src_img)(CGImageSourceRef, size_t, CFDictionaryRef) = CGImageSourceCreateImageAtIndex;
CFDictionaryRef (*f_dict_create)(CFAllocatorRef, const void **, const void **, CFIndex, const CFDictionaryKeyCallBacks *, const CFDictionaryValueCallBacks *) = CFDictionaryCreate;
const void *(*f_dict_get)(CFDictionaryRef, const void *) = CFDictionaryGetValue;
void (*f_data_copy)(CFDataRef, CFRange, UInt8 *) = CFDataGetBytes;
Boolean (*f_number_get)(CFNumberRef, CFNumberType, void *) = CFNumberGetValue;
CFTypeID (*f_type_of)(CFTypeRef) = CFGetTypeID;
CFTypeID (*f_data_type)(void) = CFDataGetTypeID;
CFTypeID (*f_number_type)(void) = CFNumberGetTypeID;
OSStatus (*f_code_self)(SecCSFlags, SecCodeRef *) = SecCodeCopySelf;
OSStatus (*f_code_guest)(SecCodeRef, CFDictionaryRef, SecCSFlags, SecCodeRef *) = SecCodeCopyGuestWithAttributes;
OSStatus (*f_code_valid)(SecCodeRef, SecCSFlags, SecRequirementRef) = SecCodeCheckValidity;
OSStatus (*f_code_info)(SecStaticCodeRef, SecCSFlags, CFDictionaryRef *) = SecCodeCopySigningInformation;
CFAttributedStringRef (*f_attr_create)(CFAllocatorRef, CFStringRef, CFDictionaryRef) = CFAttributedStringCreate;
CTFontRef (*f_font_ui)(CTFontUIFontType, CGFloat, CFStringRef) = CTFontCreateUIFontForLanguage;
CTFontRef (*f_font_copy)(CTFontRef, CGFloat, const CGAffineTransform *, CTFontDescriptorRef) = CTFontCreateCopyWithAttributes;
CGFloat (*f_font_ascent)(CTFontRef) = CTFontGetAscent;
CGFloat (*f_font_descent)(CTFontRef) = CTFontGetDescent;
CGFloat (*f_font_leading)(CTFontRef) = CTFontGetLeading;
CTTypesetterRef (*f_ts_create)(CFAttributedStringRef, CFDictionaryRef) = CTTypesetterCreateWithAttributedStringAndOptions;
CTLineRef (*f_ts_line)(CTTypesetterRef, CFRange) = CTTypesetterCreateLine;
double (*f_line_bounds)(CTLineRef, CGFloat *, CGFloat *, CGFloat *) = CTLineGetTypographicBounds;
CGFloat (*f_line_offset)(CTLineRef, CFIndex, CGFloat *) = CTLineGetOffsetForStringIndex;
CFIndex (*f_line_index)(CTLineRef, CGPoint) = CTLineGetStringIndexForPosition;
void (*f_line_draw)(CTLineRef, CGContextRef) = CTLineDraw;
void (*f_text_matrix)(CGContextRef, CGAffineTransform) = CGContextSetTextMatrix;
if (!f_release || !f_retain || !f_count || !f_create_bytes || !f_create_chars || !f_get_len || !f_get_bytes) return __LINE__;
if (!f_cs_create || !f_cs_release || !f_bmp_create || !f_bmp_data || !f_bmp_bpr || !f_ctx_release) return __LINE__;
if (!f_save || !f_restore || !f_scale || !f_translate) return __LINE__;
if (!f_allow_aa || !f_should_aa || !f_allow_smooth || !f_should_smooth) return __LINE__;
if (!f_allow_subpos || !f_should_subpos || !f_allow_subq || !f_should_subq) return __LINE__;
if (!f_color_srgb || !f_color_release || !f_path_round || !f_path_release) return __LINE__;
if (!f_begin_path || !f_fill_color || !f_stroke_color || !f_line_width || !f_fill_rect) return __LINE__;
if (!f_add_path || !f_fill_path || !f_move_to || !f_line_to || !f_stroke_path || !f_clip_rect) return __LINE__;
if (!f_data_copy || !f_number_get || !f_type_of || !f_data_type || !f_number_type) return __LINE__;
if (!f_code_self || !f_code_guest || !f_code_valid || !f_code_info) return __LINE__;
if (!f_data_create || !f_data_mut || !f_data_len || !f_data_ptr || !f_array_create) return __LINE__;
if (!f_bmp_image || !f_img_release || !f_img_w || !f_img_h || !f_draw_img) return __LINE__;
if (!f_dst_create || !f_dst_add || !f_dst_fin) return __LINE__;
if (!f_src_allow || !f_src_create || !f_src_type || !f_src_count || !f_src_img) return __LINE__;
if (!f_dict_create || !f_dict_get || !f_attr_create || !f_font_ui || !f_font_copy || !f_font_ascent || !f_font_descent || !f_font_leading) return __LINE__;
if (!f_ts_create || !f_ts_line || !f_line_bounds || !f_line_offset || !f_line_index || !f_line_draw || !f_text_matrix) return __LINE__;
"#
    ));
    for name in [
        "kCFAllocatorDefault",
        "CFRelease",
        "CFRetain",
        "CFGetRetainCount",
        "CFStringCreateWithBytes",
        "CFStringCreateWithCharacters",
        "CFStringCreateMutableCopy",
        "CFStringNormalize",
        "CFStringGetLength",
        "CFStringGetBytes",
        "kCGColorSpaceSRGB",
        "CGColorSpaceCreateWithName",
        "CGColorSpaceRelease",
        "CGBitmapContextCreate",
        "CGBitmapContextGetData",
        "CGBitmapContextGetBytesPerRow",
        "CGContextRelease",
        "CGContextSaveGState",
        "CGContextRestoreGState",
        "CGContextScaleCTM",
        "CGContextTranslateCTM",
        "CGContextSetAllowsAntialiasing",
        "CGContextSetShouldAntialias",
        "CGContextSetAllowsFontSmoothing",
        "CGContextSetShouldSmoothFonts",
        "CGContextSetAllowsFontSubpixelPositioning",
        "CGContextSetShouldSubpixelPositionFonts",
        "CGContextSetAllowsFontSubpixelQuantization",
        "CGContextSetShouldSubpixelQuantizeFonts",
        "CGColorCreateSRGB",
        "CGColorRelease",
        "CGPathCreateWithRoundedRect",
        "CGPathRelease",
        "CGContextBeginPath",
        "CGContextSetFillColorWithColor",
        "CGContextSetStrokeColorWithColor",
        "CGContextSetLineWidth",
        "CGContextFillRect",
        "CGContextAddPath",
        "CGContextFillPath",
        "CGContextMoveToPoint",
        "CGContextAddLineToPoint",
        "CGContextStrokePath",
        "CGContextClipToRect",
        "kCFTypeArrayCallBacks",
        "CFDataCreate",
        "CFDataCreateMutable",
        "CFDataGetLength",
        "CFDataGetBytePtr",
        "CFArrayCreate",
        "CGBitmapContextCreateImage",
        "CGImageRelease",
        "CGImageGetWidth",
        "CGImageGetHeight",
        "CGContextDrawImage",
        "CGImageDestinationCreateWithData",
        "CGImageDestinationAddImage",
        "CGImageDestinationFinalize",
        "CGImageSourceSetAllowableTypes",
        "CGImageSourceCreateWithData",
        "CGImageSourceGetType",
        "CGImageSourceGetCount",
        "CGImageSourceCreateImageAtIndex",
        "kCFBooleanTrue",
        "kCFBooleanFalse",
        "kCFTypeDictionaryKeyCallBacks",
        "kCFTypeDictionaryValueCallBacks",
        "CFDictionaryCreate",
        "CFDictionaryGetValue",
        "CFDataGetBytes",
        "CFNumberGetValue",
        "CFGetTypeID",
        "CFDataGetTypeID",
        "CFNumberGetTypeID",
        "kSecGuestAttributeAudit",
        "kSecCodeInfoUnique",
        "kSecCodeInfoStatus",
        "SecCodeCopySelf",
        "SecCodeCopyGuestWithAttributes",
        "SecCodeCheckValidity",
        "SecCodeCopySigningInformation",
        "CFAttributedStringCreate",
        "kCTFontAttributeName",
        "kCTForegroundColorFromContextAttributeName",
        "kCTTypesetterOptionAllowUnboundedLayout",
        "CTFontCreateUIFontForLanguage",
        "CTFontCreateCopyWithAttributes",
        "CTFontGetAscent",
        "CTFontGetDescent",
        "CTFontGetLeading",
        "CTTypesetterCreateWithAttributedStringAndOptions",
        "CTTypesetterCreateLine",
        "CTLineGetTypographicBounds",
        "CTLineGetOffsetForStringIndex",
        "CTLineGetStringIndexForPosition",
        "CTLineDraw",
        "CGContextSetTextMatrix",
        "pthread_main_np",
        "dispatch_async_f",
        "dispatch_time",
        "dispatch_after_f",
        "_dispatch_main_q",
        "CFRunLoopRun",
        "objc_allocateClassPair",
        "objc_disposeClassPair",
        "objc_registerClassPair",
        "class_addIvar",
        "class_addMethod",
        "objc_getProtocol",
        "class_addProtocol",
        "class_getInstanceVariable",
        "ivar_getOffset",
        "objc_msgSend",
        "objc_msgSendSuper",
        "objc_getClass",
        "sel_registerName",
        "sel_getName",
        "objc_autorelease",
        "class_conformsToProtocol",
        "method_setImplementation",
        "class_getInstanceMethod",
        "CGEventCreateScrollWheelEvent2",
        "CGEventCreateMouseEvent",
        "CGEventSetLocation",
        "CGEventSetFlags",
        "CGEventSetIntegerValueField",
        "objc_retain",
        "objc_release",
        "objc_autoreleasePoolPush",
        "objc_autoreleasePoolPop",
        "objc_initWeak",
        "objc_loadWeakRetained",
        "objc_destroyWeak",
    ] {
        source.push_str(&format!(
            "if(!dlsym(RTLD_DEFAULT,\"{name}\"))return __LINE__;\n"
        ));
    }
    source.push_str(
        r#"
if(!class_conformsToProtocol([NSTextView class],@protocol(NSTextInputClient)))return __LINE__;
int requiredInput=0;
"#,
    );
    for (delegate, methods) in [
        (true, <std::rc::Rc<dyn Delegate> as class::State>::METHODS),
        (false, <std::rc::Rc<dyn View> as class::State>::METHODS),
    ] {
        for class::Method(name, _, types) in methods {
            let name = name.to_str().unwrap();
            let types = types.to_str().unwrap();
            let declared = match name {
                "validateMenuItem:" => Some(("NSMenuItemValidation", "YES")),
                "draggingEntered:"
                | "draggingUpdated:"
                | "prepareForDragOperation:"
                | "performDragOperation:" => Some(("NSDraggingDestination", "NO")),
                name if name.starts_with("window") => Some(("NSWindowDelegate", "NO")),
                name if name.starts_with("application") => Some(("NSApplicationDelegate", "NO")),
                _ => None,
            };
            if let Some((protocol, required)) = declared {
                source.push_str(&format!(r#"{{const char *t=protocol_getMethodDescription(@protocol({protocol}),sel_registerName("{name}"),{required},YES).types;
if(!t || strcmp(t,"{types}"))return __LINE__;}}
"#));
            } else if delegate {
                source.push_str(&format!(r#"if(check(class_getInstanceMethod([NSApplication class],sel_registerName("terminate:")),"{types}"))return __LINE__;
"#));
            } else {
                source.push_str(&format!(r#"{{const char *t=protocol_getMethodDescription(@protocol(NSTextInputClient),sel_registerName("{name}"),YES,YES).types;
if(t){{requiredInput++; if(strcmp(t,"{types}"))return __LINE__;}}else if(check(class_getInstanceMethod([NSView class],sel_registerName("{name}")),"{types}"))return __LINE__;}}
"#));
            }
        }
    }
    source.push_str(r#"
if(check(class_getInstanceMethod([NSEvent class],sel_registerName("type")),"Q16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSEvent class],sel_registerName("modifierFlags")),"Q16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSEvent class],sel_registerName("phase")),"Q16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSEvent class],sel_registerName("momentumPhase")),"Q16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSEvent class],sel_registerName("clickCount")),"q16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSEvent class],sel_registerName("buttonNumber")),"q16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSEvent class],sel_registerName("keyCode")),"S16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSEvent class],sel_registerName("isARepeat")),"B16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSEvent class],sel_registerName("hasPreciseScrollingDeltas")),"B16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSEvent class],sel_registerName("characters")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSEvent class],sel_registerName("charactersIgnoringModifiers")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSEvent class],sel_registerName("scrollingDeltaX")),"d16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSEvent class],sel_registerName("scrollingDeltaY")),"d16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSEvent class],sel_registerName("locationInWindow")),"{CGPoint=dd}16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("inputContext")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("interpretKeyEvents:")),"v24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("convertPoint:fromView:")),"{CGPoint=dd}40@0:8{CGPoint=dd}16@32"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("convertRect:toView:")),"{CGRect={CGPoint=dd}{CGSize=dd}}56@0:8{CGRect={CGPoint=dd}{CGSize=dd}}16@48"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("delegate")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("setDelegate:")),"v24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("convertPointFromScreen:")),"{CGPoint=dd}32@0:8{CGPoint=dd}16"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("convertRectToScreen:")),"{CGRect={CGPoint=dd}{CGSize=dd}}48@0:8{CGRect={CGPoint=dd}{CGSize=dd}}16"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("setFrameOrigin:")),"v32@0:8{CGPoint=dd}16"))return __LINE__;
if(check(class_getInstanceMethod([NSTextInputContext class],sel_registerName("discardMarkedText")),"v16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSTextInputContext class],sel_registerName("invalidateCharacterCoordinates")),"v16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSAttributedString class],sel_registerName("string")),"@16@0:8"))return __LINE__;
id allocated=[NSAttributedString alloc];
if(check(class_getInstanceMethod(object_getClass(allocated),sel_registerName("initWithString:")),"@24@0:8@16"))return __LINE__;
[allocated release];
if(check(class_getInstanceMethod([NSObject class],sel_registerName("isKindOfClass:")),"B24@0:8#16"))return __LINE__;
if(check(class_getClassMethod([NSString class],sel_registerName("stringWithCharacters:length:")),"@32@0:8r^S16Q24"))return __LINE__;
if(check(class_getClassMethod([NSEvent class],sel_registerName("keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:")),"@96@0:8Q16{CGPoint=dd}24Q40d48q56@64@72@80B88S92"))return __LINE__;
if(check(class_getClassMethod([NSEvent class],sel_registerName("mouseEventWithType:location:modifierFlags:timestamp:windowNumber:context:eventNumber:clickCount:pressure:")),"@92@0:8Q16{CGPoint=dd}24Q40d48q56@64q72q80f88"))return __LINE__;
if(check(class_getClassMethod([NSEvent class],sel_registerName("eventWithCGEvent:")),"@24@0:8^{__CGEvent=}16"))return __LINE__;
if(check(class_getInstanceMethod([NSArray class],sel_registerName("count")),"Q16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSString class],sel_registerName("length")),"Q16@0:8"))return __LINE__;
if(requiredInput!=11)return __LINE__;
const char *(*selName)(SEL)=sel_getName;
CGEventRef (*wheel)(CGEventSourceRef,CGScrollEventUnit,uint32_t,int32_t,int32_t,int32_t)=CGEventCreateScrollWheelEvent2;
CGEventRef (*button)(CGEventSourceRef,CGEventType,CGPoint,CGMouseButton)=CGEventCreateMouseEvent;
void (*place)(CGEventRef,CGPoint)=CGEventSetLocation;
void (*modify)(CGEventRef,CGEventFlags)=CGEventSetFlags;
void (*field)(CGEventRef,CGEventField,int64_t)=CGEventSetIntegerValueField;
if(!selName || !wheel || !button || !place || !modify || !field)return __LINE__;
_Static_assert(sizeof(CGScrollEventUnit)==4 && sizeof(CGEventType)==4 && sizeof(CGMouseButton)==4 && sizeof(CGEventField)==4 && sizeof(CGEventFlags)==8,"event scalars");
"#);
    for (name, value) in [
        ("LeftMouseDown", input::LEFT_MOUSE_DOWN),
        ("LeftMouseUp", input::LEFT_MOUSE_UP),
        ("RightMouseDown", input::RIGHT_MOUSE_DOWN),
        ("RightMouseUp", input::RIGHT_MOUSE_UP),
        ("LeftMouseDragged", input::LEFT_MOUSE_DRAGGED),
        ("RightMouseDragged", input::RIGHT_MOUSE_DRAGGED),
        ("KeyDown", input::KEY_DOWN),
        ("KeyUp", input::KEY_UP),
        ("FlagsChanged", input::FLAGS_CHANGED),
        ("ScrollWheel", input::SCROLL_WHEEL),
        ("OtherMouseDown", input::OTHER_MOUSE_DOWN),
        ("OtherMouseUp", input::OTHER_MOUSE_UP),
        ("OtherMouseDragged", input::OTHER_MOUSE_DRAGGED),
    ] {
        source.push_str(&format!(
            "_Static_assert(NSEventType{name}=={value},\"{name}\");\n"
        ));
    }
    source.push_str(r#"
_Static_assert(sizeof(NSWindowStyleMask)==8 && sizeof(NSBackingStoreType)==8 && sizeof(NSViewLayerContentsRedrawPolicy)==8,"AppKit enums");
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("isReleasedWhenClosed")),"B16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("isFlipped")),"B16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("clipsToBounds")),"B16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("wantsLayer")),"B16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("layer")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod(NSClassFromString(@"CALayer"),sel_registerName("displayIfNeeded")),"v16@0:8"))return __LINE__;
if(check(class_getInstanceMethod(NSClassFromString(@"CALayer"),sel_registerName("needsDisplay")),"B16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("styleMask")),"Q16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("contentMinSize")),"{CGSize=dd}16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("layerContentsRedrawPolicy")),"q16@0:8"))return __LINE__;
if(!NSAppearanceNameAqua || !NSAppearanceNameDarkAqua)return __LINE__;
CGAffineTransform (*ctm)(CGContextRef)=CGContextGetCTM;
CGRect (*clip)(CGContextRef)=CGContextGetClipBoundingBox;
if(!ctm||!clip||!dlsym(RTLD_DEFAULT,"object_getClass"))return __LINE__;
_Static_assert(NSEventTypeApplicationDefined==15,"event");
if(check(class_getClassMethod([NSApplication class],sel_registerName("sharedApplication")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSApplication class],sel_registerName("delegate")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSApplication class],sel_registerName("setDelegate:")),"v24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSApplication class],sel_registerName("run")),"v16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSApplication class],sel_registerName("windows")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSApplication class],sel_registerName("terminate:")),"v24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSApplication class],sel_registerName("stop:")),"v24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSApplication class],sel_registerName("postEvent:atStart:")),"v28@0:8@16B24"))return __LINE__;
if(check(class_getClassMethod([NSEvent class],sel_registerName("otherEventWithType:location:modifierFlags:timestamp:windowNumber:context:subtype:data1:data2:")),"@92@0:8Q16{CGPoint=dd}24Q40d48q56@64s72q76q84"))return __LINE__;
if(check(class_getClassMethod([NSUserDefaults class],sel_registerName("standardUserDefaults")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSUserDefaults class],sel_registerName("registerDefaults:")),"v24@0:8@16"))return __LINE__;
if(check(class_getClassMethod([NSNumber class],sel_registerName("numberWithBool:")),"@20@0:8B16"))return __LINE__;
if(check(class_getClassMethod([NSDictionary class],sel_registerName("dictionaryWithObject:forKey:")),"@32@0:8@16@24"))return __LINE__;
if(check(class_getClassMethod([NSObject class],sel_registerName("alloc")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSObject class],sel_registerName("isEqual:")),"B24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSObject class],sel_registerName("performSelector:withObject:afterDelay:")),"v40@0:8:16@24d32"))return __LINE__;
if(check(class_getClassMethod([NSArray class],sel_registerName("arrayWithObject:")),"@24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSArray class],sel_registerName("arrayByAddingObject:")),"@24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSArray class],sel_registerName("objectEnumerator")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSEnumerator class],sel_registerName("nextObject")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSAppearance class],sel_registerName("bestMatchFromAppearancesWithNames:")),"@24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("initWithContentRect:styleMask:backing:defer:")),"@68@0:8{CGRect={CGPoint=dd}{CGSize=dd}}16Q48Q56B64"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("setReleasedWhenClosed:")),"v20@0:8B16"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("setContentMinSize:")),"v32@0:8{CGSize=dd}16"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("setContentView:")),"v24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("contentView")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("makeFirstResponder:")),"B24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("firstResponder")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("makeKeyAndOrderFront:")),"v24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("backingScaleFactor")),"d16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("close")),"v16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("window")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("effectiveAppearance")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("bounds")),"{CGRect={CGPoint=dd}{CGSize=dd}}16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("setClipsToBounds:")),"v20@0:8B16"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("setWantsLayer:")),"v20@0:8B16"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("setNeedsDisplay:")),"v20@0:8B16"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("setNeedsDisplayInRect:")),"v48@0:8{CGRect={CGPoint=dd}{CGSize=dd}}16"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("setLayerContentsRedrawPolicy:")),"v24@0:8q16"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("display")),"v16@0:8"))return __LINE__;
if(check(class_getClassMethod([NSGraphicsContext class],sel_registerName("currentContext")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSGraphicsContext class],sel_registerName("CGContext")),"^{CGContext=}16@0:8"))return __LINE__;
"#);
    layout!(i16, "short", "s");
    source.push_str(&format!(
        "_Static_assert(sizeof(NSApplicationActivationPolicy)==8 && NSApplicationActivationPolicyRegular=={} && NSEventTypeApplicationDefined=={} && NSWindowStyleMaskFullScreen=={},\"control\");\n",
        app::control::ACTIVATION_POLICY_REGULAR,
        app::control::EVENT_TYPE_APPLICATION_DEFINED,
        app::control::FULL_SCREEN
    ));
    source.push_str(r#"
if(check(class_getInstanceMethod([NSApplication class],sel_registerName("activationPolicy")),"q16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSApplication class],sel_registerName("setActivationPolicy:")),"B24@0:8q16"))return __LINE__;
if(check(class_getInstanceMethod([NSApplication class],sel_registerName("activate")),"v16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSApplication class],sel_registerName("setAppearance:")),"v24@0:8@16"))return __LINE__;
if(check(class_getClassMethod([NSAppearance class],sel_registerName("appearanceNamed:")),"@24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("setTitle:")),"v24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("isKeyWindow")),"B16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("center")),"v16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("stringWithSavedFrame")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("setFrameFromString:")),"v24@0:8@16"))return __LINE__;
"#);
    source.push_str(&format!(
        "_Static_assert(sizeof(NSEventModifierFlags)==8 && NSEventModifierFlagCommand=={} && (NSEventModifierFlagShift|NSEventModifierFlagControl|NSEventModifierFlagOption|NSEventModifierFlagCommand)=={},\"menu keys\");\n",
        app::menu::COMMAND,
        app::menu::KEY_MODIFIERS
    ));
    source.push_str(r#"
if(check(class_getInstanceMethod([NSApplication class],sel_registerName("setMainMenu:")),"v24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSApplication class],sel_registerName("hide:")),"v24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("performMiniaturize:")),"v24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSWindow class],sel_registerName("performClose:")),"v24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSMenu class],sel_registerName("initWithTitle:")),"@24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSMenu class],sel_registerName("addItem:")),"v24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSMenuItem class],sel_registerName("initWithTitle:action:keyEquivalent:")),"@40@0:8@16:24@32"))return __LINE__;
if(check(class_getInstanceMethod([NSMenuItem class],sel_registerName("setKeyEquivalentModifierMask:")),"v24@0:8Q16"))return __LINE__;
if(check(class_getInstanceMethod([NSMenuItem class],sel_registerName("setTag:")),"v24@0:8q16"))return __LINE__;
if(check(class_getInstanceMethod([NSMenuItem class],sel_registerName("tag")),"q16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSMenuItem class],sel_registerName("setSubmenu:")),"v24@0:8@16"))return __LINE__;
if(check(class_getClassMethod([NSPasteboard class],sel_registerName("generalPasteboard")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSPasteboard class],sel_registerName("stringForType:")),"@24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSPasteboard class],sel_registerName("clearContents")),"q16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSPasteboard class],sel_registerName("setString:forType:")),"B32@0:8@16@24"))return __LINE__;
if(!NSPasteboardTypeString || !NSPasteboardTypeFileURL || !NSPasteboardURLReadingFileURLsOnlyKey)return __LINE__;
if(check(class_getInstanceMethod([NSPasteboard class],sel_registerName("readObjectsForClasses:options:")),"@32@0:8@16@24"))return __LINE__;
if(check(class_getInstanceMethod([NSView class],sel_registerName("registerForDraggedTypes:")),"v24@0:8@16"))return __LINE__;
if(strcmp(protocol_getMethodDescription(@protocol(NSDraggingInfo),sel_registerName("draggingPasteboard"),YES,YES).types,"@16@0:8"))return __LINE__;
if(strcmp(protocol_getMethodDescription(@protocol(NSDraggingInfo),sel_registerName("draggingLocation"),YES,YES).types,"{CGPoint=dd}16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSArray class],sel_registerName("count")),"Q16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSArray class],sel_registerName("objectAtIndex:")),"@24@0:8Q16"))return __LINE__;
if(check(class_getInstanceMethod([NSURL class],sel_registerName("filePathURL")),"@16@0:8"))return __LINE__;
if(check(class_getClassMethod([NSURL class],sel_registerName("fileURLWithPath:")),"@24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSOpenPanel class],sel_registerName("URLs")),"@16@0:8"))return __LINE__;
if(check(class_getClassMethod([NSWorkspace class],sel_registerName("sharedWorkspace")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSWorkspace class],sel_registerName("activateFileViewerSelectingURLs:")),"v24@0:8@16"))return __LINE__;
if(check(class_getClassMethod([NSBundle class],sel_registerName("mainBundle")),"@16@0:8"))return __LINE__;
void (*post)(id,NSAccessibilityNotificationName)=NSAccessibilityPostNotification;
void (*postInfo)(id,NSAccessibilityNotificationName,NSDictionary<NSAccessibilityNotificationUserInfoKey,id>*)=NSAccessibilityPostNotificationWithUserInfo;
if(!post || !postInfo)return __LINE__;
if(check(class_getInstanceMethod([NSWorkspace class],sel_registerName("isVoiceOverEnabled")),"B16@0:8"))return __LINE__;
if(check(class_getClassMethod([NSNumber class],sel_registerName("numberWithInteger:")),"@24@0:8q16"))return __LINE__;
if(check(class_getInstanceMethod([NSMutableDictionary class],sel_registerName("setObject:forKey:")),"v32@0:8@16@24"))return __LINE__;
if(check(class_getInstanceMethod([NSBundle class],sel_registerName("bundlePath")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSBundle class],sel_registerName("bundleIdentifier")),"@16@0:8"))return __LINE__;
if(check(class_getClassMethod([UNUserNotificationCenter class],sel_registerName("currentNotificationCenter")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([UNUserNotificationCenter class],sel_registerName("requestAuthorizationWithOptions:completionHandler:")),"v32@0:8Q16@?24"))return __LINE__;
if(check(class_getInstanceMethod([UNUserNotificationCenter class],sel_registerName("addNotificationRequest:withCompletionHandler:")),"v32@0:8@16@?24"))return __LINE__;
if(check(class_getClassMethod([UNNotificationRequest class],sel_registerName("requestWithIdentifier:content:trigger:")),"@40@0:8@16@24@32"))return __LINE__;
if(check(class_getInstanceMethod([UNMutableNotificationContent class],sel_registerName("setTitle:")),"v24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([UNMutableNotificationContent class],sel_registerName("setBody:")),"v24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSApplication class],sel_registerName("dockTile")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSDockTile class],sel_registerName("setBadgeLabel:")),"v24@0:8@16"))return __LINE__;
void (^granted)(BOOL,NSError*)=^(BOOL allowed,NSError *error){(void)allowed;(void)error;};
if(strcmp(@encode(__typeof__(granted)),"@?"))return __LINE__;
"#);
    for class::Method(name, _, types) in <std::sync::Arc<ax::Element> as class::State>::METHODS {
        let (name, types) = (name.to_str().unwrap(), types.to_str().unwrap());
        source.push_str(&format!("if(check(class_getInstanceMethod([NSAccessibilityElement class],sel_registerName(\"{name}\")),\"{types}\"))return __LINE__;\n"));
    }
    for (name, types) in [
        (
            "accessibilityFrame",
            "{CGRect={CGPoint=dd}{CGSize=dd}}16@0:8",
        ),
        (
            "setAccessibilityFrameInParentSpace:",
            "v48@0:8{CGRect={CGPoint=dd}{CGSize=dd}}16",
        ),
        (
            "setAccessibilitySelectedTextRange:",
            "v32@0:8{_NSRange=QQ}16",
        ),
        ("setAccessibilityNumberOfCharacters:", "v24@0:8q16"),
        ("setAccessibilityDisclosureLevel:", "v24@0:8q16"),
        ("setAccessibilityIndex:", "v24@0:8q16"),
        ("setAccessibilityEnabled:", "v20@0:8B16"),
        ("setAccessibilitySelected:", "v20@0:8B16"),
        ("setAccessibilityModal:", "v20@0:8B16"),
        ("setAccessibilityParent:", "v24@0:8@16"),
        ("setAccessibilityChildren:", "v24@0:8@16"),
        ("setAccessibilityRows:", "v24@0:8@16"),
        ("setAccessibilitySelectedRows:", "v24@0:8@16"),
        ("setAccessibilityRole:", "v24@0:8@16"),
        ("setAccessibilitySubrole:", "v24@0:8@16"),
        ("setAccessibilityLabel:", "v24@0:8@16"),
        ("setAccessibilityHelp:", "v24@0:8@16"),
        ("setAccessibilityValue:", "v24@0:8@16"),
        ("setAccessibilitySelectedText:", "v24@0:8@16"),
    ] {
        source.push_str(&format!("if(check(class_getInstanceMethod([NSAccessibilityElement class],sel_registerName(\"{name}\")),\"{types}\"))return __LINE__;\n"));
    }
    for (constant, text) in [
        (
            "NSAccessibilityFocusedUIElementChangedNotification",
            ax::FOCUS,
        ),
        ("NSAccessibilityLayoutChangedNotification", ax::LAYOUT),
        ("NSAccessibilityValueChangedNotification", ax::VALUE),
        ("NSAccessibilitySelectedTextChangedNotification", ax::CHOSEN),
        (
            "NSAccessibilityAnnouncementRequestedNotification",
            ax::SAID[0],
        ),
        ("NSAccessibilityAnnouncementKey", ax::SAID[1]),
        ("NSAccessibilityPriorityKey", ax::SAID[2]),
        ("NSAccessibilityOutlineRole", OUTLINE),
        ("NSAccessibilityGroupRole", "AXGroup"),
        ("NSAccessibilityToolbarRole", "AXToolbar"),
        ("NSAccessibilityButtonRole", "AXButton"),
        ("NSAccessibilityTabGroupRole", "AXTabGroup"),
        ("NSAccessibilityRadioButtonRole", "AXRadioButton"),
        ("NSAccessibilityTabButtonSubrole", "AXTabButton"),
        ("NSAccessibilityRowRole", "AXRow"),
        ("NSAccessibilityOutlineRowSubrole", "AXOutlineRow"),
        ("NSAccessibilityStaticTextRole", "AXStaticText"),
        ("NSAccessibilityLinkRole", "AXLink"),
        ("NSAccessibilityCheckBoxRole", "AXCheckBox"),
        ("NSAccessibilityTextFieldRole", "AXTextField"),
        ("NSAccessibilityTextAreaRole", "AXTextArea"),
        ("NSAccessibilityImageRole", "AXImage"),
        ("NSAccessibilitySplitterRole", "AXSplitter"),
    ] {
        source.push_str(&format!(
            "if(![{constant} isEqualToString:@\"{text}\"])return __LINE__;\n"
        ));
    }
    source.push_str(&format!(
        "_Static_assert(NSAccessibilityPriorityMedium=={},\"priority\");\n",
        ax::MEDIUM
    ));
    source.push_str(&format!(
        "_Static_assert((UNAuthorizationOptionAlert|UNAuthorizationOptionBadge)=={},\"notices\");\n",
        notice::ALERTS_AND_BADGES
    ));
    source.push_str(&format!(
        "_Static_assert(NSModalResponseOK=={} && NSDragOperationNone==0 && NSDragOperationCopy=={},\"modal ok\");\n",
        panel::MODAL_OK,
        dragging::COPY
    ));
    source.push_str(r#"
if(check(class_getClassMethod([NSOpenPanel class],sel_registerName("openPanel")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSOpenPanel class],sel_registerName("setCanChooseFiles:")),"v20@0:8B16"))return __LINE__;
if(check(class_getInstanceMethod([NSOpenPanel class],sel_registerName("setCanChooseDirectories:")),"v20@0:8B16"))return __LINE__;
if(check(class_getInstanceMethod([NSOpenPanel class],sel_registerName("setAllowsMultipleSelection:")),"v20@0:8B16"))return __LINE__;
if(check(class_getInstanceMethod([NSOpenPanel class],sel_registerName("setCanCreateDirectories:")),"v20@0:8B16"))return __LINE__;
if(check(class_getInstanceMethod([NSOpenPanel class],sel_registerName("setPrompt:")),"v24@0:8@16"))return __LINE__;
if(check(class_getInstanceMethod([NSOpenPanel class],sel_registerName("runModal")),"q16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSOpenPanel class],sel_registerName("URL")),"@16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSURL class],sel_registerName("isFileURL")),"B16@0:8"))return __LINE__;
if(check(class_getInstanceMethod([NSURL class],sel_registerName("path")),"@16@0:8"))return __LINE__;
if(check(class_getClassMethod([NSURL class],sel_registerName("URLWithString:")),"@24@0:8@16"))return __LINE__;
if(check(class_getClassMethod([NSURL class],sel_registerName("fileURLWithPath:")),"@24@0:8@16"))return __LINE__;
"#);
    source.push_str(r#"
Class value=[NSValue class];
return check(class_getClassMethod(value,@selector(valueWithRect:)),"@48@0:8{CGRect={CGPoint=dd}{CGSize=dd}}16")
 | check(class_getInstanceMethod(value,@selector(rectValue)),"{CGRect={CGPoint=dd}{CGSize=dd}}16@0:8")
 | check(class_getClassMethod(value,@selector(valueWithRange:)),"@32@0:8{_NSRange=QQ}16")
 | check(class_getInstanceMethod(value,@selector(rangeValue)),"{_NSRange=QQ}16@0:8")
 | check(class_getInstanceMethod([NSObject class],sel_registerName("dealloc")),"v16@0:8")
 | check(class_getClassMethod([NSObject class],@selector(new)),"@16@0:8")
 | check(class_getClassMethod([NSArray class],@selector(array)),"@16@0:8")
 | check(class_getInstanceMethod([NSArray class],@selector(objectAtIndex:)),"@24@0:8Q16")
 | check(class_getInstanceMethod([NSObject class],@selector(self)),"@16@0:8");
}
"#);
    fs::write(tmp.0.join("probe.m"), source).unwrap();
    let cc = Command::new("/usr/bin/xcrun")
        .current_dir(&tmp.0)
        .env("TMPDIR", &tmp.0)
        .args([
            "clang",
            "-arch",
            "arm64",
            "-mmacosx-version-min=14.2",
            "-Wall",
            "-Werror",
            "probe.m",
            "-framework",
            "Foundation",
            "-framework",
            "AppKit",
            "-framework",
            "CoreFoundation",
            "-framework",
            "CoreGraphics",
            "-framework",
            "ImageIO",
            "-framework",
            "CoreText",
            "-framework",
            "Security",
            "-framework",
            "UserNotifications",
            "-o",
            "probe",
        ])
        .output()
        .unwrap();
    assert!(
        cc.status.success(),
        "{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let status = Command::new(tmp.0.join("probe")).status().unwrap();
    assert_eq!(status.code(), Some(0));
}

#[test]
fn worker_rejects_main() {
    assert!(
        std::thread::spawn(|| matches!(Main::get(), Err(Error::Invalid(_))))
            .join()
            .unwrap()
    );
}
