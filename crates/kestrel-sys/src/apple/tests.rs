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

#[test]
fn retained_across_pools_released_once() {
    let mut slot = ptr::null_mut();
    let owned = pool(|_| {
        with_rect(RECT, |value| {
            let weak = unsafe { objc_initWeak(&mut slot, value.0) };
            assert_eq!(weak, value.0.as_ptr());
            value.retain()
        })
        .unwrap()
    });
    assert_eq!(owned.borrow().rect(), RECT);
    let other = owned.borrow().retain();
    drop(owned);
    let live = unsafe { objc_loadWeakRetained(&mut slot) };
    assert_eq!(live, other.0.as_ptr());
    drop(Owned::<RectValue>(Id::new(live).unwrap(), PhantomData));
    drop(other);
    let dead = unsafe { objc_loadWeakRetained(&mut slot) };
    unsafe { objc_destroyWeak(&mut slot) };
    assert!(dead.is_null());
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
    let good = compile("value.retain()");
    assert!(
        good.status.success(),
        "{}",
        String::from_utf8_lossy(&good.stderr)
    );
    for bound in ["Send", "Sync"] {
        let bad = compile(&format!(
            "{{ fn require<T: {bound}>() {{}} require::<Pool>(); value.retain() }}"
        ));
        assert!(!bad.status.success());
        let diagnostics = String::from_utf8(bad.stderr).unwrap();
        assert!(diagnostics.contains(r#""code":"E0277""#), "{diagnostics}");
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
#import <objc/message.h>
#import <objc/runtime.h>
#import <dlfcn.h>
#import <stddef.h>
#import <stdio.h>
#import <string.h>
static int check(Method method,const char *expected){
 if(!method)return 1;
 const char *actual=method_getTypeEncoding(method);
 if(!strcmp(actual,expected))return 0;
 fprintf(stderr,"%s != %s\n",actual,expected);
 return 1;
}
int main(void){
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
    for name in [
        "objc_msgSend",
        "objc_msgSendSuper",
        "objc_getClass",
        "sel_registerName",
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
    source.push_str(r#"
Class value=[NSValue class];
return check(class_getClassMethod(value,@selector(valueWithRect:)),"@48@0:8{CGRect={CGPoint=dd}{CGSize=dd}}16")
 | check(class_getInstanceMethod(value,@selector(rectValue)),"{CGRect={CGPoint=dd}{CGSize=dd}}16@0:8")
 | check(class_getClassMethod(value,@selector(valueWithRange:)),"@32@0:8{_NSRange=QQ}16")
 | check(class_getInstanceMethod(value,@selector(rangeValue)),"{_NSRange=QQ}16@0:8")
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
