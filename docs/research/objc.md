# macOS Objective-C 런타임 · AppKit FFI 세부 조사 (M2)

- 확인 날짜: 2026-12-20
- 대상 환경: macOS 27.2.1 (`sw_vers`), MacOSX.sdk 27.2 (`SDKSettings.json`), Apple Silicon `arm64` (`uname -m`), `rustc 1.97.1` (Rust 2024 에디션), `xcrun clang -arch arm64 -mmacosx-version-min=14.2`. Kestrel 최소 대상은 macOS 14.2 이상 Apple Silicon(`aarch64-apple-darwin`)뿐이다.
- 표기 규약: 헤더·라이브러리 경로는 `xcrun --show-sdk-path` 기준 상대 경로다(`*.framework/Headers/...`는 `System/Library/Frameworks/` 아래). 기본 조사(`docs/research/appkit.md`)와 겹치는 기초 내용은 다시 쓰지 않고 가리킨다. 외부 crate·C 심·`build.rs` 없이 `unsafe extern`과 `objc_msgSend` 함수 포인터 변환만 쓴다.

## 1. arm64 `objc_msgSend` 호출 규약과 기본 형

기본 호출 규약은 `docs/research/appkit.md` 1.2절을 따른다. arm64 전용 세부와 실측은 아래와 같다.

- **함수 포인터 변환 필수**: `objc_msgSend`와 `objc_msgSendSuper`는 헤더에 인자 없는 `void objc_msgSend(void)`로 선언되며(`usr/include/objc/message.h:59,63`), 호출 직전 대상 메서드의 정확한 고정 인자 `unsafe extern "C-unwind" fn(Id, Sel, ...) -> R`로 변환해 부른다. 가변 인자(`...`)로 선언해 부르면 arm64 Apple ABI에서 가변 인자가 스택으로 전달되어 즉시 UB다.
- **`_stret`·`_fpret`·`_fp2ret` 부재 이유**:
  - `usr/include/objc/message.h:119-126,158-160`에서 `objc_msgSend_stret`·`objc_msgSendSuper_stret`는 `OBJC_ARM64_UNAVAILABLE`이고, `objc_msgSend_fpret`는 arm에서 쓰지 않는다.
  - `usr/lib/libobjc.A.tbd:8-15` 실측 결과 `_objc_msgSend_stret`, `_objc_msgSendSuper_stret`, `_objc_msgSend_fpret`, `_objc_msgSend_fp2ret`는 `x86_64*` 대상에만 내보내지며 `arm64e-macos` 표에는 아예 없다.
  - AAPCS64는 간접 구조체 반환 주소를 `x8`로 넘겨 `x0`(`self`)·`x1`(`_cmd`)이 밀리지 않고, Apple arm64에서 `long double`은 80비트 x87이 아니라 8바이트 IEEE 754 `double`(`sizeof=8`, `@encode="D"`, C 탐침 실측)이므로 모든 반환 형에 `objc_msgSend` 하나만 쓴다.
- **arm64 구조체 인자·반환 ABI** (`xcrun clang -S -O2 -arch arm64 -mmacosx-version-min=14.2` 실측 및 `rustc --edition 2024 -O` 왕복 실측):
  - `CGPoint`(16B, `f64×2` HFA): 반환·인자 모두 부동소수 레지스터 `d0..d1`, `objc_msgSend`로 바로 점프.
  - `CGRect`(32B, `f64×4` HFA): 반환·인자 모두 `d0..d3`, `objc_msgSend`로 바로 점프(`NSValue valueWithRect:`/`rectValue` 왕복 일치).
  - `NSRange`(16B, `u64×2`): 반환 `x0..x1`, 인자 `x2..x3`, `objc_msgSend`로 바로 점프(`NSValue valueWithRange:`/`rangeValue` 왕복 일치).
  - `CGAffineTransform`(48B, `f64×6`): AAPCS64 HFA 상한(4개)을 넘어 HFA가 아니다. 반환은 호출자가 확보한 버퍼 주소를 `x8`로 넘기고, 인자는 스택 복사본의 주소를 `x2`로 넘긴다(`CGAffineTransformMake`/`Concat` 실측 일치).
  - **`nil` 수신자의 간접 반환 함정(실측)**: `clang -S -O2`는 `CGAffineTransform` 반환 호출 앞에 `cbz x0` 분기를 넣어 `self == nil`이면 호출자가 직접 `[x8..x8+48]`을 0으로 채우게 만든다. Rust에서 `nil` 수신자에 `objc_msgSend`를 직접 부르는 탐침을 돌린 결과 `objc_msgSend`는 `[x8]`을 0으로 지우지 않아 직전 센티넬 값 `(1.0..6.0)`이 그대로 남았다. 따라서 `kestrel-sys`는 수신자 `NonNull`을 강제하고, `nil` 허용 래퍼를 둘 때는 호출 전에 Rust에서 분기해야 한다.

| Objective-C/CF 형 | 크기/정렬(B) | `@encode` | Rust 형 | 출처 |
|---|---|---|---|---|
| `BOOL` (`__OBJC_BOOL_IS_BOOL=1`) | 1 / 1 | `B` | `bool` | `usr/include/objc/objc.h:68-85`, C 탐침 |
| `Boolean` (CoreFoundation) | 1 / 1 | `C` | `u8` | `CoreFoundation.framework/Headers/CFBase.h`, C 탐침 |
| `CGFloat` | 8 / 8 | `d` | `f64` | `CoreFoundation.framework/Headers/CFCGTypes.h:30,45` |
| `NSInteger` / `CFIndex` | 8 / 8 | `q` | `isize` (`i64`) | `usr/include/objc/NSObjCRuntime.h:13`, `CFBase.h:565` |
| `NSUInteger` | 8 / 8 | `Q` | `usize` (`u64`) | `usr/include/objc/NSObjCRuntime.h:14` |
| `CFStringEncoding` | 4 / 4 | `I` | `u32` | `CFString.h`, C 탐침 |
| `unichar` | 2 / 2 | `S` | `u16` | `Foundation.framework/Headers/NSString.h`, C 탐침 |
| `id` / `SEL` / `Class` / `void *` | 8 / 8 | `@` / `:` / `#` / `^v` | `*mut c_void` | `usr/include/objc/objc.h`, C 탐침 |

## 2. 구조체 배치와 `NSNotFound`

`xcrun clang -arch arm64 -mmacosx-version-min=14.2`로 `sizeof`·`_Alignof`·`offsetof`·`@encode`를 실측했다. `NSPoint`·`NSSize`·`NSRect`는 각각 `CGPoint`·`CGSize`·`CGRect`의 `typedef`다(`Foundation.framework/Headers/NSGeometry.h:28,42,52`). 모두 `#[repr(C)]`로 정의한다.

| 구조체 | 크기/정렬(B) | 필드 오프셋(B) | `@encode` | SDK 헤더 |
|---|---|---|---|---|
| `CGPoint` (`NSPoint`) | 16 / 8 | `x:0`, `y:8` | `{CGPoint=dd}` | `CoreFoundation.framework/Headers/CFCGTypes.h:51-55` |
| `CGSize` (`NSSize`) | 16 / 8 | `width:0`, `height:8` | `{CGSize=dd}` | `CoreFoundation.framework/Headers/CFCGTypes.h:59-63` |
| `CGRect` (`NSRect`) | 32 / 8 | `origin:0` (`x:0`, `y:8`), `size:16` (`width:16`, `height:24`) | `{CGRect={CGPoint=dd}{CGSize=dd}}` | `CoreFoundation.framework/Headers/CFCGTypes.h:77-81` |
| `NSRange` | 16 / 8 | `location:0`, `length:8` | `{_NSRange=QQ}` | `Foundation.framework/Headers/NSRange.h:13-16` |
| `CFRange` | 16 / 8 | `location:0`, `length:8` | `{?=qq}` | `CoreFoundation.framework/Headers/CFBase.h:595-599` |
| `CGAffineTransform` | 48 / 8 | `a:0`, `b:8`, `c:16`, `d:24`, `tx:32`, `ty:40` | `{CGAffineTransform=dddddd}` | `CoreFoundation.framework/Headers/CFCGTypes.h:89-94`, `CoreGraphics.framework/Headers/CGAffineTransform.h:15-19` |
| `NSEdgeInsets` | 32 / 8 | `top:0`, `left:8`, `bottom:16`, `right:24` | `{NSEdgeInsets=dddd}` | `Foundation.framework/Headers/NSGeometry.h:141-150` |
| `objc_super` | 16 / 8 | `receiver:0`, `super_class:8` | `{objc_super=@#}` | `usr/include/objc/message.h:34-42` |

- **`NSNotFound`**: `NSIntegerMax = 9_223_372_036_854_775_807` (`0x7fff_ffff_ffff_ffff`, `isize::MAX as usize`, `Foundation.framework/Headers/NSObjCRuntime.h:790`, `usr/include/objc/NSObjCRuntime.h:20`).
- **`kCFNotFound`**: `-1` (`0xffff_ffff_ffff_ffff`, `CFIndex`, `CoreFoundation.framework/Headers/CFBase.h:592`). `NSNotFound`와 값이 다르므로 혼용하지 않는다.

## 3. 동적 클래스 등록과 Rust 상태 부착

기본 등록 절차는 `docs/research/appkit.md` 1.3절을 따른다.

```rust
#[link(name = "objc")]
unsafe extern "C" {
    fn objc_allocateClassPair(superclass: Class, name: *const c_char, extra_bytes: usize) -> Class;
    fn objc_registerClassPair(cls: Class);
    fn objc_disposeClassPair(cls: Class);
    fn class_addMethod(cls: Class, name: Sel, imp: Imp, types: *const c_char) -> bool;
    fn class_addIvar(cls: Class, name: *const c_char, size: usize, alignment: u8, types: *const c_char) -> bool;
    fn class_addProtocol(cls: Class, protocol: Protocol) -> bool;
    fn objc_getProtocol(name: *const c_char) -> Protocol;
    fn class_getInstanceVariable(cls: Class, name: *const c_char) -> Ivar;
    fn ivar_getOffset(v: Ivar) -> isize;
}
```

- **중복 등록과 동시성(실측)**: `objc_allocateClassPair`는 같은 이름으로 이미 **등록된** 클래스가 있을 때만 `NULL`을 돌려준다(`after_reg_null=true`). `objc_registerClassPair` 호출 전에는 같은 이름으로 두 번 불러도 비널이 나온다(`before_reg_null=false`, 미등록 쌍은 `objc_disposeClassPair`로 해제, `usr/include/objc/runtime.h:919,929,951`). 동적 클래스 생성은 `std::sync::OnceLock`으로 한 번만 수행한다.
- **형 부호화 문자열**: 반환 형 + `@:`(`self`, `_cmd`) + 인자 형 순으로 적는다. SDK의 `method_getTypeEncoding`은 레거시 프레임 크기·오프셋 숫자(`v48@0:8{CGRect=...}16`)를 포함하지만, 숫자를 뺀 짧은 표기(`v@:{CGRect={CGPoint=dd}{CGSize=dd}}`, `{CGRect={CGPoint=dd}{CGSize=dd}}@:{_NSRange=QQ}^{_NSRange=QQ}`)도 `class_addMethod`와 `NSMethodSignature`가 모두 수용함을 실측했다(`method_sig_no_offsets: drawRect=true firstRect=true`).
- **ivar와 프로토콜**: `class_addIvar`는 `objc_registerClassPair` 전에만 호출하며 `alignment`는 `log2(align)`(`align_of::<*mut c_void>().trailing_zeros() as u8 = 3`), 형은 `"^v"`다(`usr/include/objc/runtime.h:756-766`). `objc_getProtocol` + `class_addProtocol`을 빠뜨리면 `NSView.inputContext`가 `nil`이 됨을 실측했다(`ic_with=true`, `ic_without_null=true`).
- **Rust 상태 부착·해제(`dealloc`)**: `alloc`이 인스턴스 메모리를 0으로 초기화하므로 ivar 초기값은 `null`이다(실측 `ivar_init_zero=true`). 초기화 시 `Box::into_raw` 포인터를 `ivar_getOffset` 위치에 쓰고, `dealloc`(`"v@:"`)에서는 `ptr::replace(slot, ptr::null_mut())`로 꺼내 비널일 때만 `Box::from_raw`를 `drop`한 뒤 `ObjcSuper { receiver: this, super_class }`로 `objc_msgSendSuper`를 호출해 `[super dealloc]`을 실행한다(`usr/include/objc/message.h:34-42,63`, `usr/include/objc/NSObject.h:74`). 실측에서 `NSWindow`·`NSView` 해제 후 autorelease pool을 닫자 `Drop`이 정확히 1회 호출되었다(`dropped=1`).

## 4. 메모리 관리와 UTF-8 ↔ `NSString` 변환

- **Objective-C MRC 규칙**: `alloc`·`new`·`copy`·`mutableCopy` 접두사 메서드는 +1 소유권을 반환하므로 `objc_release`로 해제하고, 그 외 반환(+0 autoreleased)은 보관할 때 `objc_retain`한다(`docs/research/appkit.md` 1.4절, `usr/include/objc/NSObject.h:36-38,72-80`). `objc_autoreleasePoolPush`/`Pop`으로 풀 범위를 묶는다(`usr/lib/libobjc.A.tbd:71-72`). 실측에서 `objc_retain(null)`은 `null`을 돌려주고 `objc_release(null)`은 무해한 no-op이었다.
- **Core Foundation 규칙과 `NULL` 함정**: 함수 이름에 `Create`·`Copy`가 들어 있으면 +1 소유권(`CFRelease` 필수), `Get`이면 비소유(+0, 보관 시 `CFRetain`)다(`CoreFoundation.framework/Headers/CFBase.h:778-781`, Apple Core Foundation Memory Management Guide). Objective-C와 달리 **`CFRelease(NULL)`·`CFRetain(NULL)`은 즉시 프로세스를 중단**시키므로 `NonNull` RAII 래퍼(`Retained<T>`) 밖에서 직접 부르지 않는다.
- **`NSString` ↔ `CFString` 무비용 연결(toll-free bridging)**: `CFString`과 `NSString`은 동일 객체 레이아웃으로 포인터 캐스트만으로 오간다(`CoreFoundation.framework/Headers/CFString.h:30`, `Foundation.framework/Headers/NSString.h:152`). 탐침에서 `CFStringCreateWithBytes` 결과를 `objc_release`로, `-[NSString initWithBytes:length:encoding:]` 결과를 `CFRelease`로 교차 해제해도 정상 동작함을 확인했다.
- **UTF-8 ↔ `NSString` 변환(실측)**:

```rust
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFAllocatorDefault: CFAllocatorRef;
    fn CFRelease(cf: CFTypeRef);
    fn CFStringCreateWithBytes(
        alloc: CFAllocatorRef,
        bytes: *const u8,
        num_bytes: isize,
        encoding: u32,
        is_external: u8,
    ) -> CFStringRef;
    fn CFStringGetLength(s: CFStringRef) -> isize;
    fn CFStringGetBytes(
        s: CFStringRef,
        range: CFRange,
        encoding: u32,
        loss_byte: u8,
        is_external: u8,
        buffer: *mut u8,
        max_buf_len: isize,
        used_buf_len: *mut isize,
    ) -> isize;
}
```

  - **Rust `&str` → `NSString`/`CFString`**: `CFStringCreateWithBytes(kCFAllocatorDefault, ptr, len, kCFStringEncodingUTF8=0x0800_0100, 0)`(`CFString.h:113,186`) 또는 `-[NSString initWithBytes:length:encoding:]`(`NSUTF8StringEncoding=4`, `NSString.h:93,999`). 둘 다 중간 NUL 바이트를 보존하고 잘못된 UTF-8(`[0xff, 0xfe]`)에는 `NULL`/`nil`을 돌려준다(실측 `cf_bad_null=true`, `ns_bad_null=true`). `CFStringCreateWithBytes`는 `objc_msgSend`와 autorelease 풀 의존이 없어 `kestrel-sys` 기본 경로로 적합하다.
  - **`NSString`/`CFString` → Rust `String`**: `CFStringGetLength`로 UTF-16 길이를 얻은 뒤 `CFStringGetBytes`(1차 `buffer=null`로 바이트 수 측정 → 2차 버퍼에 복사, `loss_byte=0`, `is_external=0`, `CFString.h:266,327`)를 쓴다. 중간 NUL과 비-BMP 문자(`U+1F980`, 서로게이트 쌍 2단위)가 섞인 표본(UTF-16 길이 7)에서 왕복 일치했다(`cf_roundtrip=true`). 반면 `-[NSString UTF8String]`(`NSString.h:655`)은 C NUL 종단 내부 포인터라 중간 NUL에서 잘리고(`utf8string_len=1` 실측) 수명이 객체·풀에 묶이므로 쓰지 않는다.

## 5. 예외(`extern "C"` vs `extern "C-unwind"`)와 콜백 패닉 경계

`rustc --edition 2024 -O -D warnings`로 `extern "C"`와 `extern "C-unwind"`를 **별도 바이너리**로 분리해(같은 크레이트에 같은 `#[link_name = "objc_msgSend"]`를 중복 선언하면 심볼 속성이 충돌한다) 빈 `NSArray`의 `objectAtIndex:99`(`NSRangeException`)와 콜백 패닉을 실측했다.

| 실험 경우 | 종료 신호(코드) | Rust `Drop` 실행 | stderr 핵심 출력 |
|---|---|---|---|
| `extern "C"` `objc_msgSend` 직접·`catch_unwind` | `SIGABRT` (-6, 셸 134) | **미실행 (UB)** | `fatal runtime error: Rust cannot catch foreign exceptions, aborting` |
| `extern "C-unwind"` `objc_msgSend` 직접·`catch_unwind` | `SIGABRT` (-6) | **실행** | `DROP:...` 뒤 `fatal runtime error: Rust cannot catch foreign exceptions, aborting` |
| ObjC → `extern "C"` 콜백 → `C-unwind` 예외 | `SIGABRT` (-6) | **둘 다 실행** | `DROP:...` 둘 뒤 `panic in a function that cannot unwind` / `thread caused non-unwinding panic. aborting.` |
| ObjC → `extern "C-unwind"` 콜백 → `C-unwind` 예외 | `SIGABRT` (-6) | **둘 다 실행** | 콜백 밖으로 예외가 풀려 나감(호출자가 AppKit이면 삼켜질 위험) |
| ObjC → `extern "C"` 콜백 → Rust `panic!` | `SIGABRT` (-6) | **실행** | 패닉 메시지 + 역추적 뒤 `panic in a function that cannot unwind` / `aborting.` |
| ObjC → `extern "C"` 콜백 → `catch_unwind` + 기록 + `abort()` | `SIGABRT` (-6) | **실행** | 패닉 메시지 + 사용자 기록 줄 직후 즉시 `abort()` |

- **핵심 결론(`docs/PLAN.md` 3.7·T-16 부합)**:
  1. `objc_msgSend`·`objc_msgSendSuper`는 반드시 `extern "C-unwind"`로 선언한다. `extern "C"`는 LLVM에 `nounwind`를 알려 `Drop` 정리 코드를 생략하므로 예외 발생 시 UB다.
  2. 실측에서는 외래 예외로 `SIGABRT`가 발생했다. Rust의 `std::panic::catch_unwind` 계약상 외래 예외는 프로세스를 중단하거나 불투명한 `Err`를 반환할 수 있다. 어느 쪽인지에 의존하지 않고 `Err`이면 내용에 접근하거나 해제하기 전에 종료한다.
  3. AppKit이 호출하는 모든 Rust 콜백(`IMP`)은 **`extern "C"`**(절대 `C-unwind` 아님)로 선언하고 본문을 `std::panic::catch_unwind`로 감싸 실패 시 기록을 남기고 `std::process::abort()`를 호출한다. 이렇게 하면 Rust 패닉은 기록 후 중단되고, 내부 `C-unwind` 호출에서 올라온 Objective-C 예외도 `extern "C"` 경계에서 확실히 앱을 끝내 AppKit이 예외를 삼키고 손상된 상태로 계속 도는 일을 막는다.

## 6. 앱 시작(nib 없음)과 사건 고리

기본 흐름과 종료 시 `exit(0)` 주의사항은 `docs/research/appkit.md` 2.1·2.2·2.4절을 따른다.

- **nib 없는 기동 순서**:
  1. 메인 스레드에서 `+[NSApplication sharedApplication]` 호출(`AppKit.framework/Headers/NSApplication.h:198`).
  2. 대화형 창 실행이면 `setActivationPolicy:(NSApplicationActivationPolicyRegular=0)`을 부른다(`NSApplication.h:306`, `NSRunningApplication.h:35-42`). 번들 없는 실행 파일은 기본값이 `Prohibited(2)`이며, 탐침에서 이미 `Prohibited` 상태에 `setActivationPolicy:(2)`를 부르면 `NO`가 반환되었다(`pol_ok=false`). 따라서 `--render` 오프스크린 실행은 기본 정책을 그대로 둔다.
  3. 동적 `NSApplicationDelegate` 인스턴스를 만들어 `setDelegate:`로 붙인다(`NSApplication.h:199`). 주요 메서드의 arm64 형 부호화(`protocol_copyMethodDescriptionList` C 탐침 실측): `applicationWillFinishLaunching:`·`applicationDidFinishLaunching:`·`applicationWillTerminate:`는 `"v@:@"`(SDK `v24@0:8@16`), `applicationShouldTerminateAfterLastWindowClosed:`는 `"B@:@"`(SDK `B24@0:8@16`), `applicationShouldTerminate:`는 `"Q@:@"`(SDK `Q24@0:8@16`, 반환 `NSTerminateCancel=0`/`Now=1`/`Later=2`, `NSApplication.h:388-393,412,427,509-529`).
- **`run` 대 수동 사건 고리**:
  - `-[NSApplication run]`(`NSApplication.h:262`)은 내부에서 `finishLaunching`을 호출하고 이벤트마다 autorelease pool을 관리하며 메뉴 추적(`NSEventTrackingRunLoopMode`)·모달 패널(`NSModalPanelRunLoopMode`) 중첩 고리를 AppKit이 일관되게 처리한다. 단 `terminate:`가 `exit(0)`을 불러 `main`의 `Drop`이 돌지 않으므로 정리는 `applicationShouldTerminate:`/`applicationWillTerminate:`에서 끝낸다.
  - 수동 고리(`finishLaunching` → 매 회전 `objc_autoreleasePoolPush`/`Pop` 안에서 `nextEventMatchingMask:NSEventMaskAny untilDate: inMode:NSDefaultRunLoopMode dequeue:YES` → `sendEvent:` → `updateWindows`, `NSApplication.h:261,289,356,359`)는 `main` 제어권을 유지할 수 있으나 앱 시작·메뉴·모달 연동을 직접 맞춰야 한다. M2 기본 앱은 `[NSApp run]` + 대리자 방식을 쓴다.
- **macOS 14 활성화 API**: `activateIgnoringOtherApps:`와 `NSApplicationActivateIgnoringOtherApps`는 macOS 14에서 deprecated되어 효과가 없다(`NSApplication.h:222`, `NSRunningApplication.h:26`). 대신 `-[NSApplication activate]`(`NSApplication.h:236`, macOS 14.0+)를 쓴다. 다른 앱에서 포커스를 넘겨줄 때는 보내는 쪽이 `yieldActivationToApplication:`(`NSApplication.h:244`)을 먼저 부른다.

## 7. 창(`NSWindow`)과 사용자 정의 뷰(`NSView`)

- **창 생성과 `releasedWhenClosed`**: `-[NSWindow initWithContentRect:styleMask:backing:defer:]`(`AppKit.framework/Headers/NSWindow.h:293`)에 `backing = NSBackingStoreBuffered (2)`(`NSGraphics.h:99`), `defer = YES`를 넘긴다. 기본 `NSWindow`는 닫힐 때 스스로 한 번 `release`하므로 MRC 소유 래퍼와 이중 해제를 막기 위해 반드시 `setReleasedWhenClosed:NO`(`NSWindow.h:393`)를 설정한다.
- **`NSWindowStyleMask` 실측 값**(`NSWindow.h:54-68`): `Borderless=0`, `Titled=1`, `Closable=2`, `Miniaturizable=4`, `Resizable=8`, `UtilityWindow=16`, `DocModalWindow=64`, `NonactivatingPanel=128`, `UnifiedTitleAndToolbar=4096`, `HUDWindow=8192`, `FullScreen=16384`, `FullSizeContentView=32768`. Kestrel 기본 창은 `1|2|4|8` (`0xf`, 통합 제목 막대 필요 시 `| 0x8000`).
- **사용자 정의 `NSView` 메서드와 arm64 형 부호화**(`method_getTypeEncoding` C 탐침 실측, `AppKit.framework/Headers/NSView.h:118,141,206`, `AppKit.framework/Headers/NSResponder.h:30-46,106`):

| 셀렉터 | 등록용 부호화 | SDK 실측 부호화 | 역할 |
|---|---|---|---|
| `drawRect:` | `v@:{CGRect={CGPoint=dd}{CGSize=dd}}` | `v48@0:8{CGRect={CGPoint=dd}{CGSize=dd}}16` | 영역 다시 그리기 |
| `isFlipped` | `B@:` | `B16@0:8` | `true` 반환 시 좌상단 원점 |
| `acceptsFirstResponder` | `B@:` | `B16@0:8` | 키 포커스 수락 |
| `keyDown:` / `flagsChanged:` | `v@:@` | `v24@0:8@16` | 키보드·수정 키 입력 |
| `mouseDown:` / `mouseDragged:` / `mouseUp:` | `v@:@` | `v24@0:8@16` | 마우스 버튼·끌기 |
| `scrollWheel:` | `v@:@` | `v24@0:8@16` | 스크롤·트랙패드 |
| `viewDidChangeBackingProperties` | `v@:` | `v16@0:8` | Retina 배율·색공간 변경 통지 |
| `dealloc` | `v@:` | `v16@0:8` | Rust 상태 해제 후 `super` 호출 |

- **`drawRect:` 안의 `CGContextRef`**: `[[NSGraphicsContext currentContext] CGContext]`로 얻는다(`AppKit.framework/Headers/NSGraphicsContext.h:54,77`). `NS_RETURNS_INNER_POINTER`이므로 `CGContextRelease`를 부르지 않는다. 실측에서 `drawRect:` 밖의 `currentContext`는 `nil`(`gc_outside_null=true`), 안에서는 유효한 `CGContextRef`(`cg_nonnull=2`)가 반환되었다.
- **`backingScaleFactor`와 다시 그리기**: `-[NSWindow backingScaleFactor]`(`NSWindow.h:488`, 실측 `2.0`)와 `-[NSView convertRectToBacking:]`(`NSView.h:167`)으로 픽셀 배율을 구한다. 다시 그리기는 `-[NSView setNeedsDisplay:YES]`(`v20@0:8B16`) 또는 부분 영역 `-[NSView setNeedsDisplayInRect:]`(`v48@0:8{CGRect=...}16`, `NSView.h:186-187`)로 요청한다. 레이어 기반 뷰(`wantsLayer = YES`)는 `layerContentsRedrawPolicy = NSViewLayerContentsRedrawOnSetNeedsDisplay (1)`(`NSView.h:54,241,247`)를 지정한다. 오프스크린 캡처(`bitmapImageRepForCachingDisplayInRect:` + `cacheDisplayInRect:toBitmapImageRep:`, `NSView.h:209-210`, `docs/research/appkit.md` 7.1절) 탐침에서 레이어 기반 뷰의 `drawRect:`가 2회 호출되었으므로(`draws=2`) `drawRect:`는 상태 변경 없는 순수 그리기여야 한다.

## 8. `NSTextInputClient`와 한글 IME 흐름

역할 요약과 화면 좌표 변환은 `docs/research/appkit.md` 3.2절을 참조한다. `xcrun clang -arch arm64 -mmacosx-version-min=14.2` C 탐침의 `protocol_copyMethodDescriptionList`로 확인한 전체 메서드(필수 11개, 선택 10개)의 arm64 형 부호화는 아래와 같다(`AppKit.framework/Headers/NSTextInputClient.h:33-120`).

| 구분 | 셀렉터 | 등록용 부호화 | SDK 실측 부호화 |
|---|---|---|---|
| 필수 | `insertText:replacementRange:` | `v@:@{_NSRange=QQ}` | `v40@0:8@16{_NSRange=QQ}24` |
| 필수 | `doCommandBySelector:` | `v@::` | `v24@0:8:16` |
| 필수 | `setMarkedText:selectedRange:replacementRange:` | `v@:@{_NSRange=QQ}{_NSRange=QQ}` | `v56@0:8@16{_NSRange=QQ}24{_NSRange=QQ}40` |
| 필수 | `unmarkText` | `v@:` | `v16@0:8` |
| 필수 | `selectedRange` | `{_NSRange=QQ}@:` | `{_NSRange=QQ}16@0:8` |
| 필수 | `markedRange` | `{_NSRange=QQ}@:` | `{_NSRange=QQ}16@0:8` |
| 필수 | `hasMarkedText` | `B@:` | `B16@0:8` |
| 필수 | `attributedSubstringForProposedRange:actualRange:` | `@@:{_NSRange=QQ}^{_NSRange=QQ}` | `@40@0:8{_NSRange=QQ}16^{_NSRange=QQ}32` |
| 필수 | `validAttributesForMarkedText` | `@@:` | `@16@0:8` |
| 필수 | `firstRectForCharacterRange:actualRange:` | `{CGRect={CGPoint=dd}{CGSize=dd}}@:{_NSRange=QQ}^{_NSRange=QQ}` | `{CGRect={CGPoint=dd}{CGSize=dd}}40@0:8{_NSRange=QQ}16^{_NSRange=QQ}32` |
| 필수 | `characterIndexForPoint:` | `Q@:{CGPoint=dd}` | `Q32@0:8{CGPoint=dd}16` |
| 선택 | `attributedString` | `@@:` | `@16@0:8` |
| 선택 | `fractionOfDistanceThroughGlyphForPoint:` | `d@:{CGPoint=dd}` | `d32@0:8{CGPoint=dd}16` |
| 선택 | `baselineDeltaForCharacterAtIndex:` | `d@:Q` | `d24@0:8Q16` |
| 선택 | `windowLevel` / `preferredTextAccessoryPlacement` | `q@:` | `q16@0:8` |
| 선택 | `drawsVerticallyForCharacterAtIndex:` | `B@:Q` | `B24@0:8Q16` |
| 선택 | `unionRectInVisibleSelectedRange` / `documentVisibleRect` | `{CGRect={CGPoint=dd}{CGSize=dd}}@:` | `{CGRect={CGPoint=dd}{CGSize=dd}}16@0:8` |
| 선택 | `supportsAdaptiveImageGlyph` (macOS 15+) | `B@:` | `B16@0:8` |
| 선택 | `insertAdaptiveImageGlyph:replacementRange:` (macOS 15+) | `v@:@{_NSRange=QQ}` | `v40@0:8@16{_NSRange=QQ}24` |

- **`keyDown:` → `interpretKeyEvents:` 흐름**: `keyDown:`에서 앱 전역 `Cmd` 단축키를 먼저 거른 뒤, 텍스트 입력 이벤트는 `+[NSArray arrayWithObject:event]`로 감싸 `-[NSResponder interpretKeyEvents:]`(`NSResponder.h:110,143`)에 넘긴다(내부적으로 `-[NSTextInputContext handleEvent:]`, `NSTextInputContext.h:55`). `class_addProtocol`로 `NSTextInputClient`를 붙이지 않으면 `view.inputContext`가 `nil`이 되어 입력기가 붙지 않는다(실측 확인).
- **한글 조합 중 호출 순서(공식 헤더·문서 기준, 실화면 확인은 미검증)**:
  1. 조합 시작·갱신: 자모가 들어올 때마다 `setMarkedText:selectedRange:replacementRange:`가 호출된다(`NSTextInputClient.h:43-45`). `string`은 `NSString` 또는 `NSAttributedString` 모두 가능하므로 `isKindOfClass:`로 분기해 문자열을 뽑는다. `replacementRange.location == NSNotFound`이면 현재 marked 영역(없으면 선택 영역)을 대체하고, `selectedRange`는 새로 넣는 조합 문자열 시작 기준의 상대 범위다.
  2. 조합 확정: 다음 음절로 넘어가거나 공백·Enter·후보 선택 시 `insertText:replacementRange:`가 확정 글자를 넣고 marked 상태를 해제한다(`NSTextInputClient.h:37`, Apple `NSTextInputClient` 문서). 새 한글 자모로 이어지면 직후 `setMarkedText:`가 다시 오고, Enter·Backspace 같은 비문자 키는 `doCommandBySelector:`(`insertNewline:`, `deleteBackward:` 등, `NSResponder.h:224,244`)나 `unmarkText`로 전달된다.
  3. 외부 상태 변경: 마우스 클릭·스크롤·포커스 이동 시 `[[self inputContext] discardMarkedText]` 또는 `invalidateCharacterCoordinates`를 호출해 입력기 상태를 맞춘다(`NSTextInputContext.h:59-63`).
- **UTF-16 범위 규칙**: 모든 `NSRange`와 `characterIndexForPoint:` 인덱스는 UTF-16 코드 단위(`unichar`)다. 조합 중이 아닐 때 `markedRange`는 반드시 `{NSNotFound, 0}`을 반환하며, 문서의 UTF-8 바이트 오프셋 변환은 M1 `kestrel-text::utf16`으로 처리한다.

## 9. 메뉴·단축키·클립보드와 외부 상수 기호

기본 메뉴·클립보드 구조는 `docs/research/appkit.md` 4.1·4.2절을 따른다.

- **`NSMenu`·`NSMenuItem` 주의점**:
  - `-[NSMenu initWithTitle:]`에 `nil`을 넘기면 `NSException`이 발생한다(`AppKit.framework/Headers/NSMenu.h:58-60`). 빈 제목은 `""`을 넘긴다.
  - `-[NSMenuItem initWithTitle:action:keyEquivalent:]`(`NSMenuItem.h:52`)의 기본 `keyEquivalentModifierMask`를 실측한 결과 `"z"`, `"Z"`, `""` 세 경우 모두 `0x100000`(`NSEventModifierFlagCommand`)이었다. 대문자 `"Z"`를 주어도 마스크에 Shift 비트가 자동 설정되지 않으므로, 단축키 조합은 소문자 `keyEquivalent`와 명시적 `setKeyEquivalentModifierMask:`로 지정한다(`NSMenuItem.h:80-81`).
- **수정 키 마스크(`NSEventModifierFlags`, `NSEvent.h:167-178`, 실측)**: `CapsLock = 1<<16 (0x10000)`, `Shift = 1<<17 (0x20000)`, `Control = 1<<18 (0x40000)`, `Option = 1<<19 (0x80000)`, `Command = 1<<20 (0x100000)`, `NumericPad = 1<<21 (0x200000)`, `Help = 1<<22 (0x400000)`, `Function = 1<<23 (0x800000)`, `DeviceIndependentFlagsMask = 0xffff_0000`.
- **표준 편집·앱·창 메뉴 선택자**(`target = nil`로 리스폰더 체인 전달): 편집 `undo:`, `redo:`, `cut:`, `copy:`, `paste:`, `selectAll:`(`AppKit.framework/Headers/NSText.h:120-128`, `NSResponder.h:215`), 앱 `hide:`, `hideOtherApplications:`, `unhideAllApplications:`, `terminate:`(`NSApplication.h:201-203,257,272`), 창 `performClose:`, `performMiniaturize:`, `performZoom:`(`NSWindow.h:490-492`).
- **`NSPasteboard`와 외부 상수 기호 읽기**: `+[NSPasteboard generalPasteboard]` → 쓰기 전 `clearContents` → `setString:forType:` / 읽기 `stringForType:`(`AppKit.framework/Headers/NSPasteboard.h:24,159,178,233,239`). `NSPasteboardTypeString`이나 `NSDefaultRunLoopMode` 같은 `APPKIT_EXTERN`/`FOUNDATION_EXPORT` 상수는 **`NSString * const` 포인터를 담고 있는 전역 변수**이므로 Rust에서 `static`의 **값 자체**를 읽는다(주소를 취하지 않는다).

```rust
#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSPasteboardTypeString: Id;
}
```

  - 실측: `unsafe { NSPasteboardTypeString }` → `"public.utf8-plain-text"`, `unsafe { NSDefaultRunLoopMode }` → `"kCFRunLoopDefaultMode"`, `generalPasteboard.changeCount >= 0`.

## 10. 프레임워크 링크와 메인 스레드 규칙

- **링크 속성**(`otool -L` 실측): `#[link(name = "objc")]` → `libobjc.A.dylib`, `#[link(name = "CoreFoundation", kind = "framework")]`, `#[link(name = "CoreGraphics", kind = "framework")]`, `#[link(name = "Foundation", kind = "framework")]`, `#[link(name = "AppKit", kind = "framework")]`(조판은 `CoreText` 추가). `pthread_main_np`·`dispatch_async_f`·`_dispatch_main_q`는 기본 링크되는 `libSystem.B.dylib`에 있다.
- **메인 스레드 확인과 메인 큐 전달**:
  - `pthread_main_np() -> c_int`(`usr/include/pthread.h:539`): 메인 스레드 `1`, 작업자 스레드 `0`, 오류 `-1`(실측 `pthread_main=1`, `pthread_worker=0`). `objc_msgSend` 없이 즉시 확인하므로 `kestrel-sys` 진입점 단언에 쓴다.
  - 작업자 → 메인 큐 전달(`docs/research/appkit.md` 2.3절, `usr/include/dispatch/queue.h:279,599,628-630`): `dispatch_async_f(addr_of!(_dispatch_main_q), ctx, work)`. `_dispatch_main_q`는 `struct dispatch_queue_s` 심볼 자체이므로 `NSPasteboardTypeString`과 달리 **주소(`addr_of!`)**를 넘긴다(실측 `dispatch_on_main=1`).
- **메인 스레드 전용 API 대 스레드 안전 API**:
  - **메인 스레드 전용**(`NS_SWIFT_UI_ACTOR`, `NSResponder.h:20`, `NSApplication.h:196,412-529`, `NSMenu.h:260-296`, `NSView.h:179`): `NSApplication`, `NSWindow`, `NSView`(생성·계층·이벤트·`drawRect:`), `NSResponder`, `NSMenu`/`NSMenuItem`, `NSTextInputContext`, `NSOpenPanel`/`NSSavePanel`, `NSGraphicsContext.currentContext`. `NSPasteboard`도 macOS 15.4+ 접근 정책·UI 경고(`NSPasteboard.h:170`)와 경합을 피하기 위해 Kestrel에서는 메인 스레드 전용으로 제한한다.
  - **작업자 스레드 허용**: 불변 `NSString`/`CFString`·`NSArray`·`NSDictionary`, `NSValue`, 스레드별 독립 오프스크린 `CGContext`, `pthread_main_np`, `dispatch_async_f`, 스레드별 `objc_autoreleasePoolPush`/`Pop`.

## 11. M2 ABI 대조 목록

M1(`docs/spec/kestrel-sys.md` 1장)과 동일하게 `xcrun clang -arch arm64 -mmacosx-version-min=14.2 -Wall -Werror` C 탐침으로 아래 항목을 대조한다.

| 분류 | 항목 | SDK 헤더 상대 경로 | 실측 기대값 |
|---|---|---|---|
| 매크로·스칼라 | `__OBJC_BOOL_IS_BOOL`, `BOOL`, `Boolean`, `CGFloat`, `NSInteger`, `NSUInteger`, `CFIndex`, `CFStringEncoding`, `unichar` | `usr/include/objc/objc.h`, `usr/include/objc/NSObjCRuntime.h`, `CoreFoundation.framework/Headers/CFCGTypes.h`, `CoreFoundation.framework/Headers/CFBase.h`, `CoreFoundation.framework/Headers/CFString.h` | `1`, `1/1`, `1/1`, `8/8`, `8/8`, `8/8`, `8/8`, `4/4`, `2/2` |
| 구조체 | `CGPoint`, `CGSize`, `CGRect`, `NSRange`, `CFRange`, `CGAffineTransform`, `NSEdgeInsets`, `struct objc_super` | `CoreFoundation.framework/Headers/CFCGTypes.h`, `Foundation.framework/Headers/NSRange.h`, `CoreFoundation.framework/Headers/CFBase.h`, `CoreGraphics.framework/Headers/CGAffineTransform.h`, `Foundation.framework/Headers/NSGeometry.h`, `usr/include/objc/message.h` | 2장 표의 크기·정렬·전체 필드 오프셋 |
| 검색·인코딩 | `NSNotFound`, `kCFNotFound`, `NSUTF8StringEncoding`, `kCFStringEncodingUTF8` | `Foundation.framework/Headers/NSObjCRuntime.h`, `CoreFoundation.framework/Headers/CFBase.h`, `Foundation.framework/Headers/NSString.h`, `CoreFoundation.framework/Headers/CFString.h` | `0x7fff_ffff_ffff_ffff`, `-1`, `4`, `0x0800_0100` |
| 앱 정책·종료 | `NSApplicationActivationPolicy{Regular,Accessory,Prohibited}`, `NSTerminate{Cancel,Now,Later}` | `AppKit.framework/Headers/NSRunningApplication.h`, `AppKit.framework/Headers/NSApplication.h` | `0, 1, 2` / `0, 1, 2` |
| 창 스타일·저장 | `NSWindowStyleMask{Borderless,Titled,Closable,Miniaturizable,Resizable,UtilityWindow,DocModalWindow,NonactivatingPanel,UnifiedTitleAndToolbar,HUDWindow,FullScreen,FullSizeContentView}`, `NSBackingStoreBuffered` | `AppKit.framework/Headers/NSWindow.h`, `AppKit.framework/Headers/NSGraphics.h` | `0, 1, 2, 4, 8, 16, 64, 128, 4096, 8192, 16384, 32768` / `2` |
| 뷰 레이어 | `NSViewLayerContentsRedraw{Never,OnSetNeedsDisplay,DuringViewResize,BeforeViewResize,Crossfade}` | `AppKit.framework/Headers/NSView.h` | `0, 1, 2, 3, 4` |
| 이벤트·수정키 | `NSEventType{LeftMouseDown..ScrollWheel,ApplicationDefined}`, `NSEventMaskAny`, `NSEventModifierFlag{CapsLock..Function,DeviceIndependentFlagsMask}`, `NSEventPhase{None..MayBegin}` | `AppKit.framework/Headers/NSEvent.h` | `1,2,3,4,5,6,7,10,11,12,15,22`, `u64::MAX`, `1<<16..1<<23`, `0xffff_0000`, `0,1,2,4,8,16,32` |
| 모달 응답 | `NSModalResponse{OK,Cancel,Stop,Abort,Continue}` | `AppKit.framework/Headers/NSWindow.h`, `AppKit.framework/Headers/NSApplication.h` | `1, 0, -1000, -1001, -1002` |

## 12. Kestrel 적용 결론·위험·미검증

- **적용 결론**:
  1. `kestrel-sys`는 `objc_msgSend`/`objc_msgSendSuper`를 `extern "C-unwind"`로, 모든 등록 `IMP` 콜백을 `extern "C"` + `catch_unwind` + 기록 + `abort()`로 격리하고, `NonNull` 기반 `Retained<T>`·`AutoreleasePool`·`MainThreadToken`(`pthread_main_np() == 1`)·`OnceLock` 동적 클래스 빌더만 안전 API로 노출한다(T-15·T-16·T-24).
  2. 문자열 변환은 `CFStringCreateWithBytes` + 2단계 `CFStringGetBytes`로 NUL 손실과 풀 수명 의존을 없애고, `NSTextInputClient` 범위 변환은 M1 `kestrel-text::utf16`에 연결한다.
  3. 창은 `setReleasedWhenClosed:NO`와 `wantsLayer = YES` + `NSViewLayerContentsRedrawOnSetNeedsDisplay`로 고정하고, `drawRect:`는 멱등하게 만든다.
- **주요 위험**:
  - **`nil` 간접 구조체 반환 UB**: `CGAffineTransform` 등 16B 초과 비-HFA 반환을 `nil` 수신자에 직접 보내면 초기화되지 않은 스택이 반환된다. 수신자 `NonNull` 강제와 사전 검사로 차단한다.
  - **`CFRelease(NULL)`·`NSMenu initWithTitle:nil`·`NSWindow` 이중 해제**: `NonNull` 래퍼, 사전 비널 검사, `setReleasedWhenClosed:NO`로 차단한다.
  - **예외·패닉 경계 오선언**: `objc_msgSend`를 `extern "C"`로 두면 `Drop` 누락 UB, 콜백을 `C-unwind`로 두면 AppKit으로 예외 누출이 생긴다. lint와 ABI/예외 단위 시험으로 고정한다.
  - **동적 클래스 중복 등록 경합**: 등록 전 중복 호출은 `NULL`을 반환하지 않으므로 `OnceLock`으로 직렬화한다.
- **미검증 항목**:
  - 실화면 창에서의 한글 IME 조합 순서(`setMarkedText:`/`insertText:`/`unmarkText`), 후보창·한자창 화면 좌표(`firstRectForCharacterRange:`), 방향키·클릭 확정과 `discardMarkedText`.
  - macOS 14.2 실기 동작(본 조사는 macOS 27.2.1 환경에서 `-mmacosx-version-min=14.2`와 헤더 가용성 속성으로만 확인).
  - 실제 창 표시 환경의 `NSApplication.activate`, `setActivationPolicy:(Regular)`, `[NSApp run]` 종료 흐름 및 다중 모니터 `viewDidChangeBackingProperties`.
  - `NSPasteboard` 실쓰기·실읽기 및 macOS 15.4+ 클립보드 접근 경고(`accessBehavior`) 실기 동작.
