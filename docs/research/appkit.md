# macOS AppKit · Objective-C 런타임 FFI 조사

- 확인 날짜: 2026-12-16
- 대상 환경: macOS 27.2.1 (`sw_vers`), MacOSX.sdk 27.2 (`SDKSettings.json`), Apple Silicon `arm64` (`uname -m`), `rustc 1.97.1` (Rust 2024 에디션).
- 표기 규약: 헤더 경로는 `xcrun --show-sdk-path` 기준 상대 경로다(`*.framework/Headers/...`는 `System/Library/Frameworks/` 아래이며, 같은 절의 `NS*.h` 단축 표기는 해당 프레임워크의 `Headers/` 아래다). 외부 crate·`build.rs`·proc-macro 없이 `std`와 `#[link(...)]`만 사용하는 것을 전제한다.

## 1. Objective-C 런타임 FFI (`libobjc`)

### 1.1 링크와 기본 심볼

Rust 2024 에디션의 `unsafe extern "C"` 블록에 `#[link(name = "objc")]`와 프레임워크 `#[link(name = "AppKit", kind = "framework")]` 등을 선언하면 `build.rs`나 외부 crate 없이 `libobjc.A.dylib`·시스템 프레임워크에 직접 링크된다(`otool -L` 실측 확인).

```rust
#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Class;
    fn objc_getProtocol(name: *const c_char) -> Protocol;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
    fn objc_msgSendSuper();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSendSuper_stret();
    fn objc_allocateClassPair(superclass: Class, name: *const c_char, extra_bytes: usize) -> Class;
    fn objc_registerClassPair(cls: Class);
    fn class_addMethod(cls: Class, name: Sel, imp: Imp, types: *const c_char) -> ObjcBool;
    fn class_addProtocol(cls: Class, protocol: Protocol) -> ObjcBool;
    fn class_addIvar(
        cls: Class,
        name: *const c_char,
        size: usize,
        alignment: u8,
        types: *const c_char,
    ) -> ObjcBool;
    fn class_getInstanceVariable(cls: Class, name: *const c_char) -> Ivar;
    fn ivar_getOffset(v: Ivar) -> isize;
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
    fn objc_retain(obj: Id) -> Id;
    fn objc_release(obj: Id);
    fn objc_autorelease(obj: Id) -> Id;
}
```

- 출처: `usr/include/objc/objc.h:38-64,162`, `usr/include/objc/runtime.h:262,488,723,764,778,919,929,1133,1203`, `usr/include/objc/message.h:34-64,118-126`, `usr/lib/libobjc.A.tbd:71-72,114-115`.

### 1.2 호출 규약: 시그니처 변환, `BOOL`, 구조체, `objc_msgSend_stret`

- **함수 포인터 변환 필수**: `objc_msgSend`는 헤더에서 프로토타입 없는 `void objc_msgSend(void)`로 선언되며 호출 전에 반드시 대상 메서드의 정확한 고정 인자 `unsafe extern "C" fn(Id, Sel, ...) -> R`로 캐스트해야 한다(`usr/include/objc/message.h:52-60`). 가변 인자(`...`) 프로토타입으로 호출하면 arm64 Apple ABI에서 가변 인자는 스택으로, 고정 인자는 레지스터(`x0..x7`, `d0..d7`)로 전달되어 인자가 손상되고 즉시 미정의 동작이 된다(`https://developer.apple.com/documentation/xcode/writing-arm64-code-for-apple-platforms`).
- **`BOOL` ABI의 아키텍처 차이**: `usr/include/objc/objc.h:68-91`은 컴파일러 사전 정의 매크로 `__OBJC_BOOL_IS_BOOL`을 따른다. `clang -x objective-c -arch arm64|x86_64 -dM -E` 실측 결과 macOS에서 `arm64`는 `__OBJC_BOOL_IS_BOOL=1`(`typedef bool BOOL`, 인코딩 `"B"`), `x86_64`는 `__OBJC_BOOL_IS_BOOL=0`(`typedef signed char BOOL`, 인코딩 `"c"`)다. x86_64에서 Objective-C 메서드는 `0`/`1` 외의 0이 아닌 바이트를 `BOOL`로 반환할 수 있으므로 `i8`로 받아 `!= 0`으로 변환해야 Rust `bool`의 유효값 불변식을 깨지 않는다.
- **기하·범위 구조체 크기(LP64 공통)**: `CGFloat = f64`(`CoreFoundation.framework/Headers/CFCGTypes.h:29-45`), `NSInteger = isize`, `NSUInteger = usize`(`usr/include/objc/NSObjCRuntime.h:12-14`). `NSPoint`(`CGPoint`, 16B), `NSSize`(`CGSize`, 16B), `NSRange`(16B), `NSRect`(`CGRect`, 32B), `NSEdgeInsets`(32B)는 모두 `#[repr(C)]`로 매핑한다(`Foundation.framework/Headers/NSGeometry.h:28-52,141-150`, `Foundation.framework/Headers/NSRange.h:13-16`, `CoreGraphics.framework/Headers/CGGeometry.h:20-51`).
- **`objc_msgSend_stret`가 필요한 경우**:
  - **arm64**: `objc_msgSend_stret`·`objc_msgSendSuper_stret`는 `OBJC_ARM64_UNAVAILABLE`로 심볼 자체가 없다(`usr/include/objc/message.h:118-126`, `usr/include/objc/objc-api.h:196-199`). AAPCS64는 간접 반환 주소를 `x8`로 넘겨 `x0`(`self`)·`x1`(`SEL`)이 밀리지 않으므로 모든 구조체 반환에 `objc_msgSend`만 쓴다.
  - **x86_64**: System V AMD64 ABI에서 16바이트를 넘는 구조체 반환은 숨은 첫 인자 `%rdi`(`sret`)로 전달되어 `self`가 `%rsi`로 밀린다. 따라서 **`NSRect`(32B), `NSEdgeInsets`(32B), `CGAffineTransform`(48B) 등 16바이트 초과 구조체를 반환할 때만** `objc_msgSend_stret`(또는 `objc_msgSendSuper_stret`)를 써야 한다. 16바이트 이하(`NSPoint`, `NSSize`, `NSRange`) 반환과 구조체를 **인자**로 넘기는 호출(`drawRect:`, `initWithFrame:`)은 일반 `objc_msgSend`를 쓴다.
  - **부동소수점**: `float`/`double`(`CGFloat`) 반환은 arm64·x86_64 모두 `objc_msgSend`다. `objc_msgSend_fpret`는 x86_64 `long double` 전용, `objc_msgSend_fp2ret`는 x86_64 `_Complex long double` 전용이다(`usr/include/objc/message.h:158-165`).
  - **실측 확인**: `clang -S -O2 -arch arm64|x86_64`로 `retPoint`/`retSize`/`retRange`/`retRect`/`takeRect:`를 컴파일한 결과 arm64는 5개 모두 일반 디스패치, x86_64는 `retRect`만 `callq _objc_msgSend_stret`, 나머지 4개는 `_objc_msgSend`를 생성했다.

| 반환/인자 형태 | arm64 | x86_64 | 근거 |
|---|---|---|---|
| 포인터·정수·`BOOL`·`CGFloat` | `objc_msgSend` | `objc_msgSend` | `usr/include/objc/message.h:58-60,158-165` |
| `NSPoint`·`NSSize`·`NSRange` 반환 (16B) | `objc_msgSend` | `objc_msgSend` | `clang -S -O2 -arch arm64\|x86_64` |
| `NSRect`·`NSEdgeInsets` 반환 (32B) | `objc_msgSend` | `objc_msgSend_stret` | `usr/include/objc/message.h:118-126`, `clang -S -O2` |
| `NSRect`를 인자로 전달 | `objc_msgSend` | `objc_msgSend` | `clang -S -O2 -arch arm64\|x86_64` |

### 1.3 동적 하위 클래스 등록 (`NSView`, 델리게이트)

- 순서: `objc_allocateClassPair(superclass, name, 0)` → `class_addIvar` → `class_addMethod` → `class_addProtocol` → `objc_registerClassPair(cls)` (`usr/include/objc/runtime.h:723,764,778,912-930`).
- **Ivar 규칙**: `class_addIvar`는 반드시 `objc_registerClassPair` 이전에만 호출할 수 있고 메타클래스에는 쓸 수 없다. `alignment`는 바이트 수가 아니라 `log2(align)`(Rust `mem::align_of::<T>().trailing_zeros() as u8`)다(`usr/include/objc/runtime.h:756-766`). Rust 상태 포인터(`*mut State`)는 `size = size_of::<*mut c_void>()`, `alignment = align_of::<*mut c_void>().trailing_zeros() as u8`, 타입 인코딩 `"^v"`로 넣고, 메서드에서 `class_getInstanceVariable` + `ivar_getOffset`으로 오프셋을 더해 읽는다(`usr/include/objc/runtime.h:488,1133`). Objective-C 객체(`id`)를 저장하는 ivar는 오프셋 직접 접근 대신 `object_getIvar`·`object_setIvar`를 쓴다(`usr/include/objc/runtime.h:149,166,1129-1130`).
- **메서드 타입 인코딩**: 첫 문자가 반환 타입, 두·세 번째는 항상 `@:`(`id self, SEL _cmd`), 이어서 인자 타입을 적는다(`usr/include/objc/runtime.h:733-736`). 예: `drawRect:`는 `"v@:{CGRect={CGPoint=dd}{CGSize=dd}}"`, `isFlipped`는 arm64 `"B@:"` / x86_64 `"c@:"`.
- **프로토콜 등록**: `objc_getProtocol`로 얻은 `Protocol*`를 `class_addProtocol`로 붙인다. AppKit 링크 바이너리에서 실측한 결과 `NSTextInputClient`, `NSApplicationDelegate`, `NSWindowDelegate`, `NSDraggingDestination`, `NSAccessibility` 5개 모두 non-null로 조회되었다(7장 검증 로그). 특히 `NSTextInputClient`는 `class_addProtocol`이 빠지면 `NSView.inputContext`가 `nil`을 반환한다(3.2절).
- **`super` 호출**: `struct objc_super { receiver: Id, super_class: Class }`를 구성해 `objc_msgSendSuper`(x86_64 대용량 구조체 반환 시 `objc_msgSendSuper_stret`)를 호출한다(`usr/include/objc/message.h:34-42,62-64,123-126`). `dealloc`을 재정의해 Rust `Box` 상태를 해제할 때는 마지막에 반드시 `super`의 `dealloc`을 불러야 한다.

### 1.4 메모리 관리 (`autorelease pool`, `retain`/`release`)

- **Autorelease pool**: Clang `@autoreleasepool`이 생성하는 런타임 C 함수 `objc_autoreleasePoolPush() -> *mut c_void`와 `objc_autoreleasePoolPop(pool)`이 `libobjc.A.dylib`에 내보내져 있다(`usr/lib/libobjc.A.tbd:71-72`, `https://clang.llvm.org/docs/AutomaticReferenceCounting.html`). `[[NSAutoreleasePool alloc] init]` + `drain`보다 오버헤드가 작다(`Foundation.framework/Headers/NSAutoreleasePool.h:30-40`).
- **소유권(MRC) 규칙**: `alloc`, `new`, `copy`, `mutableCopy`로 시작하는 메서드가 반환한 객체는 호출자가 소유(+1)하므로 `objc_release`로 해제한다. 그 외 팩토리 메서드(`+[NSColor colorWith...]`, `+[NSDictionary dictionaryWith...]`, `bitmapImageRepForCachingDisplayInRect:` 등)는 autorelease(+0) 객체이므로 풀 밖으로 보관하려면 `objc_retain`한다(`usr/include/objc/NSObject.h:36-38,72-80`, `usr/lib/libobjc.A.tbd:71,114-115`).
- **예외 경계 주의**: 잘못된 selector나 금지된 `nil` 인자(`-[NSMenu initWithTitle:nil]` 등)로 Objective-C `NSException`이 던져지면 Rust `extern "C"` 경계에서 프로세스가 즉시 중단(abort)되거나 미정의 동작이 된다. 외부 입력은 FFI 호출 전에 Rust에서 검증해야 한다.

## 2. 앱 수명과 메인 스레드 연동

### 2.1 번들 없는 실행 파일 기동

- 일반 CLI 바이너리를 그대로 띄우면 기본 활성화 정책이 `NSApplicationActivationPolicyProhibited`(2) 상태라 메뉴바와 Dock에 나타나지 않고 정상적인 키 포커스를 받지 못한다.
- 메인 스레드에서 `[NSApplication sharedApplication]`을 부른 뒤 `setActivationPolicy:(NSApplicationActivationPolicyRegular)`(`0`)를 호출하고, 창을 표시할 때 `activate`(macOS 14+)로 활성화한다(`System/Library/Frameworks/AppKit.framework/Headers/NSApplication.h:198,222,236,301-306`, `NSRunningApplication.h:34-42`). `activateIgnoringOtherApps:`는 deprecated 표시가 붙어 있다(`NSApplication.h:222`).
- 오프스크린 렌더링·테스트처럼 화면에 창·Dock 아이콘을 띄우지 않을 때는 `NSApplicationActivationPolicyProhibited`(`2`)를 유지한다.

### 2.2 메인 스레드 런 루프

- 모든 AppKit UI 객체 조작은 메인 스레드(`NS_SWIFT_UI_ACTOR`)에서 수행해야 한다(`NSApplication.h:412-529`, `NSWindow.h:831-922`).
- **표준 방식**: 델리게이트(`NSApplicationDelegate`)를 붙이고 `[NSApp run]`을 호출한다(`NSApplication.h:199,262`). `run` 내부에서 `finishLaunching`이 돌며 `applicationWillFinishLaunching:`·`applicationDidFinishLaunching:`이 호출된다(`NSApplication.h:261,509-518`).
- **수동 펌핑**: `[NSApp finishLaunching]` 후 루프마다 `objc_autoreleasePoolPush`/`Pop`으로 감싸 `nextEventMatchingMask:untilDate:inMode:dequeue:` → `sendEvent:` → `updateWindows`를 호출할 수 있다(`NSApplication.h:261,289,356,359`).

### 2.3 다른 스레드에서 메인 스레드로 작업 넘기기 (블록 없음)

```rust
unsafe extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(
        queue: *const c_void,
        context: *mut c_void,
        work: unsafe extern "C" fn(*mut c_void),
    );
    fn dispatch_sync_f(
        queue: *const c_void,
        context: *mut c_void,
        work: unsafe extern "C" fn(*mut c_void),
    );
    fn dispatch_after_f(
        when: u64,
        queue: *const c_void,
        context: *mut c_void,
        work: unsafe extern "C" fn(*mut c_void),
    );
}
```

- **`dispatch_async_f` + `_dispatch_main_q`**: `dispatch_get_main_queue()`는 헤더의 `DISPATCH_INLINE` 함수여서 링크 심볼이 없다. 대신 내보내진 전역 심볼 `_dispatch_main_q`의 주소를 큐 인자로 넘긴다(`usr/include/dispatch/queue.h:279-280,352-353,599,625-631,1328`, `usr/lib/libSystem.B.tbd:840,869`). `std::thread`에서 `Box::into_raw`로 컨텍스트를 넘기고 메인 스레드 콜백에서 `Box::from_raw`로 회수하는 패턴이 블록 없이 동작함을 실측했다(7.2절). `dispatch_sync_f`는 메인 스레드에서 호출하면 교착된다(`usr/include/dispatch/queue.h:296-299`).
- **대안 `CFRunLoopSource`**: `CFRunLoopSourceCreate`로 버전 0 소스를 만들어 `CFRunLoopAddSource(CFRunLoopGetMain(), src, kCFRunLoopCommonModes)`로 등록하고, 워커 스레드에서 `CFRunLoopSourceSignal(src)` + `CFRunLoopWakeUp(main_rl)`을 호출한다(`System/Library/Frameworks/CoreFoundation.framework/Headers/CFRunLoop.h:54,60,77,85,128,134`). `kCFRunLoopCommonModes` 덕분에 메뉴 추적(`NSEventTrackingRunLoopMode`)이나 모달 패널(`NSModalPanelRunLoopMode`) 중에도 메인 스레드를 즉시 깨울 수 있다.
- **대안 `NSObject`**: `performSelectorOnMainThread:withObject:waitUntilDone:`도 블록 없이 쓸 수 있으나 ObjC 래퍼 객체가 필요하다(`Foundation.framework/Headers/NSThread.h:194-196`).
- 작업자 스레드는 Cocoa 객체를 건드리지 않고 순수 Rust I/O와 채널만 다룬 뒤 위 C API로 메인 스레드에 알림만 넘기는 구조가 안전하다(`Foundation.framework/Headers/NSAutoreleasePool.h:49`).

### 2.4 종료 처리

- `[NSApp terminate:sender]`는 `applicationShouldTerminate:`를 부른다(`NSApplication.h:272,412`). 반환값 `NSApplicationTerminateReply`는 `NSTerminateCancel = 0`, `NSTerminateNow = 1`, `NSTerminateLater = 2`(비동기 정리 후 `replyToApplicationShouldTerminate:` 호출)다(`NSApplication.h:314-315,389-393`).
- **`exit(0)` 주의**: `terminate:`가 종료를 확정하면 `applicationWillTerminate:`를 부른 뒤 `exit(0)`을 직접 호출해 `[NSApp run]`으로 돌아오지 않으므로 `main` 스택의 Rust `Drop`이 실행되지 않는다.
  - 대응 A: 데몬 연결 정리·창 상태 저장·파일 flush를 `applicationWillTerminate:`에서 완료한다(`NSApplication.h:529`).
  - 대응 B: `applicationShouldTerminate:`에서 `NSTerminateCancel`을 반환하고 `[NSApp stop:nil]`을 호출한 뒤 `NSEventTypeApplicationDefined`(15) 더미 이벤트를 `postEvent:atStart:YES`로 밀어 넣어 `[NSApp run]`이 정상 반환되게 한다(`NSApplication.h:264,357`, `NSEvent.h:39`).
- 마지막 창을 닫을 때 앱을 종료할지 여부는 `applicationShouldTerminateAfterLastWindowClosed:`로 결정한다(`NSApplication.h:427`). 창 닫기 확인은 `NSWindowDelegate.windowShouldClose:`와 `windowWillClose:`를 쓴다(`NSWindow.h:831,915`).

## 3. 입력과 한글 IME

### 3.1 키보드·마우스·스크롤·트랙패드

- **키보드(`NSResponder` / `NSEvent`)**:
  - 뷰가 `acceptsFirstResponder`에서 `YES`를 반환하고 `[window makeFirstResponder:view]`로 포커스를 받는다(`AppKit.framework/Headers/NSResponder.h:106-108`, `NSWindow.h:387`).
  - `keyDown:`, `keyUp:`, `flagsChanged:`를 재정의한다(`NSResponder.h:44-46`).
  - `NSEvent` 속성: `characters`, `charactersIgnoringModifiers`, `keyCode`(하드웨어 독립 키 코드), `modifierFlags`(`Shift=1<<17`, `Control=1<<18`, `Option=1<<19`, `Command=1<<20`, `Function=1<<23`, 장치 독립 마스크 `0xffff0000`) (`AppKit.framework/Headers/NSEvent.h:167-178,363-376`).
- **마우스**:
  - `mouseDown:`, `mouseUp:`, `mouseDragged:`, `rightMouseDown:`, `otherMouseDown:`, `mouseMoved:` (`NSResponder.h:30-37`).
  - `event.locationInWindow`는 창 좌하단 기준이므로 `-[NSView convertPoint:fromView:nil]`로 뷰 좌표로 변환한다(`NSEvent.h:337`, `NSView.h:149`). `clickCount`, `buttonNumber`로 더블클릭과 버튼을 구분한다(`NSEvent.h:329-330`).
  - 마우스 호버(`mouseMoved:`/`mouseEntered:`/`mouseExited:`)를 받으려면 `NSTrackingArea`(`NSTrackingMouseEnteredAndExited | NSTrackingMouseMoved | NSTrackingActiveInKeyWindow | NSTrackingInVisibleRect`)를 `addTrackingArea:`로 등록하고 `updateTrackingAreas`를 관리하거나 `window.acceptsMouseMovedEvents = YES`를 켠다(`AppKit.framework/Headers/NSTrackingArea.h:17-43`, `NSView.h:636,642`, `NSWindow.h:794`).
- **스크롤과 트랙패드 제스처**:
  - `scrollWheel:`에서 `event.hasPreciseScrollingDeltas`로 분기한다(`NSResponder.h:39`, `NSEvent.h:347-352`). `YES`(트랙패드·매직마우스)이면 `scrollingDeltaX`/`scrollingDeltaY`가 포인트 단위이므로 그대로 스크롤하고, `NO`(일반 휠)이면 줄·행 높이를 곱한다.
  - `event.phase`와 `event.momentumPhase`(`NSEventPhase`: `None=0`, `Began=1`, `Stationary=2`, `Changed=4`, `Ended=8`, `Cancelled=16`, `MayBegin=32`)로 손가락 접촉과 관성 스크롤을 구분한다(`NSEvent.h:215-223,356`).
  - 핀치 확대·축소·회전은 `magnifyWithEvent:`(`event.magnification`), `smartMagnifyWithEvent:`, `rotateWithEvent:`(`event.rotation`)를 구현한다(`NSResponder.h:52-58`, `NSEvent.h:421`).

### 3.2 한글 IME (`NSTextInputClient`)

- **프로토콜 적합성 필수**: `-[NSView inputContext]`는 수신자가 `NSTextInputClient` 프로토콜을 준수하지 않으면 `nil`을 반환한다(`AppKit.framework/Headers/NSView.h:342-344`). 동적 서브클래스에서는 반드시 `class_addProtocol(cls, objc_getProtocol("NSTextInputClient"))`를 호출해야 한다.
- **`interpretKeyEvents:` 경로**: `keyDown:`에서 앱 전역 Cmd 단축키 등을 먼저 거른 뒤, 텍스트 입력으로 처리할 이벤트는 `[self interpretKeyEvents:@[event]]`(또는 `[[self inputContext] handleEvent:event]`)로 넘긴다(`NSResponder.h:110,143`, `NSTextInputContext.h:55`). 입력기(한글 두벌식 등)가 이벤트를 해석한 뒤 아래 `NSTextInputClient` 메서드로 콜백한다.
- **`NSTextInputClient` 필수 메서드 11개**(`AppKit.framework/Headers/NSTextInputClient.h:33-77`, `https://developer.apple.com/documentation/appkit/nstextinputclient`):

| 메서드 | 시그니처 요약 | 한글 IME에서의 역할 |
|---|---|---|
| `insertText:replacementRange:` | `(Id, NSRange) -> ()` | 확정된 문자열 삽입(`NSString` 또는 `NSAttributedString` 모두 가능, `isKindOfClass:` 분기). `replacementRange.location == NSNotFound`이면 현재 marked/선택 영역을 대체하고 marked 상태를 해제 |
| `doCommandBySelector:` | `(Sel) -> ()` | 백스페이스·화살표·Enter 등 텍스트가 아닌 편집 명령(`deleteBackward:`, `insertNewline:` 등) 처리 |
| `setMarkedText:selectedRange:replacementRange:` | `(Id, NSRange, NSRange) -> ()` | 조합 중 글자(예: `ㅎ`→`하`→`한`) 갱신. `selectedRange`는 조합 문자열 내부 상대 범위. 조합 중 글자는 밑줄 등으로 시각 구분 렌더링 |
| `unmarkText` | `() -> ()` | 현재 조합 중 문자열을 확정 처리하고 표시 해제 |
| `selectedRange` | `() -> NSRange` | 문서 내 현재 선택 범위(UTF-16 오프셋·길이) |
| `markedRange` | `() -> NSRange` | 조합 중 범위. 조합 중이 아니면 `{NSNotFound, 0}`(`NSNotFound = NSIntegerMax = isize::MAX`, `Foundation.framework/Headers/NSObjCRuntime.h:790`) |
| `hasMarkedText` | `() -> ObjcBool` | 조합 중 문자열 존재 여부 |
| `attributedSubstringForProposedRange:actualRange:` | `(NSRange, *mut NSRange) -> Id` | 요청 범위의 `NSAttributedString`(없으면 `nil`). `actualRange`가 non-null이면 실제 반환 범위를 기록 |
| `validAttributesForMarkedText` | `() -> Id` | 지원하는 마크드 텍스트 속성 키 `NSArray`(최소 빈 배열 `@[]`) |
| `firstRectForCharacterRange:actualRange:` | `(NSRange, *mut NSRange) -> NSRect` | 후보창·한자 변환창이 붙을 사각형 반환(**화면 좌표계**) |
| `characterIndexForPoint:` | `(NSPoint) -> usize` | **화면 좌표** 점에 가장 가까운 문자 UTF-16 인덱스(`NSNotFound` 가능) |

- **`firstRectForCharacterRange:actualRange:` 좌표계와 주의점**:
  - 반환 `NSRect`와 `characterIndexForPoint:`의 입력 `NSPoint`는 모두 **화면 좌표계(주 디스플레이 좌하단 원점, +Y 위쪽)**다(`NSTextInputClient.h:71-77`).
  - 뷰 내부 좌표를 `-[NSView convertRect:toView:nil]`로 윈도우 좌표로 바꾼 뒤 `-[NSWindow convertRectToScreen:]`로 화면 좌표로 변환한다(`NSView.h:154`, `NSWindow.h:473`). `actualRange` 포인터가 non-null이면 실제 적용된 범위를 채워 준다.
  - x86_64에서는 이 메서드가 `NSRect`(32B)를 반환하므로 Objective-C 런타임이 `sret` ABI로 호출한다. Rust `unsafe extern "C" fn(Id, Sel, NSRange, *mut NSRange) -> NSRect`로 정의하면 컴파일러가 아키텍처별 반환 규약에 맞게 생성한다.
  - `NSRange`는 UTF-16 코드 단위(`unichar`)다. Kestrel 내부 편집기(UTF-8)와 변환할 때 한글 완성형(BMP 1단위)과 이모지 등 비-BMP 문자(서로게이트 쌍 2단위)를 정확히 매핑해야 한다.
  - 마우스 클릭·스크롤·포커스 전환으로 조합을 외부에서 끝내거나 커서 위치가 바뀌면 `[[self inputContext] discardMarkedText]` 또는 `invalidateCharacterCoordinates`를 호출해 OS 입력기 상태를 동기화한다(`AppKit.framework/Headers/NSTextInputContext.h:59-63`).

## 4. 그 밖의 AppKit 기능

### 4.1 메뉴와 단축키 (`NSMenu` · `NSMenuItem`)

- `NSApplication.mainMenu`에 최상위 `NSMenu`를 설정한다(`NSApplication.h:291`). 최상위 메뉴의 첫 번째 `NSMenuItem`의 `submenu`가 앱 메뉴가 되며, 해당 서브메뉴의 제목은 무시되고 앱/실행 파일 이름이 표시된다(`AppKit.framework/Headers/NSMenu.h:58-63`).
- 항목 생성: `-[NSMenuItem initWithTitle:action:keyEquivalent:]` 또는 `-[NSMenu addItemWithTitle:action:keyEquivalent:]`, 구분선은 `+[NSMenuItem separatorItem]`(`NSMenu.h:92-99`, `NSMenuItem.h:40,52`).
- 단축키 조합은 `keyEquivalent`(문자열, 예: `"q"`, `"k"`)과 `keyEquivalentModifierMask`(`NSEventModifierFlags`)로 지정한다(`NSMenuItem.h:80-81`). `target`을 `nil`로 두면 리스폰더 체인을 따라 활성 뷰·창·앱에 `action`이 전달된다(`NSMenuItem.h:114-115`).
- 표준 앱 메뉴(`terminate:`), 편집 메뉴(`copy:`, `paste:`, `selectAll:`, `undo:`), 창 메뉴(`NSApp.windowsMenu`), 도움말 메뉴(`NSApp.helpMenu`)를 구성해야 `Cmd+Q`, `Cmd+W`, `Cmd+C`/`V` 같은 표준 단축키가 동작한다(`NSApplication.h:296,372,538`).

### 4.2 클립보드 (`NSPasteboard`)

- `+[NSPasteboard generalPasteboard]`를 사용한다(`AppKit.framework/Headers/NSPasteboard.h:159`).
- **텍스트 쓰기**: `clearContents` 호출 후 `setString:forType:`에 전역 상수 `NSPasteboardTypeString`을 넘긴다(`NSPasteboard.h:24,178,233`).
- **텍스트·파일 읽기**: 텍스트는 `stringForType:NSPasteboardTypeString`(`NSPasteboard.h:239`), 파일 URL은 `readObjectsForClasses:@[NSURL.class] options:@{NSPasteboardURLReadingFileURLsOnlyKey: @YES}`로 읽는다(`NSPasteboard.h:39,146,190,455-460`). 변경 감지는 `changeCount`로 비교한다(`NSPasteboard.h:165`).

### 4.3 파일 열기 창 (`NSOpenPanel`, 블록 없음)

- `+[NSOpenPanel openPanel]`으로 매번 새 인스턴스를 만든다(`AppKit.framework/Headers/NSOpenPanel.h:20-22`).
- `canChooseFiles`, `canChooseDirectories`, `allowsMultipleSelection`, `directoryURL`을 설정한다(`NSOpenPanel.h:26-43`). macOS 27부터 `allowedContentTypes`를 설정하면 `canChooseFiles`·`canChooseDirectories`가 자동 갱신되므로 `allowedContentTypes` 이후에 설정하는 것이 안전하다(`NSOpenPanel.h:31-43`).
- **블록 없는 모달 실행**: `-[NSSavePanel runModal]`을 호출하면 블록 없이 동기적으로 `NSModalResponse`를 반환한다(`AppKit.framework/Headers/NSSavePanel.h:205-207`). 반환값이 `NSModalResponseOK`(`1`)이면 `URLs`에서 선택된 `NSURL` 배열을 읽는다(`NSWindow.h:71-72`, `NSOpenPanel.h:24`; 취소 `NSModalResponseCancel = 0`, 실패 `NSModalResponseAbort = -1001`, `NSApplication.h:123`). 창에 붙는 시트(`beginSheetModalForWindow:completionHandler:`)만 블록이 필요하다(`NSSavePanel.h:196`).

### 4.4 드래그 앤 드롭 (`NSDraggingDestination`)

- 대상 `NSView`에 `registerForDraggedTypes:@[NSPasteboardTypeFileURL, NSPasteboardTypeString]`을 호출한다(`NSView.h:501`, `NSPasteboard.h:24,39`).
- 뷰 서브클래스에 `NSDraggingDestination` 프로토콜 메서드 `draggingEntered:`, `draggingUpdated:`, `prepareForDragOperation:`, `performDragOperation:`, `concludeDragOperation:`을 추가한다(`AppKit.framework/Headers/NSDragging.h:117-124`).
- `draggingEntered:`/`draggingUpdated:`에서 `sender.draggingPasteboard`와 `draggingSourceOperationMask`를 검사해 `NSDragOperationCopy`(`1`)·`NSDragOperationMove`(`16`)·`NSDragOperationNone`(`0`)을 반환하고, `performDragOperation:`에서 실제 파일 URL·텍스트를 읽고 `YES`를 반환한다(`NSDragging.h:25-33,72-79`).

### 4.5 다크 모드·강조 색 (`NSAppearance` · `NSColor`)

- **다크 모드 판별**: `view.effectiveAppearance`(또는 `window`/`NSApp`)에 `bestMatchFromAppearancesWithNames:@[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]`를 호출해 현재 외관을 판정한다(고대비 변형도 함께 전달 가능; `AppKit.framework/Headers/NSAppearance.h:56,63-64,76-79,90`).
- **변경 감지**: `NSView`의 `viewDidChangeEffectiveAppearance`를 재정의하면 시스템·창 테마 전환 시 자동 호출된다(`NSView.h:381`). `drawRect:` 호출 전에는 AppKit이 `currentDrawingAppearance`를 자동 설정한다(`NSAppearance.h:25,32`).
- **강조 색**: `+[NSColor controlAccentColor]`를 얻은 뒤 반드시 `colorUsingColorSpace:[NSColorSpace sRGBColorSpace]`로 변환해 성분을 읽는다(`AppKit.framework/Headers/NSColor.h:17,146,161,279`, `NSColorSpace.h:52`). 카탈로그 색에 직접 `redComponent` 등을 부르면 `NSException`이 발생한다(`NSColor.h:146`). 강조 색 변경은 `NSNotificationCenter`의 `NSSystemColorsDidChangeNotification`으로 수신한다(`NSColor.h:471`).

### 4.6 Retina (`backingScaleFactor`)

- 현재 배율은 `window.backingScaleFactor` 또는 `screen.backingScaleFactor`로 읽고, 픽셀 단위 버퍼 크기는 `-[NSView convertRectToBacking:]`·`convertSizeToBacking:`으로 계산한다(`NSWindow.h:487-488`, `NSScreen.h:61`, `NSView.h:165-167`).
- 창이 다른 배율·색공간의 디스플레이로 옮겨 가면 `NSWindowDelegate.windowDidChangeBackingProperties:`(`NSWindowDidChangeBackingPropertiesNotification`)가 호출되므로 캐시·렌더 타깃을 갱신한다(`NSWindow.h:922,957-959`).

### 4.7 창 위치 복원

- **번들 앱 표준**: `-[NSWindow setFrameAutosaveName:]`는 `NSUserDefaults`에 창 위치·크기를 자동 저장·복원한다(`NSWindow.h:556-557`). 단 번들 ID(`CFBundleIdentifier`)가 없는 개발 실행 파일에서는 실행 파일명 도메인에 저장되어 불안정하거나 충돌할 수 있다.
- **자체 저장(번들 무관)**: `window.stringWithSavedFrame`은 현재 화면 배치를 포함한 문자열을 반환하고 `setFrameFromString:`으로 복원한다(`NSWindow.h:550-551`). Kestrel의 `~/.kestrel/` 설정 파일에 이 문자열을 저장하면 번들 유무와 무관하게 일관된 복원이 가능하다.

### 4.8 접근성 (사용자 정의 뷰 최소 `NSAccessibility`)

- 커스텀 렌더링 `NSView`는 기본 구현만으로는 VoiceOver·보조 기술에 빈 컨테이너로 보인다. 최소 노출을 위해 아래 프로토콜 메서드(`AppKit.framework/Headers/NSAccessibilityProtocols.h:237-410,723-756`, `NSAccessibility.h:53,57,134,185`)를 구현한다.
  - **컨테이너 뷰**: `isAccessibilityElement` (`NO` 또는 단일 위젯이면 `YES`), `accessibilityRole` (예: `NSAccessibilityGroupRole`·`NSAccessibilityTextAreaRole`), `accessibilityLabel`, `accessibilityFrame`(화면 좌표, `NSAccessibilityFrameInView(view, local_rect)` 사용), `accessibilityChildren`, `accessibilityHitTest:`, `accessibilityFocusedUIElement`.
  - **가상 자식 요소**: 뷰가 직접 그린 버튼·목록·편집기 영역은 `NSAccessibilityElement`(`+[NSAccessibilityElement accessibilityElementWithRole:frame:label:parent:]` + `accessibilityFrameInParentSpace`)로 만들어 **뷰가 수명 동안 소유(유지)**하며 `accessibilityChildren`으로 반환한다(`AppKit.framework/Headers/NSAccessibilityElement.h:13-26`).
  - **편집기 텍스트 영역**: `accessibilityValue`(문서 문자열), `accessibilitySelectedText`, `accessibilitySelectedTextRange`, `accessibilityFrameForRange:`를 추가한다(`NSAccessibilityProtocols.h:266,723-756`).
  - **알림**: 포커스·값·자식 변화 시 `NSAccessibilityPostNotification(element, notification)`을 호출한다(`NSAccessibility.h:168-185`).

## 5. 블록이 꼭 필요한 API, Clang Block ABI, 알림

### 5.1 블록이 필수인 주요 API

| 프레임워크·클래스 | 메서드 | 용도 | 출처 |
|---|---|---|---|
| `UNUserNotificationCenter` | `requestAuthorizationWithOptions:completionHandler:`, `addNotificationRequest:withCompletionHandler:`, `getNotificationSettingsWithCompletionHandler:` | 알림 권한·전송 완료 처리기 | `UserNotifications.framework/Headers/UNUserNotificationCenter.h:53,60,63` |
| `UNUserNotificationCenterDelegate` | `userNotificationCenter:willPresentNotification:withCompletionHandler:`, `didReceiveNotificationResponse:withCompletionHandler:` | OS가 넘긴 완료 블록을 앱이 호출 | `UNUserNotificationCenter.h:97,100` |
| `NSAppearance` | `performAsCurrentDrawingAppearance:` | 특정 외관으로 임시 색·그리기 해석 | `AppKit.framework/Headers/NSAppearance.h:36` |
| `NSSavePanel`/`NSOpenPanel` | `beginSheetModalForWindow:completionHandler:`, `beginWithCompletionHandler:` | 창 시트·비동기 파일 패널(`runModal`로 대체 가능) | `AppKit.framework/Headers/NSSavePanel.h:196,201` |
| `NSEvent` | `addLocalMonitorForEventsMatchingMask:handler:` | 로컬 이벤트 가로채기 | `AppKit.framework/Headers/NSEvent.h:554` |

### 5.2 Clang Block ABI 직접 구현

Clang Block Implementation Specification(`https://clang.llvm.org/docs/Block-ABI-Apple.html`)과 `usr/include/Block.h:31-45`, `usr/lib/libSystem.B.tbd:1314-1319`, 그리고 `clang -S -O2 -fobjc-arc -arch arm64` 실측 결과, 블록은 `#[repr(C)]` 구조체 두 개로 구성된다.

```rust
const BLOCK_HAS_COPY_DISPOSE: i32 = 1 << 25;
const BLOCK_IS_GLOBAL: i32 = 1 << 28;
const BLOCK_HAS_STRET: i32 = 1 << 29;
const BLOCK_HAS_SIGNATURE: i32 = 1 << 30;

#[repr(C)]
struct BlockDescriptor {
    reserved: usize,
    size: usize,
    copy_helper: unsafe extern "C" fn(*mut StackBlock, *const StackBlock),
    dispose_helper: unsafe extern "C" fn(*mut StackBlock),
    signature: *const c_char,
}

#[repr(C)]
struct StackBlock {
    isa: *const c_void,
    flags: i32,
    reserved: i32,
    invoke: unsafe extern "C" fn(*mut StackBlock),
    descriptor: *const BlockDescriptor,
    capture: *mut c_void,
}

unsafe extern "C" {
    static _NSConcreteGlobalBlock: *const c_void;
    static _NSConcreteStackBlock: *const c_void;
    fn _Block_copy(block: *const c_void) -> *mut c_void;
    fn _Block_release(block: *const c_void);
}
```

- **캡처 없는 글로벌 블록**: `isa = &_NSConcreteGlobalBlock`, `flags = BLOCK_IS_GLOBAL | BLOCK_HAS_SIGNATURE`(`0x50000000`), descriptor에서 `copy_helper`/`dispose_helper`를 생략한다. `_Block_copy`/`_Block_release`가 no-op이다.
- **상태를 캡처하는 블록**: `isa = &_NSConcreteStackBlock`, `flags = BLOCK_HAS_COPY_DISPOSE | BLOCK_HAS_SIGNATURE`로 만들고, 비동기 API가 내부적으로 `_Block_copy`할 때 힙으로 복제·소유권 유지가 되도록 `copy_helper`(예: `Arc::increment_strong_count`)와 `dispose_helper`(예: `Arc::decrement_strong_count`)를 반드시 둔다. `invoke`의 첫 인자는 항상 블록 자신(`*mut Block`)이다.
- **OS가 넘겨준 블록 호출**: `willPresentNotification:withCompletionHandler:`처럼 AppKit/UN이 블록을 인자로 줄 때는 `BlockHeader`에서 `invoke` 함수 포인터를 읽어 `(invoke)(block_ptr, arg)` 형태로 직접 호출한다.
- **실측 검증**: 7.2절 프로브에서 캡처 `StackBlock`을 `_Block_copy`해 `-[NSAppearance performAsCurrentDrawingAppearance:]`에 넘기고 `_Block_release`한 결과 `copied=1 invoked=1 disposed=1`을 확인했다.

### 5.3 알림: 번들·서명 요구와 `osascript` 대안

- **`UNUserNotificationCenter` 제약**: `+[UNUserNotificationCenter currentNotificationCenter]`는 Launch Services가 유효한 `.app` 번들(`Info.plist` + `CFBundleIdentifier`)을 찾지 못하면 `NSInternalInconsistencyException`(`bundleProxyForCurrentProcess is nil`)으로 크래시한다(`https://developer.apple.com/documentation/usernotifications/unusernotificationcenter`, 웹 조사·번들 미존재 시 `NSBundle.mainBundle.bundleIdentifier == nil` 실측).
  - 로컬 알림은 `Info.plist`가 있는 `.app` 번들을 ad-hoc 서명(`codesign --force --sign -`)하고 Launch Services(`open Kestrel.app`)로 실행하면 사용할 수 있다(실기 알림 표시 자체는 미검증). 원격 푸시(APNs)만 Apple Developer 서명·`aps-environment`·App Sandbox가 필요하다.
  - 구 API `NSUserNotification`은 macOS 11부터 deprecated다(`Foundation.framework/Headers/NSUserNotification.h:26,39`).
- **대안 `osascript`의 `display notification`**:
  - `sdef /System/Library/ScriptingAdditions/StandardAdditions.osax:154-159`에 정의된 `display notification <body> with title <title> subtitle <subtitle> sound name <sound>`를 사용한다.
  - 보안 규칙(문자열 보간 금지)에 따라 고정 스크립트에 `on run argv`로 제목·본문을 인자 배열로 넘긴다:
    `osascript -e 'on run argv' -e 'display notification (item 2 of argv) with title (item 1 of argv)' -e 'end run' -- <제목> <본문>`
  - **장단점**: 번들 없는 개발 실행이나 데몬 프로세스에서도 즉시 동작하고 Block ABI가 필요 없다. 반면 발신자 아이콘이 Script Editor로 표시되고, 알림을 클릭해도 Kestrel 창으로 포커스되지 않으며, 매번 `osascript` 프로세스를 띄우는 비용과 Script Editor 알림 권한에 의존한다.

## 6. `.app` 번들 구조, ad-hoc 서명, 개발 실행 제약

### 6.1 `.app` 번들 구조와 `Info.plist` 최소 키

```text
Kestrel.app/
└─ Contents/
   ├─ Info.plist
   ├─ MacOS/
   │  └─ kestrel
   └─ Resources/
      └─ Kestrel.icns
```

- 출처: `https://developer.apple.com/library/archive/documentation/CoreFoundation/Conceptual/CFBundles/BundleTypes/BundleTypes.html`, `https://developer.apple.com/documentation/bundleresources/information_property_list`, `CoreFoundation.framework/Headers/CFBundle.h:30-33`.
- **`Info.plist` 최소 키**:
  - `CFBundleExecutable`: 실행 파일명(`kestrel`)
  - `CFBundleIdentifier`: 고유 역DNS 식별자(예: `dev.kestrel.app`)
  - `CFBundleName` / `CFBundleDisplayName`: 메뉴바·Dock 표시 이름(`Kestrel`)
  - `CFBundlePackageType`: `APPL`
  - `CFBundleShortVersionString` / `CFBundleVersion`: 버전 문자열
  - `LSMinimumSystemVersion`: 최소 지원 macOS 버전
  - `NSHighResolutionCapable`: `<true/>` (Retina 지원 명시)
  - 선택: `CFBundleIconFile`(아이콘 파일명), `CFBundleInfoDictionaryVersion`(`6.0`), `NSPrincipalClass`(`NSApplication`)

### 6.2 ad-hoc 서명 (`codesign -s -`)

- Apple Silicon(`arm64`) macOS는 코드 서명이 없는 네이티브 실행 파일 실행을 차단한다(`https://developer.apple.com/documentation/macos-release-notes/macos-big-sur-11_0_1-universal-apps-release-notes`).
- `rustc`가 호출하는 시스템 링커(`ld`)는 단일 arm64 Mach-O 바이너리에 자동으로 `adhoc,linker-signed` 서명을 붙인다(`codesign -dv` 실측: `flags=0x20002(adhoc,linker-signed)`, `Signature=adhoc`, `Info.plist=not bound`).
- `.app` 번들로 묶거나 `strip` 등으로 바이너리를 수정한 뒤에는 번들 루트에 수동 ad-hoc 서명이 필요하다: `codesign --force --sign - Kestrel.app`(내부에 헬퍼·플러그인이 있으면 안쪽부터 바깥쪽 순으로 서명; `man codesign` 603-606줄).
- **ad-hoc 서명 제약**: 로컬 개발·개인 사용만 가능하며 Gatekeeper·공증을 통과하지 못한다. 재빌드할 때마다 CDHash가 바뀌므로 TCC 권한(알림·자동화·폴더 접근)이나 키체인 신뢰가 초기화될 수 있다(`man codesign`).

### 6.3 번들 없이 개발 실행할 때의 제약

| 항목 | 번들 없음 (`./target/.../kestrel`) | `.app` 번들 + ad-hoc 서명 |
|---|---|---|
| `NSBundle.mainBundle.bundleIdentifier` | `nil` (실측 확인) | `Info.plist`의 `CFBundleIdentifier` |
| 창·메뉴바 활성화 | 기본 `Prohibited` → `setActivationPolicy:(Regular)` + `activate` 필요 | Launch Services가 일반 앱으로 시작 |
| 앱 이름·Dock 아이콘 | 실행 파일명, 기본 터미널/빈 아이콘 | `CFBundleName`·`CFBundleIconFile` |
| `UNUserNotificationCenter` | `NSInternalInconsistencyException` 크래시(폴백 필요. 계획서는 Dock 배지와 창 안 표시를 골랐다) | 사용 가능(로컬 알림) |
| `setFrameAutosaveName:` | 실행 파일명 도메인 충돌 가능(`stringWithSavedFrame` 권장) | 번들 ID 도메인에 안정 저장 |
| URL 스킴·문서 연결·TCC 문구 | 불가(`Info.plist` 없음) | `Info.plist` 선언 가능 |

## 7. 화면 밖 렌더링 검증 (실측)

### 7.1 `NSView` 하위 클래스 오프스크린 PNG 저장

- 검증 코드: `$TMPDIR/kestrel-spike-appkit/main.rs` (외부 crate 0개, 주석 0개, Rust 2024 에디션, `NSApplicationActivationPolicyProhibited`로 화면에 창·Dock 표시 0건).
- 동작: `objc_allocateClassPair`로 `KestrelSpikeView : NSView` 생성 → `class_addIvar`(`_drawCount`) · `class_addMethod`(`isFlipped`, `drawRect:`) · `class_addProtocol`(`NSTextInputClient`) → `objc_registerClassPair` → `initWithFrame:(480×220)` → `bitmapImageRepForCachingDisplayInRect:` + `cacheDisplayInRect:toBitmapImageRep:`로 `drawRect:` 호출(배경·카드·강조 막대 사각형 3개와 `"Kestrel AppKit 오프스크린 렌더링"` 텍스트 그림) → `representationUsingType:4 properties:@{}`(`NSBitmapImageFileTypePNG`, `AppKit.framework/Headers/NSBitmapImageRep.h:37,147`)로 PNG 저장.
- 빌드·실행 명령 및 측정값:
  - 빌드: `rustc --edition 2024 -O -D warnings "$TMPDIR/kestrel-spike-appkit/main.rs" -o "$TMPDIR/kestrel-spike-appkit/spike"` → 경고 0개, 첫 빌드 `7.44s` / 웜 빌드 `0.23s` (`real`).
  - 실행: `"$TMPDIR/kestrel-spike-appkit/spike"` → 프로세스 전체 `0.12s` (`real`, 첫 실행 `0.55s`), `main` 내부 렌더+PNG 저장 `45.2ms`(첫 실행 `55.8ms`).
  - 생성 파일: `$TMPDIR/kestrel-spike-appkit/offscreen.png`, 크기 `22KB`, `file` 확인 결과 `PNG image data, 960 x 440, 8-bit/color RGBA, non-interlaced`(2× Retina 배율 자동 적용).
  - 검증 확인: `drawRect invocations: 1`, `bitmap rep source: bitmapImageRepForCachingDisplayInRect`, PNG 이미지를 직접 열어 어두운 배경·파란 사각형·주황 강조 막대·선명한 한글+영문 텍스트가 정방향(`isFlipped=true`)으로 그려진 것을 육안 확인.
  - 링크 확인(`otool -L`): `libobjc.A.dylib`, `Foundation`, `AppKit`, `libSystem.B.dylib` 4개 시스템 라이브러리만 링크.

### 7.2 보조 프로브 (프로토콜·Block ABI·`dispatch_async_f`)

- 프로토콜 조회(`main.rs`): `objc_getProtocol`로 `NSTextInputClient`, `NSApplicationDelegate`, `NSWindowDelegate`, `NSDraggingDestination`, `NSAccessibility` 5개 모두 `found`.
- 블록·메인 큐 프로브(`$TMPDIR/kestrel-spike-appkit/block_dispatch_probe.rs`):
  - 빌드·실행: `rustc --edition 2024 -O "$TMPDIR/kestrel-spike-appkit/block_dispatch_probe.rs" -o "$TMPDIR/kestrel-spike-appkit/block_dispatch_probe" && "$TMPDIR/kestrel-spike-appkit/block_dispatch_probe"`
  - 결과: `unbundled bundleIdentifier is_null=true`, `block test: copied=1 invoked=1 disposed=1`(`_NSConcreteStackBlock` → `_Block_copy` → `-[NSAppearance performAsCurrentDrawingAppearance:]` → `_Block_release`), `dispatch_async_f main queue value=42`(`std::thread` → `dispatch_async_f(&_dispatch_main_q, ...)` → `CFRunLoopRunInMode`).

## 8. Kestrel에 주는 결론

### 8.1 crate 나눔 제안

`unsafe`를 `kestrel-sys` 한 곳에 가두는 규칙과 `build.rs`·외부 crate 0개 규칙을 그대로 지킬 수 있다.

| crate | 책임 | `unsafe` |
|---|---|---|
| `kestrel-sys` | 기존 POSIX/libc + `libobjc`·`libdispatch`·`Block`·`CoreFoundation`·`AppKit`·`CoreGraphics`/`CoreText` raw `unsafe extern "C"` 선언. 아키텍처별 `ObjcBool`·`objc_msgSend`/`_stret` 분기, RAII 소유 포인터(`Retained<T>`), `AutoreleasePool` 가드, 동적 클래스 빌더, `dispatch_async_f` 메인 큐 브리지, 최소 Clang Block ABI 래퍼까지 안전한 Rust API로 노출 | 있음(유일) |
| `kestrel-macos`(계획서 3.4 명칭) | `kestrel-sys`의 안전 API만 사용해 앱 수명, 창·메뉴·클립보드·`NSOpenPanel`·드래그 앤 드롭·다크 모드·Retina·접근성·`NSTextInputClient` 한글 IME 브리지·오프스크린 PNG 캡처(`--render`)를 구현 | `forbid` |
| `kestrel-ui` | 기존 `kestrel-term` 대체. 3단 레이아웃·위젯·테마·텍스트 편집기·타임라인·마크다운 뷰 렌더링(계획서 3.1에서 실제 그리기는 `kestrel-macos`의 Core Graphics·Core Text로 확정) | `forbid` |
| `xtask` | 기존 관문에 더해 `xtask bundle`(개발·배포용 `Kestrel.app` 조립 + `Info.plist` + `codesign --force --sign -`)과 오프스크린 PNG 렌더 스냅숏 검증 추가 | `forbid` |

### 8.2 주요 위험과 대응

1. **FFI 시그니처·ABI 불일치**: `objc_msgSend` 캐스트 오류, arm64/x86_64 `BOOL`(`bool` vs `i8`)·`objc_msgSend_stret` 누락은 즉시 UB다. 호출 시그니처별 타입 안전 래퍼 함수로만 메시지를 보내고, 구조체 크기·오프셋과 헤더 정의를 대조하는 테스트를 둔다.
2. **`NSException`의 FFI 경계 이탈**: `nil` 금지 인자나 잘못된 색공간 컴포넌트 접근 등이 던지는 `NSException`은 Rust `extern "C"` 경계에서 프로세스를 중단시킨다. `NSColor`는 항상 `sRGBColorSpace`로 변환하고, 외부 입력(클립보드·드롭 파일·IME `NSRange`)은 FFI 전 경계 검사한다.
3. **수동 참조 카운트와 스레드 위반**: `alloc`/`copy` 반환 객체 누수·이중 해제는 `Retained<T>` RAII 래퍼로 차단하고, 모든 AppKit 진입점에서 `+[NSThread isMainThread]` 단언과 `objc_autoreleasePoolPush`/`Pop` 경계를 강제한다.
4. **UTF-8 ↔ UTF-16(`NSRange`) 불일치**: `NSTextInputClient`는 UTF-16 오프셋을 요구하므로 한글·이모지·결합 문자에서 오프셋 변환 단위 시험을 별도로 둔다.
5. **번들 없는 실행의 기능 공백**: 개발 중에도 `UNUserNotificationCenter`·Dock 이름·`Info.plist` 동작을 검증하려면 `cargo xtask bundle`로 경량 `.app`을 자동 조립하고, 번들 없을 때는 `setActivationPolicy:(Regular)` + `stringWithSavedFrame`으로 폴백한다. 알림은 `osascript`로 보낼 수도 있지만, 계획서는 알림을 다른 프로세스로 내보내지 않고 Dock 배지와 창 안 표시로 대신하기로 했다(`docs/PLAN.md` 3.1).

### 8.3 미검증 항목

- **실화면 창 한글 IME**: `NSTextInputClient` 조합(`setMarkedText:`), `firstRectForCharacterRange:` 후보창·한자창 화면 좌표 정합성, 방향키·마우스 클릭 커밋과 `discardMarkedText` 실기 동작.
- **`x86_64` 실기 런타임**: `objc_msgSend_stret`와 `BOOL = i8`은 `clang -S`·`-dM -E`로만 검증했고 실제 x86_64 바이너리 실행은 미수행.
- **번들 알림 실기**: `.app` 번들 + ad-hoc 서명 + `open` 기동 환경에서 `UNUserNotificationCenter` 권한 대화상자, 알림 표시, 클릭 콜백(`didReceiveNotificationResponse:`) 실기 검증.
- **상호작용 AppKit 기능 실기**: `NSOpenPanel.runModal`, 파일 드래그 앤 드롭, VoiceOver 접근성 트리 탐색, 다중 모니터 Retina 이동(`windowDidChangeBackingProperties:`), `NSApp` 정상 종료 경로.
- **고빈도 렌더링 경로**: `drawRect:`(`CGContext`/`CoreText`) 대 `CAMetalLayer`/직접 래스터화의 프레임 시간과 스크롤 성능 비교(별도 렌더링 조사 필요).
