use super::*;
use crate::{
    apple::{CF_NOT_FOUND, Id, Owned, Raw},
    tests::Temp,
};
use std::{
    cell::Cell,
    fs,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

const EMPTY_U16: u16 = 0;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCharacters(alloc: CfRaw, chars: *const u16, num_chars: CFIndex) -> CfRaw;
    fn CFGetRetainCount(cf: CfNonNull) -> CFIndex;
}

#[link(name = "objc")]
unsafe extern "C-unwind" {
    fn objc_initWeak(slot: *mut Raw, object: Id) -> Raw;
    fn objc_loadWeakRetained(slot: *mut Raw) -> Raw;
    fn objc_destroyWeak(slot: *mut Raw);
}

fn from_utf16(units: &[u16]) -> Result<CfString> {
    let len = CFIndex::try_from(units.len()).map_err(|_| Error::Limit("cf string"))?;
    let ptr = if units.is_empty() {
        &EMPTY_U16
    } else {
        units.as_ptr()
    };
    let raw = unsafe { CFStringCreateWithCharacters(ptr::null(), ptr, len) };
    let cf = unsafe { Cf::from_create(raw, "CFStringCreateWithCharacters") }?;
    Ok(CfString(cf))
}

fn retain_count(ptr: CfNonNull) -> CFIndex {
    unsafe { CFGetRetainCount(ptr) }
}

struct TrackedRelease;

impl CfType for TrackedRelease {
    unsafe fn release(ptr: CfNonNull) {
        let counter = ptr.cast::<AtomicUsize>();
        let counter = unsafe { counter.as_ref() };
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn cf_sdk_layout_constants_and_symbols() {
    assert_eq!(
        Error::Framework("CFStringCreateWithBytes").to_string(),
        "framework call failed in CFStringCreateWithBytes"
    );
    let tmp = Temp::new("cf-abi");
    let mut source = String::from(
        r#"
#import <CoreFoundation/CoreFoundation.h>
#import <dlfcn.h>
#import <stddef.h>
#import <string.h>
int main(void){
"#,
    );
    macro_rules! layout {
        ($rust:ty, $sdk:literal, $encoding:literal $(, $field:ident)*) => {
            source.push_str(&format!(
                r#"
_Static_assert(sizeof({0})=={1} && _Alignof({0})=={2}, "{0}");
if(strcmp(@encode({0}), "{3}")) return __LINE__;
"#,
                $sdk,
                size_of::<$rust>(),
                align_of::<$rust>(),
                $encoding
            ));
            $(
                source.push_str(&format!(
                    "_Static_assert(offsetof({0}, {1})=={2}, \"offset\");\n",
                    $sdk,
                    stringify!($field),
                    std::mem::offset_of!($rust, $field)
                ));
            )*
        };
    }
    layout!(CFIndex, "CFIndex", "q");
    layout!(Boolean, "Boolean", "C");
    layout!(CfStringEncoding, "CFStringEncoding", "I");
    layout!(u16, "UniChar", "S");
    layout!(CFRange, "CFRange", "{?=qq}", location, length);
    layout!(CfRaw, "CFTypeRef", "^v");
    layout!(CfRaw, "CFAllocatorRef", "^{__CFAllocator=}");
    layout!(CfRaw, "CFStringRef", "^{__CFString=}");
    source.push_str(&format!(
        r#"
_Static_assert(kCFStringEncodingUTF8 == {CF_STRING_ENCODING_UTF8}U, "utf8");
_Static_assert(kCFNotFound == {CF_NOT_FOUND}, "not_found");
if (kCFAllocatorDefault != NULL) return __LINE__;
void (*f_release)(CFTypeRef) = CFRelease;
CFTypeRef (*f_retain)(CFTypeRef) = CFRetain;
CFIndex (*f_count)(CFTypeRef) = CFGetRetainCount;
CFStringRef (*f_create_bytes)(CFAllocatorRef, const UInt8 *, CFIndex, CFStringEncoding, Boolean) = CFStringCreateWithBytes;
CFStringRef (*f_create_chars)(CFAllocatorRef, const UniChar *, CFIndex) = CFStringCreateWithCharacters;
CFIndex (*f_get_len)(CFStringRef) = CFStringGetLength;
CFIndex (*f_get_bytes)(CFStringRef, CFRange, CFStringEncoding, UInt8, Boolean, UInt8 *, CFIndex, CFIndex *) = CFStringGetBytes;
if (!f_release || !f_retain || !f_count || !f_create_bytes || !f_create_chars || !f_get_len || !f_get_bytes) return __LINE__;
"#
    ));
    for name in [
        "kCFAllocatorDefault",
        "CFRelease",
        "CFRetain",
        "CFGetRetainCount",
        "CFStringCreateWithBytes",
        "CFStringCreateWithCharacters",
        "CFStringGetLength",
        "CFStringGetBytes",
    ] {
        source.push_str(&format!(
            "if (!dlsym(RTLD_DEFAULT, \"{name}\")) return __LINE__;\n"
        ));
    }
    source.push_str("return 0;\n}\n");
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
            "CoreFoundation",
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
fn round_trip_empty_nul_hangul_and_non_bmp() {
    let empty = CfString::new("").unwrap();
    assert_eq!(empty.to_utf8(0), Ok(String::new()));
    assert_eq!(empty.to_utf8(MAX_STRING_BYTES), Ok(String::new()));

    let samples = [
        "",
        "\0",
        "a\0b",
        "\0a\0\0b\0",
        "한\0글\0\u{1F980}",
        "가나다라마바사 한글 조합 힣ㄱㄴㄷ",
        "\u{1100}\u{1161}\u{11A8}",
        "\u{1F980}",
        "A한\u{1F600}\u{10FFFF}B",
        "\u{10000}\u{1D11E}\u{1F469}\u{200D}\u{1F4BB}",
        "\u{D7FF}\u{E000}\u{FEFF}abc\u{FFFF}",
        "éΩ",
    ];
    for sample in samples {
        let cf = CfString::new(sample).unwrap();
        assert_eq!(cf.to_utf8(sample.len()), Ok(sample.to_owned()));
        assert_eq!(cf.to_utf8(MAX_STRING_BYTES), Ok(sample.to_owned()));
    }
}

#[test]
fn unpaired_surrogates_rejected_and_valid_pairs_accepted() {
    let invalid: &[&[u16]] = &[
        &[0xD800],
        &[0xDBFF],
        &[0xDC00],
        &[0xDFFF],
        &[0xD800, b'a' as u16],
        &[b'a' as u16, 0xD83D],
        &[b'a' as u16, 0xDE00, b'b' as u16],
        &[0xDC00, 0xD800],
        &[0xD83D, 0xD83D, 0xDE00],
        &[0xD83D, 0xDE00, 0xDE00],
        &[0xAC00, 0xD800, 0xAC01],
    ];
    for units in invalid {
        let cf = from_utf16(units).unwrap();
        assert_eq!(
            cf.to_utf8(MAX_STRING_BYTES),
            Err(Error::Invalid("cf string")),
            "{units:04X?}"
        );
    }

    let valid: &[(&[u16], &str)] = &[
        (&[], ""),
        (&[0xD83D, 0xDE00], "\u{1F600}"),
        (&[0xD800, 0xDC00], "\u{10000}"),
        (&[0xDBFF, 0xDFFF], "\u{10FFFF}"),
        (&[0xD7FF, 0xE000], "\u{D7FF}\u{E000}"),
        (&[0xAC00, 0x0000, 0xD83E, 0xDD80], "가\0\u{1F980}"),
    ];
    for (units, expected) in valid {
        let cf = from_utf16(units).unwrap();
        assert_eq!(cf.to_utf8(MAX_STRING_BYTES), Ok((*expected).to_owned()));
    }
}

#[test]
fn four_mib_exact_succeeds_and_over_by_one_rejects_before_copy() {
    let exact_ascii = "a".repeat(MAX_STRING_BYTES);
    let cf_ascii = CfString::new(&exact_ascii).unwrap();
    assert_eq!(cf_ascii.to_utf8(MAX_STRING_BYTES).unwrap(), exact_ascii);

    let mut exact_hangul = "가".repeat(MAX_STRING_BYTES / 3);
    exact_hangul.push('a');
    assert_eq!(exact_hangul.len(), MAX_STRING_BYTES);
    let cf_hangul = CfString::new(&exact_hangul).unwrap();
    assert_eq!(cf_hangul.to_utf8(MAX_STRING_BYTES).unwrap(), exact_hangul);

    let exact_non_bmp = "\u{1F980}".repeat(MAX_STRING_BYTES / 4);
    assert_eq!(exact_non_bmp.len(), MAX_STRING_BYTES);
    let cf_non_bmp = CfString::new(&exact_non_bmp).unwrap();
    assert_eq!(cf_non_bmp.to_utf8(MAX_STRING_BYTES).unwrap(), exact_non_bmp);

    let over_ascii = "a".repeat(MAX_STRING_BYTES + 1);
    assert_eq!(
        CfString::new(&over_ascii).err(),
        Some(Error::Limit("cf string"))
    );

    let create_calls = Cell::new(0usize);
    assert_eq!(
        create_bytes(over_ascii.as_bytes(), |_| {
            create_calls.set(create_calls.get() + 1);
            Ok(())
        }),
        Err(Error::Limit("cf string"))
    );
    assert_eq!(create_calls.get(), 0);
    assert_eq!(
        create_bytes(exact_ascii.as_bytes(), |checked| {
            create_calls.set(create_calls.get() + 1);
            assert_eq!(checked.len(), MAX_STRING_BYTES);
            Ok(())
        }),
        Ok(())
    );
    assert_eq!(create_calls.get(), 1);

    let over_u16_units = vec![b'a' as u16; MAX_STRING_BYTES + 1];
    let cf_over_u16 = from_utf16(&over_u16_units).unwrap();
    assert_eq!(
        cf_over_u16.to_utf8(MAX_STRING_BYTES),
        Err(Error::Limit("cf string"))
    );

    let mut over_mb_units = vec![0xAC00u16; MAX_STRING_BYTES / 3];
    over_mb_units.push(b'a' as u16);
    let cf_exact_mb = from_utf16(&over_mb_units).unwrap();
    assert_eq!(cf_exact_mb.to_utf8(MAX_STRING_BYTES).unwrap(), exact_hangul);
    over_mb_units.push(b'a' as u16);
    let cf_over_mb = from_utf16(&over_mb_units).unwrap();
    assert_eq!(
        cf_over_mb.to_utf8(MAX_STRING_BYTES),
        Err(Error::Limit("cf string"))
    );

    let hangul_one = CfString::new("가").unwrap();
    assert_eq!(hangul_one.to_utf8(3), Ok("가".to_owned()));
    assert_eq!(hangul_one.to_utf8(2), Err(Error::Limit("cf string")));
    assert_eq!(hangul_one.to_utf8(0), Err(Error::Limit("cf string")));
    assert_eq!(
        hangul_one.to_utf8(MAX_STRING_BYTES + 1),
        Err(Error::Limit("cf string"))
    );

    let empty = CfString::new("").unwrap();
    assert_eq!(
        empty.to_utf8(MAX_STRING_BYTES + 1),
        Err(Error::Limit("cf string"))
    );

    let two_ascii = CfString::new("ab").unwrap();
    assert_eq!(two_ascii.to_utf8(2), Ok("ab".to_owned()));
    assert_eq!(two_ascii.to_utf8(1), Err(Error::Limit("cf string")));
}

#[test]
fn decode_utf8_skips_copy_on_limit_and_verifies_consistency() {
    let run = |max: usize,
               u16_len: CFIndex,
               measure: (CFIndex, CFIndex),
               copy: (CFIndex, CFIndex, &[u8])| {
        let len_calls = Cell::new(0usize);
        let measure_calls = Cell::new(0usize);
        let copy_calls = Cell::new(0usize);
        let result = decode_utf8(
            max,
            || {
                len_calls.set(len_calls.get() + 1);
                u16_len
            },
            |range, buf, used| {
                assert_eq!(
                    range,
                    CFRange {
                        location: 0,
                        length: u16_len
                    }
                );
                match buf {
                    None => {
                        measure_calls.set(measure_calls.get() + 1);
                        *used = measure.1;
                        measure.0
                    }
                    Some(slice) => {
                        copy_calls.set(copy_calls.get() + 1);
                        let n = slice.len().min(copy.2.len());
                        slice[..n].copy_from_slice(&copy.2[..n]);
                        *used = copy.1;
                        copy.0
                    }
                }
            },
        );
        (
            result,
            len_calls.get(),
            measure_calls.get(),
            copy_calls.get(),
        )
    };

    assert_eq!(
        run(MAX_STRING_BYTES + 1, 1, (1, 1), (1, 1, b"a")),
        (Err(Error::Limit("cf string")), 0, 0, 0)
    );
    assert_eq!(
        run(
            MAX_STRING_BYTES,
            (MAX_STRING_BYTES + 1) as CFIndex,
            (0, 0),
            (0, 0, b"")
        ),
        (Err(Error::Limit("cf string")), 1, 0, 0)
    );
    assert_eq!(
        run(
            MAX_STRING_BYTES,
            (MAX_STRING_BYTES / 3 + 2) as CFIndex,
            (
                (MAX_STRING_BYTES / 3 + 2) as CFIndex,
                (MAX_STRING_BYTES + 1) as CFIndex
            ),
            (0, 0, b"")
        ),
        (Err(Error::Limit("cf string")), 1, 1, 0)
    );
    assert_eq!(
        run(10, 3, (2, 2), (0, 0, b"")),
        (Err(Error::Invalid("cf string")), 1, 1, 0)
    );
    assert_eq!(
        run(10, -1, (0, 0), (0, 0, b"")),
        (Err(Error::Framework("CFStringGetLength")), 1, 0, 0)
    );
    assert_eq!(
        run(10, 2, (-1, 2), (0, 0, b"")),
        (Err(Error::Framework("CFStringGetBytes")), 1, 1, 0)
    );
    assert_eq!(
        run(10, 2, (3, 2), (0, 0, b"")),
        (Err(Error::Framework("CFStringGetBytes")), 1, 1, 0)
    );
    assert_eq!(
        run(10, 2, (2, 1), (0, 0, b"")),
        (Err(Error::Framework("CFStringGetBytes")), 1, 1, 0)
    );
    assert_eq!(
        run(10, 2, (2, -1), (0, 0, b"")),
        (Err(Error::Framework("CFStringGetBytes")), 1, 1, 0)
    );
    assert_eq!(
        run(10, 2, (2, 2), (1, 2, b"ab")),
        (Err(Error::Framework("CFStringGetBytes")), 1, 1, 1)
    );
    assert_eq!(
        run(10, 2, (2, 2), (2, 1, b"ab")),
        (Err(Error::Framework("CFStringGetBytes")), 1, 1, 1)
    );
    assert_eq!(
        run(10, 1, (1, 1), (1, 1, &[0xFF])),
        (Err(Error::Invalid("cf string")), 1, 1, 1)
    );
    assert_eq!(
        run(3, 1, (1, 3), (1, 3, "가".as_bytes())),
        (Ok("가".to_owned()), 1, 1, 1)
    );
}

#[test]
fn null_never_released_and_ownership_lifecycle() {
    let releases = AtomicUsize::new(0);
    let raw_tracked = (&raw const releases).cast::<c_void>();

    let null_create = unsafe { Cf::<TrackedRelease>::from_create(ptr::null(), "CGCreate") };
    assert_eq!(null_create.err(), Some(Error::Framework("CGCreate")));
    assert_eq!(releases.load(Ordering::Relaxed), 0);

    let null_get = unsafe { CfRef::<TrackedRelease>::from_get(ptr::null(), "CGGet") };
    assert_eq!(null_get.err(), Some(Error::Framework("CGGet")));
    assert_eq!(releases.load(Ordering::Relaxed), 0);

    assert!(!std::mem::needs_drop::<CfRef<'_, TrackedRelease>>());
    assert!(std::mem::needs_drop::<Cf<TrackedRelease>>());
    assert!(std::mem::needs_drop::<CfString>());

    {
        let borrowed = unsafe { CfRef::<TrackedRelease>::from_get(raw_tracked, "CGGet") }.unwrap();
        assert_eq!(borrowed.0.as_ptr(), raw_tracked.cast_mut());
    }
    assert_eq!(releases.load(Ordering::Relaxed), 0);

    let owned = unsafe { Cf::<TrackedRelease>::from_create(raw_tracked, "CGCreate") }.unwrap();
    assert_eq!(releases.load(Ordering::Relaxed), 0);
    drop(owned);
    assert_eq!(releases.load(Ordering::Relaxed), 1);

    assert_eq!(
        CfString::from_utf8_bytes(&[0xFF, 0xFE]).err(),
        Some(Error::Framework("CFStringCreateWithBytes"))
    );

    let text = "kestrel-cf-ownership-한글-\u{1F980}-0123456789";
    let cf = CfString::new(text).unwrap();
    let ptr = cf.0.0;
    let mut slot = ptr::null_mut();
    let weak = unsafe { objc_initWeak(&mut slot, ptr) };
    assert_eq!(weak, ptr.as_ptr());
    assert_eq!(retain_count(ptr), 1);

    let extended = {
        let got = unsafe { CfRef::<CfStringTag>::from_get(ptr.as_ptr(), "CFGet") }.unwrap();
        assert_eq!(retain_count(ptr), 1);
        assert_eq!(got.to_utf8(MAX_STRING_BYTES).unwrap(), text);
        let extended = got.retain().unwrap();
        assert_eq!(retain_count(ptr), 2);
        extended
    };
    assert_eq!(retain_count(ptr), 2);

    let ns = cf.as_nsstring();
    assert_eq!(retain_count(ptr), 2);
    let back = CfRef::from_nsstring(&ns);
    assert_eq!(retain_count(ptr), 2);
    assert_eq!(back.to_utf8(MAX_STRING_BYTES).unwrap(), text);

    let owned_ns: Owned<NsString> = ns.retain();
    assert_eq!(retain_count(ptr), 3);

    drop(cf);
    assert_eq!(retain_count(ptr), 2);
    drop(extended);
    assert_eq!(retain_count(ptr), 1);
    assert_eq!(
        CfRef::from_nsstring(&owned_ns.borrow())
            .to_utf8(MAX_STRING_BYTES)
            .unwrap(),
        text
    );

    let live = unsafe { objc_loadWeakRetained(&mut slot) };
    assert_eq!(live, ptr.as_ptr());
    drop(Owned::<NsString>(Id::new(live).unwrap(), PhantomData));
    drop(owned_ns);
    let dead = unsafe { objc_loadWeakRetained(&mut slot) };
    unsafe { objc_destroyWeak(&mut slot) };
    assert!(dead.is_null());
}
