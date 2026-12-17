# macOS 데스크톱 앱 텍스트·그래픽 렌더링 조사

> 5장의 그래프 보기는 2026-12-17 계획 개정으로 빠졌다(`docs/PLAN.md` 1.3). 다이어그램(`kestrel-diagram`)을 그릴 때 5장의 Core Graphics 선 그리기 실측(1px 선 일괄 그리기, 굵은 선의 성능 절벽)을 참고한다.

- 확인 날짜: 2026-12-16
- 대상 환경: macOS 27.2.1 (`26B131`), Apple M5 Pro (`arm64`), `rustc 1.97.1`, SDK `MacOSX.sdk` (`xcrun --show-sdk-path`)
- 전제: 외부 crate 0개, Rust 2024 표준 라이브러리 + macOS 시스템 프레임워크 C ABI(`CoreFoundation`, `CoreGraphics`, `CoreText`, `ImageIO`, 필요 시 `AppKit`/`QuartzCore`/`Metal`) 직접 링크.
- 경로 표기: 아래 짧은 헤더 이름은 모두 `xcrun --show-sdk-path` 아래 상대 경로다(`CT*.h` → `System/Library/Frameworks/CoreText.framework/Headers/`, `CF*.h` → `CoreFoundation.framework/Headers/`, `CG*.h` → `CoreGraphics.framework/Headers/`, `CGImageSource/Destination/Properties.h` → `ImageIO.framework/Headers/`, `NS*.h` → `AppKit.framework/Headers/`, `CA*.h` → `QuartzCore.framework/Headers/`, `MTL*.h` → `Metal.framework/Headers/`, `objc/*.h` → `usr/include/objc/`). 검증 코드는 저장소 밖 `$TMPDIR/kestrel-spike-render`에서 헤드리스(`CGBitmapContext`)로만 실행했다.

## 1. Core Text

### 1.1 글꼴 생성과 대체 글꼴(한글·이모지)

- 시스템 UI 글꼴은 점(`.`)으로 시작하는 내부 이름을 직접 넘기지 않고 `CTFontCreateUIFontForLanguage`로 만든다(`System/Library/Frameworks/CoreText.framework/Headers/CTFont.h:155,388-406`). 일반 본문은 `kCTFontUIFontSystem`(`2`), 고정폭 코드는 `kCTFontUIFontUserFixedPitch`(`1`)를 쓴다(`CTFont.h:299-303`).
- 이름으로 지정할 때는 `CTFontCreateWithName` 또는 `CTFontDescriptorCreateWithAttributes` + `CTFontCreateWithFontDescriptor`를 쓴다(`CTFont.h:169,204`; `CTFontDescriptor.h:345`).
- **자동 대체(Font Cascading)**: `CTLine`을 만들면 Core Text가 기본 캐스케이드 목록을 따라 한글·기호·이모지를 자동으로 대체 글꼴 `CTRun`으로 나눈다. 실측에서 `.SFNS-Regular`(24pt)에 한글·라틴·이모지가 섞인 문자열을 넘기자 `.AppleSDGothicNeoI-Regular`(한글), `.SFNS-Regular`(라틴·기호), `.AppleColorEmojiUI`(`kCTFontTraitColorGlyphs` 비트 `1 << 13` 설정) 3종으로 자동 분할되었다(6장 실측; `CTFontTraits.h:66`).
- **명시적 캐스케이드·수동 대체**: 자체 글리프 아틀라스(Metal 등)를 쓰거나 특정 언어 우선순위를 강제하려면 `CTFontCopyDefaultCascadeListForLanguages`(`CTFont.h:681`), `kCTFontCascadeListAttribute`(`CTFontDescriptor.h:130`), `CTFontCreateForString` / `CTFontCreateForStringWithLanguage`(`CTFont.h:536,566`)를 쓴다. 단 `CTFontCreateForString`은 현재 글꼴이 범위 문자를 표현할 수 있어도 현재 글꼴 자체를 돌려주지 않고 대체 글꼴을 찾으므로, 현재 글꼴 포함 여부가 필요하면 `CTFontCreateForStringWithLanguage`를 쓴다(`CTFont.h:518,545`).

```rust
#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    fn CTFontCreateUIFontForLanguage(ui_type: u32, size: f64, language: CFStringRef) -> CTFontRef;
    fn CTFontCreateWithName(name: CFStringRef, size: f64, matrix: *const CGAffineTransform) -> CTFontRef;
    fn CTFontCreateCopyWithSymbolicTraits(
        font: CTFontRef,
        size: f64,
        matrix: *const CGAffineTransform,
        sym_trait_value: u32,
        sym_trait_mask: u32,
    ) -> CTFontRef;
    fn CTFontCreateForStringWithLanguage(
        current_font: CTFontRef,
        string: CFStringRef,
        range: CFRange,
        language: CFStringRef,
    ) -> CTFontRef;
}
```

### 1.2 `CTTypesetter`와 `CTLine`으로 줄 나누기

- 긴 문서를 한 번에 조판하는 `CTFramesetterCreateWithAttributedString`(`CTFramesetter.h:84`) 대신 **문단 단위 `CTTypesetter` + `CTLine`** 조합이 가상 스크롤과 증분 편집에 맞다. `CTTypesetter` 헤더의 모든 함수는 스레드 안전하다(`CTTypesetter.h:14`).
- 생성은 `CTTypesetterCreateWithAttributedStringAndOptions`(`CTTypesetter.h:131-133`)를 쓴다. macOS 10.14 이상에서는 `kCTTypesetterOptionAllowUnboundedLayout` 기본값이 `false`여서 과도한 조판 비용을 유발하는 비정상 유니코드 입력이 들어오면 무한 지연 대신 `NULL`을 반환한다(`CTTypesetter.h:47-56,123-125`). 외부 노트·에이전트 출력 입력 경로의 자원 고갈 방어에 유리하므로 `NULL` 반환을 반드시 오류 처리한다.
- 줄바꿈 위치 계산: 단어·문맥 기준은 `CTTypesetterSuggestLineBreak`(`CTTypesetter.h:225-228`), 언어적 클러스터만 보존하는 문자 단위 분할은 `CTTypesetterSuggestClusterBreak`(`CTTypesetter.h:276-279`)를 호출해 시작 인덱스(`CFIndex`)로부터 들어갈 UTF-16 코드 단위 개수를 얻고, `CTTypesetterCreateLine(ts, CFRange { location, length })`(`CTTypesetter.h:176-178`)으로 `CTLineRef`를 만든다.

```rust
#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    fn CTTypesetterCreateWithAttributedStringAndOptions(
        string: CFAttributedStringRef,
        options: CFDictionaryRef,
    ) -> CTTypesetterRef;
    fn CTTypesetterSuggestLineBreak(ts: CTTypesetterRef, start_index: isize, width: f64) -> isize;
    fn CTTypesetterSuggestClusterBreak(ts: CTTypesetterRef, start_index: isize, width: f64) -> isize;
    fn CTTypesetterCreateLine(ts: CTTypesetterRef, string_range: CFRange) -> CTLineRef;
    fn CTLineDraw(line: CTLineRef, context: CGContextRef);
}
```

### 1.3 문자소 단위 커서 위치와 클릭 히트 테스트

- **UTF-16 인덱스 단위**: Core Foundation과 Core Text의 모든 `CFIndex`·`CFRange`는 Rust UTF-8 바이트 오프셋이 아니라 **UTF-16 코드 단위 오프셋**이다(`CFString.h:266,461`; `CTLine.h:463,501`). BMP 밖 이모지(`😀`, `U+1F600`)는 UTF-8 4바이트·UTF-16 2단위(서로게이트 쌍), ZWJ 이모지(`👩‍💻`)는 UTF-16 5단위다.
- **커서 x 좌표**: `CTLineGetOffsetForStringIndex(line, char_index, &mut secondary)`는 기준선 원점 기준 주 오프셋(pt)을 반환한다. 양방향(BiDi) 경계가 아니면 `secondary`는 주 오프셋과 같다(`CTLine.h:469-504`). 실패 시 `0.0`을 반환한다(`CTLine.h:496-497`).
- **클릭 → 문자 인덱스**: `CTLineGetStringIndexForPosition(line, CGPoint { x, y })`는 줄 원점 기준 좌표에 가장 가까운 삽입 인덱스(`CFIndex`)를 반환하며, 실패 시 `kCFNotFound`(`-1`)를 반환한다(`CTLine.h:440-465`; `CFBase.h:592`).
- `CTLineEnumerateCaretOffsets`(`CTLine.h:520-522`)는 Objective-C 블록(`void (^)(...)`)을 받으므로 순수 C ABI Rust FFI에서는 쓰지 않는다.
- **실측으로 확인한 내부 인덱스 함정**: 서로게이트 쌍이나 결합 문자 **중간** UTF-16 인덱스를 `CTLineGetOffsetForStringIndex`에 넘기면 결과가 일관되지 않다(6장 실측).
  - 줄 중간의 NFD 자모(`"AB \u{1100}\u{1161} C"` 인덱스 `4`), 결합 악센트(`"AB e\u{0301} C"` 인덱스 `4`), ZWJ 이모지(`"AB 👩‍💻 C"` 인덱스 `4..7`)에서는 클러스터 **뒤쪽 끝** 좌표를 반환했다.
  - 반면 줄 끝 서로게이트 하위 코드 단위(`"Hello 한글 😀"` 인덱스 `10`, 검증 문자열 인덱스 `41`)에서는 실패 sentinel인 **`0.00`**을 반환해 커서가 줄 맨 앞으로 튀었다.
- 따라서 Kestrel은 커서 이동·선택·클릭 전후에 반드시 자체 UAX #29 문자소 경계(`kestrel-text`) 또는 `CFStringGetRangeOfComposedCharactersAtIndex`(`CFString.h:461`)로 인덱스를 문자소 경계에 맞춘 뒤 UTF-8 ↔ UTF-16 변환을 거쳐 Core Text에 넘겨야 한다.

### 1.4 한글 조합과 결합 문자

- **자모 표현 3종의 실측 차이**(15pt `.SFNS-Regular`, 6장 검증 바이너리):
  - NFC 완성형 `가`(`U+AC00`): `utf16=1`, `glyphs=1`, 폭 `12.97pt`.
  - 정준 NFD 자모 `ᄀ`+`ᅡ`(`U+1100 U+1161`, macOS 파일명·일부 유니코드 정규화): `utf16=2`, `glyphs=1`, 폭 `12.97pt`, `CFStringGetRangeOfComposedCharactersAtIndex`가 `0..2`를 하나의 클러스터로 묶어 완성형 `가`와 동일한 글리프·폭으로 조판했다.
  - 호환 자모 `ㄱ`+`ㅏ`(`U+3131 U+314F`, 6장 검증 문자열 포함): `utf16=2`, `glyphs=2`, 폭 `25.95pt`(`12.97 + 12.97`), 독립 글자 2개로 조판된다.
- **결합 발음 기호·ZWJ**: `e`+`U+0301`은 `utf16=2, glyphs=1`, `👩‍💻`는 `utf16=5, glyphs=1`로 단일 클러스터 조판된다.
- **실시간 한글 IME 조합**: 데스크톱 앱에서는 편집 뷰가 `NSTextInputClient` 프로토콜(`setMarkedText:selectedRange:replacementRange:`, `unmarkText`, `insertText:replacementRange:`, `firstRectForCharacterRange:actualRange:`, `characterIndexForPoint:`)을 구현한다(`AppKit.framework/Headers/NSTextInputClient.h:37-77`). 조합 중 글자(marked text)는 문서 버퍼의 임시 범위로 삽입해 `kCTUnderlineStyleAttributeName`(`CTStringAttributes.h:196`) 밑줄을 그려 표시하고, 후보창 좌표는 `CTLineGetOffsetForStringIndex` 결과를 뷰→창→화면 좌표로 변환해 `firstRectForCharacterRange:`로 돌려준다.

### 1.5 굵게·기울임·고정폭

- `CTFontSymbolicTraits` 비트 플래그(`CTFontTraits.h:58-67`): `kCTFontTraitItalic = 1 << 0`, `kCTFontTraitBold = 1 << 1`, `kCTFontTraitMonoSpace = 1 << 10`, `kCTFontTraitColorGlyphs = 1 << 13`. 세밀한 굵기 조절은 `kCTFontWeightTrait`(`-1.0..1.0`, `CTFontTraits.h:30`)를 `CTFontDescriptor`의 `kCTFontTraitsAttribute`(`CTFontDescriptor.h:91`)에 넣는다.
- **실측 결과(macOS 27.2.1)**:
  - `kCTFontUIFontSystem`(15pt, `.SFNS-Regular`) → `CTFontCreateCopyWithSymbolicTraits`: 굵게 `.SFNS-Bold`, 기울임 `.SFNS-RegularItalic`, 굵은 기울임 `.SFNS-BoldItalic` 모두 성공.
  - `kCTFontUIFontUserFixedPitch`(14pt, `Menlo-Regular`, `mono=true`) → 굵게 `Menlo-Bold`, 기울임 `Menlo-Italic`, 굵은 기울임 `Menlo-BoldItalic` 모두 성공.
  - **`AppleSDGothicNeo-Regular`(15pt)**: 굵게 `AppleSDGothicNeo-Bold`는 성공하나 **기울임·굵은 기울임은 `NULL` 반환**.
  - **`.SFNS-RegularItalic`으로 `"Italic 한글"` 조판 시**: 라틴 구간은 `.SFNS-RegularItalic`이지만 한글 구간은 `.AppleSDGothicNeoI-Regular`(정체, 기울어지지 않음)로 대체되었다.
- 따라서 마크다운 `*기울임*`에 한글이 들어갈 때 기울임 시각 효과가 필요하면, 한글 대체 글꼴에 `kCTFontMatrixAttribute`(`CTFontDescriptor.h:122`) 또는 `CTFontCreateCopyWithAttributes`(`CTFont.h:450-454`)로 전단 행렬(`CGAffineTransform { a: 1.0, b: 0.0, c: 0.21, d: 1.0, tx: 0.0, ty: 0.0 }`, 약 12도)을 합성해 쓰거나(가독성 확인 필요), 색·강조 스타일을 함께 적용한다.

### 1.6 줄 높이 지표와 좌표계

- 글꼴 지표 함수: `CTFontGetAscent`, `CTFontGetDescent`, `CTFontGetLeading`, `CTFontGetCapHeight`, `CTFontGetXHeight`, `CTFontGetUnitsPerEm`(`CTFont.h:862,874,886,898,970,982`).
- 줄 지표 함수: `CTLineGetTypographicBounds(line, &mut ascent, &mut descent, &mut leading)`(`CTLine.h:352-356`)과 `CTLineGetBoundsWithOptions`(`CTLine.h:376-378`).
- **혼합 스크립트 줄 높이 변동(실측)**: 15pt `.SFNS-Regular`에서 `"Hello World"`는 `ascent=14.50, descent=3.16, leading=0.00`이지만, 한글이 들어간 `"Hello 한글"`은 `leading=0.45`, 이모지가 추가된 `"Hello 한글 😀"`은 `descent=3.17, leading=0.45`로 바뀐다(24pt 검증 문자열에서는 `leading`이 `0.000 → 0.720` 증가). 편집기·노트 줄 간격을 `CTLineGetTypographicBounds` 합계에 그대로 맡기면 영어 줄과 한글 줄의 높이가 미세하게 들쭉날쭉해지므로, **기준 글꼴 지표 기반으로 고정 줄 높이(`ceil((ascent + descent + leading) * 배수)` 또는 `CTParagraphStyle`의 `Minimum/MaximumLineHeight`, `CTParagraphStyle.h:346-348`)를 강제**한다.
- **좌표계 주의**: `CTLineDraw`는 **y가 아래에서 위로 증가하는 텍스트 행렬**을 기대하며, 뒤집힌(flipped) 텍스트 행렬로 그리면 발음 기호(diacritics) 위치가 어긋날 수 있다고 헤더에 명시되어 있다(`CTLine.h:301-303`). `NSView.isFlipped = true`(`NSView.h:141`)를 쓰는 경우에도 그리기 직전 `CGContextSetTextMatrix(ctx, CGAffineTransformIdentity)`(`CGContext.h:830`) 또는 로컬 y 반전(`CGContextScaleCTM(ctx, 1.0, -1.0)` + `CGContextTranslateCTM`)으로 텍스트 행렬을 정방향으로 유지해야 한다.

### 1.7 Rust에서 `CFString`·`CFAttributedString` 생성과 해제

- **소유권 규칙(Create Rule / Get Rule)**: 이름에 `Create` 또는 `Copy`가 들어간 함수가 반환한 객체는 호출자가 소유하며 반드시 `CFRelease`(`CFBase.h:781`)로 해제한다. 이름에 `Get`이 들어간 함수(예: `CTLineGetGlyphRuns`, `CFDictionaryGetValue`, `CFArrayGetValueAtIndex`)는 소유권을 주지 않으므로 해제하면 안 되며, 스코프 밖으로 보관할 때만 `CFRetain`(`CFBase.h:778`) 후 나중에 `CFRelease`한다(`https://developer.apple.com/library/archive/documentation/CoreFoundation/Conceptual/CFMemoryMgmt/Concepts/Ownership.html`).
- **`CFString` 생성**: `CFStringCreateWithBytes(kCFAllocatorDefault, s.as_ptr(), s.len() as isize, kCFStringEncodingUTF8, 0)`(`CFString.h:113,186`)으로 UTF-8 바이트를 복사해 안전하게 만든다(`isExternalRepresentation = 0`은 BOM 처리를 끄는 플래그다). `CFStringCreateWithBytesNoCopy(..., kCFAllocatorNull)`(`CFString.h:217`; `CFBase.h:666`)은 복사를 피하지만 Core Text가 내부적으로 `CFString`을 `CFRetain`해 수명을 연장하면 Rust 버퍼 해제 뒤 Use-After-Free 위험이 있으므로 쓰지 않는다.
- **`CFAttributedString` 생성**: 단일 스타일은 `CFDictionaryCreate(..., &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks)`(`CFDictionary.h:118,169,284`)와 `CFAttributedStringCreate`(`CFAttributedString.h:50`)로 만든다. 마크다운처럼 한 줄에 여러 스타일 스팬이 섞이면 `CFAttributedStringCreateMutable`(`CFAttributedString.h:106`) + `CFAttributedStringReplaceString`(`113`) + 스팬별 `CFAttributedStringSetAttribute`(`130`, `CFRange`는 UTF-16 단위)를 쓴다. 딕셔너리·어트리뷰티드 문자열이 내부적으로 키·값을 `CFRetain`하므로 생성 직후 임시 `CFString`/`CFDictionary`는 즉시 `CFRelease`해도 된다.
- **Rust RAII 래퍼**: `kestrel-sys` 안에서 `NonNull<c_void>` 기반 소유 래퍼(`CfOwned`)에 `Drop`으로 `CFRelease`를 걸고, 모든 `Create`/`Copy` 반환값의 `NULL` 여부를 즉시 검사해 `Option`/`Result`로 올린다.

```rust
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFAllocatorDefault: CFAllocatorRef;
    fn CFRetain(cf: CFTypeRef) -> CFTypeRef;
    fn CFRelease(cf: CFTypeRef);
    fn CFStringCreateWithBytes(
        alloc: CFAllocatorRef,
        bytes: *const u8,
        num_bytes: isize,
        encoding: u32,
        is_external: u8,
    ) -> CFStringRef;
    fn CFAttributedStringCreate(
        alloc: CFAllocatorRef,
        string: CFStringRef,
        attributes: CFDictionaryRef,
    ) -> CFAttributedStringRef;
    fn CFAttributedStringCreateMutable(alloc: CFAllocatorRef, max_length: isize) -> CFMutableAttributedStringRef;
    fn CFAttributedStringSetAttribute(
        a_str: CFMutableAttributedStringRef,
        range: CFRange,
        attr_name: CFStringRef,
        value: CFTypeRef,
    );
}
```

## 2. 그리기 방식 비교 (노트 1만 줄 스크롤 · 60fps 기준)

60fps 예산은 프레임당 **16.67ms**(120Hz ProMotion은 **8.33ms**)다. 먼저 1만 줄 마크다운 노트를 가정해 헤드리스 2x Retina(`2400×1600 px`, 1200×800 pt 뷰포트, 가시 60줄, 한글·영문·위키링크 혼합)에서 Core Text + Core Graphics 비용을 실측했다(6장 바이너리, Apple M5 Pro).

| 측정 항목 | 평균 (ms) | p95 (ms) | 16.67ms 대비 | 의미 |
|---|---:|---:|---:|---|
| 1만 줄 전체 선행 조판(`CTTypesetter`+`CTLine`) | 590.57 | — | 35.4배 초과 | 파일 열기 때 1만 줄 전체를 한꺼번에 조판하면 0.6초 멈춤 발생 |
| 가시 60줄 매 프레임 재조판 + `CTLineDraw` (2400×1600) | 4.40 | 4.49 | 26% | 캐시 없이도 60fps 충족 |
| 가시 60줄 **`CTLine` 캐시** + `CTLineDraw` (2400×1600) | **0.88** | **0.96** | **5.3%** | **120Hz(8.33ms)에도 8배 이상 여유** |
| 1줄 편집 후 `CGContextClipToRect` 더티 사각형 재렌더 | **0.076** | **0.087** | **0.5%** | 키 입력 지연 사실상 0ms |

### 2.1 세 방식 비교

| 기준 | A. `NSView.drawRect:` 직접 CG 그리기 (가상 뷰포트 + `CTLine` 캐시) | B. 레이어 기반 뷰 (`CALayer` / `setNeedsDisplayInRect:` / 타일·서브레이어) | C. `CAMetalLayer` + 실행 중 셰이더 컴파일 + 글리프 아틀라스 |
|---|---|---|---|
| 핵심 API·헤더 | `NSView.drawRect:`(`NSView.h:206`), `setNeedsDisplayInRect:`(`186`), `NSGraphicsContext.currentContext.CGContext`(`NSGraphicsContext.h:54,77`), `CTLineDraw` | `wantsLayer`(`NSView.h:247`), `wantsUpdateLayer`/`updateLayer`(`255,259`), `layerContentsRedrawPolicy`(`50-60,241`), `CALayer.setNeedsDisplayInRect:`(`CALayer.h:523`), `drawsAsynchronously`(`545`), `CATiledLayer`(`CATiledLayer.h:32`) | `CAMetalLayer`(`CAMetalLayer.h:54,66,77,102,116`), `MTLCreateSystemDefaultDevice`(`MTLDevice.h:130`), `newLibraryWithSource:options:error:`(`787`), `CTFontDrawGlyphs`(`CTFont.h:1628`), `MTLTexture.replaceRegion:`(`MTLTexture.h:523`) |
| 1만 줄 스크롤 (60fps) | **가시 60줄만 그리면 0.88ms(캐시)/4.40ms(비캐시)**. 단 macOS 10.14+에서 창은 기본으로 Core Animation 레이어 백킹을 쓰므로(`appkit-release-notes-for-macos-10_14`), `drawRect:`도 사실상 단일 `CALayer` 백킹 스토어에 그린다 | 가상 스크롤 대신 1만 줄 높이 거대 `CALayer`를 만들면 백킹 텍스처 메모리 폭발. `CATiledLayer`는 백그라운드 비동기 렌더와 0.25초 페이드인(`CATiledLayer.h:11,38`) 때문에 빠른 스크롤에서 빈 타일·깜빡임 발생. **구획별 `CALayer`(3단 패널 분리) + 더티 사각형 갱신**으로 쓰면 A와 결합해 효과적 | GPU 드로우콜 1~2회로 **0.2~0.5ms** 가능. 120Hz 고속 스크롤·대규모 그래프에 유리 |
| 텍스트 품질 | macOS 기본 폰트 스무딩·서브픽셀 위치·컬러 이모지·합자·밑줄을 Core Text가 그대로 처리 | A와 동일(배경은 CG/CT 래스터화) | 흑백 `R8Unorm`(`MTLPixelFormat.h:20`)과 컬러 이모지 `BGRA8Unorm`(`103`) **이중 아틀라스**, 서브픽셀 x 오프셋 양자화(예: 1/4px), 감마 보정 블렌딩을 직접 구현해야 함 |
| 셰이더·초기화 비용 | 0ms (셰이더 없음) | 0ms | `newLibraryWithSource:`는 실행 중 MSL 컴파일이 발생해 첫 프레임 지연 유발(Apple은 사전 컴파일 `.metallib` 권장, 단 외부 빌드 도구 최소화 시 문자열 컴파일 허용 가능; `MTLDevice.h:787`) |
| FFI 표면적·`unsafe` 규모(외부 crate 0개) | **최소**: 그리기 전부 순수 C ABI(`CoreText`/`CoreGraphics`/`ImageIO`). Obj-C `objc_msgSend`는 창·뷰·이벤트·IME 수명주기만 필요 | A와 유사 + `CALayer` 속성·트랜잭션 바인딩 소량 추가 | **매우 큼**: `MTLDevice`, `MTLCommandQueue`, `MTLLibrary`, `MTLRenderPipelineDescriptor`, `MTLRenderPassDescriptor`, `MTLBuffer`, `MTLTexture`, `CAMetalDrawable` 등 Obj-C 프로토콜·메서드 수십 개를 `objc_msgSend`(`usr/include/objc/message.h:84`)로 직접 바인딩 + 아틀라스 패커·동기화(`presentsWithTransaction`, `CAMetalLayer.h:116`) 구현 필요 |
| 헤드리스 시험 | `CGBitmapContext`로 화면과 **완전히 같은 코드 경로**로 PNG 출력 가능 | 레이어 트리 합성은 헤드리스에서 별도 경로 필요 | 오프스크린 `MTLTexture` + GPU→CPU readback 필요, 가상 머신 CI 러너에서 Metal GPU 가용성 제약 위험 |

- 참고: macOS 10.14(Mojave) 이후 SDK로 링크한 앱의 창은 기본적으로 Core Animation으로 합성된다(`https://developer.apple.com/documentation/macos-release-notes/appkit-release-notes-for-macos-10_14`). 따라서 현대 macOS에서 `NSView.drawRect:`를 구현하는 것과 레이어 백킹 뷰(`wantsLayer = true`)는 대립하는 선택지가 아니라, **어떻게 백킹 스토어를 나누고 무효화(`setNeedsDisplayInRect:`)하는가**의 문제다.

### 2.2 Kestrel 권장안

- **기본 렌더링 방식**: **가상 뷰포트 + 레이어 백킹 `NSView`(`drawRect:` + `setNeedsDisplayInRect:`) + Core Text `CTLine` 캐시(LRU)**를 채택한다.
  1. 3단 레이아웃(왼쪽 탐색·가운데 본문·오른쪽 맥락)과 상·하단 바를 **고정 크기의 뷰포트 `NSView`/레이어**로 두고, 1만 줄 노트도 화면에 보이는 ~60줄(±여유 버퍼)만 문단 단위로 지연 조판·캐싱해 그린다. 실측 기준 가시 60줄 전체 다시 그리기가 **0.88ms**, 타이핑 1줄 더티 갱신이 **0.076ms**로 60fps·120Hz 모두 충분하다.
  2. 외부 crate 0개와 `kestrel-sys` `unsafe` 최소화 원칙에 맞다. 텍스트·2D 그리기가 전부 순수 C 함수라 `objc_msgSend`와 메모리 관리 위험이 극적으로 줄어든다.
  3. 화면 렌더러와 헤드리스 PNG 검증(`CGBitmapContext`)이 **동일한 Core Graphics / Core Text 코드 경로**를 탄다.
- **Metal(`CAMetalLayer`) 비교안**: 계획서 3.1에서는 Metal을 쓰지 않는다. 5장에서 실측한 **그래프 보기(M8, 2x Retina 3천 간선 이상 또는 2px 이상 굵은 선)**에서 프로파일링이 16.67ms를 넘길 때만 해당 뷰 하나에 국한해 `CAMetalLayer`를 붙이는 방안을 비교했다(글리프 아틀라스 없이 선·원 인스턴스 셰이더만 두면 코드량이 작다).

## 3. 이미지 (ImageIO)

### 3.1 마크다운 노트의 PNG·JPEG 임베드 디코딩

- **안전한 파일 읽기 경로**: `CGImageSourceCreateWithURL`(`CGImageSource.h:346`)은 경로 문자열로 파일을 열기 때문에 볼트 밖 심볼릭 링크 교체 경쟁(TOCTOU)을 막기 어렵다. Kestrel은 `kestrel-sys`에서 볼트 루트 디렉터리 핸들 기준 `openat` + `O_NOFOLLOW`로 파일 크기 상한(예: 20 MiB) 안에서 바이트를 읽은 뒤 `CFDataCreate`(`CFData.h:25`) → `CGImageSourceCreateWithData`(`CGImageSource.h:331`)로 넘긴다.
- **허용 포맷 화이트리스트(공격 표면 축소)**: ImageIO는 기본으로 PDF·PSD·RAW·HEIF·GIF 등 수십 종 코덱을 연다(`CGImageSource.h:85,458`). 앱 시작 시 `CGImageSourceSetAllowableTypes`(`CGImageSource.h:627`, macOS 14.2+)에 `["public.png", "public.jpeg"]`를 1회 설정하면 프로세스 전체에서 PNG·JPEG 외 디코딩이 차단된다. 실측에서 `allow_status = 0`을 반환했고 PNG는 정상 디코딩되면서 정상 1×1 GIF89a는 `NULL`로 차단되었다(6장 실측). macOS 27.0+에서는 소스별 `kCGImageSourceAllowableTypes`(`CGImageSource.h:111`)도 병용할 수 있다.
- **압축 폭탄 방어와 EXIF 회전**: `CGImageSourceCreateImageAtIndex`(`CGImageSource.h:436`)를 바로 부르기 전에 `CGImageSourceCopyPropertiesAtIndex`(`414`)로 `kCGImagePropertyPixelWidth`·`kCGImagePropertyPixelHeight`·`kCGImagePropertyOrientation`(`CGImageProperties.h:160,166,212`)을 먼저 읽어(실측 `0.163ms`) 최대 픽셀 수(예: `16,384 × 16,384` 또는 총 픽셀 상한)를 검사한다. 실제 노트 표시용 디코딩은 `CGImageSourceCreateThumbnailAtIndex`(`CGImageSource.h:460`)에 `kCGImageSourceCreateThumbnailFromImageAlways = true`(`234`), `kCGImageSourceThumbnailMaxPixelSize = 표시 최대 px`(`246`), `kCGImageSourceCreateThumbnailWithTransform = true`(`258`)를 주면 **다운샘플링 + EXIF 회전 적용 + 메모리 상한 보장**을 한 번에 처리한다.
- 참고: `CGImageSourceCreateImageAtIndex`는 기본으로 지연 디코딩(`kCGImageSourceShouldCacheImmediately = false`, `CGImageSource.h:142`)을 하므로 생성 호출 자체는 `0.011ms`에 끝나고 실제 픽셀 해제는 첫 `CGContextDrawImage`(`CGContext.h:683`) 시점에 일어난다. 백그라운드 스레드에서 미리 디코딩하려면 `kCGImageSourceShouldCacheImmediately = true`를 옵션에 넣는다.

### 3.2 화면 밖 렌더 PNG 저장 (`CGImageDestination`)

- `CGBitmapContextCreateImage`(`CGBitmapContext.h:252`)는 비트맵 컨텍스트의 스냅숏 `CGImageRef`를 Copy-on-Write로 만든다(`245-250`).
- 이를 `CGImageDestinationCreateWithData`(`CGImageDestination.h:155`) 또는 `CGImageDestinationCreateWithURL`(`176`)에 UTI 문자열 `"public.png"`(LaunchServices의 `kUTTypePNG`는 macOS 12부터 deprecated이며 `UniformTypeIdentifiers`의 `UTTypePNG`는 Obj-C 객체이므로, 순수 C ABI에서는 `CGImageSource.h:95,103` 예제처럼 `CFString` `"public.png"`를 직접 쓰는 것이 깔끔하다)로 넘기고 `CGImageDestinationAddImage`(`205`) → `CGImageDestinationFinalize`(`241`)를 호출하면 PNG 인코딩이 끝난다.
- **자체 PNG 인코더 필요 여부**: **불필요하다.** 실측에서 1600×280 px(2x) 화면을 메모리 PNG로 인코딩하는 데 `3.05ms`, 파일 저장까지 `4.01ms`(49,499 바이트)가 걸렸다. 외부 crate 0개 조건에서 deflate·zlib·CRC·PNG 필터·JPEG 디코더를 직접 작성하면 수천 줄의 코드와 파서 보안 위험이 늘어나지만, ImageIO C ABI 함수 10개 내외로 인코딩·디코딩을 모두 해결할 수 있다.

```rust
#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    fn CGImageSourceSetAllowableTypes(allowable_types: CFArrayRef) -> i32;
    fn CGImageSourceCreateWithData(data: CFDataRef, options: CFDictionaryRef) -> CGImageSourceRef;
    fn CGImageSourceCopyPropertiesAtIndex(
        isrc: CGImageSourceRef,
        index: usize,
        options: CFDictionaryRef,
    ) -> CFDictionaryRef;
    fn CGImageSourceCreateThumbnailAtIndex(
        isrc: CGImageSourceRef,
        index: usize,
        options: CFDictionaryRef,
    ) -> CGImageRef;
    fn CGImageDestinationCreateWithData(
        data: CFMutableDataRef,
        uti: CFStringRef,
        count: usize,
        options: CFDictionaryRef,
    ) -> CGImageDestinationRef;
    fn CGImageDestinationAddImage(idst: CGImageDestinationRef, img: CGImageRef, props: CFDictionaryRef);
    fn CGImageDestinationFinalize(idst: CGImageDestinationRef) -> bool;
}
```

## 4. 시험 전략: 디스플레이 리스트 스냅숏 vs 픽셀 비교

### 4.1 OS·글꼴 버전에 따른 픽셀 차이 원인

픽셀 바이트(SHA-256 또는 엄격한 픽셀 일치)를 CI 회귀 기준으로 삼으면 코드가 안 바뀌어도 쉽게 깨진다.

1. **시스템 글꼴 업데이트**: `.SFNS`, `.AppleSDGothicNeoI`, `.AppleColorEmojiUI`는 macOS 마이너 업데이트에서도 힌팅·커닝·글리프 윤곽·이모지 비트맵(`sbix`)이 바뀐다.
2. **폰트 스무딩·서브픽셀 설정**: `CGContextSetAllowsFontSmoothing`, `CGContextSetShouldSmoothFonts`, `CGContextSetAllowsFontSubpixelPositioning`, `CGContextSetShouldSubpixelQuantizeFonts`(`CGContext.h:943-993`)는 기본값이 컨텍스트 종류·시스템 환경설정에 따라 달라질 수 있다.
3. **색 공간과 배율**: 화면은 Display P3(`kCGColorSpaceDisplayP3`, `CGColorSpace.h:71`)나 모니터 ICC 프로파일을 쓰지만, 헤드리스 컨텍스트는 `kCGColorSpaceSRGB`(`CGColorSpace.h:93`)로 고정해야 색 변환 차이를 줄일 수 있다. 1x/2x 스케일에 따라 안티앨리어싱 픽셀 경계도 달라진다.
4. **아키텍처·러너 차이**: 로컬 Apple Silicon과 GitHub Actions macOS 러너의 OS 빌드·글꼴 버전 차이로 미세한 부동소수점·래스터 차이가 생긴다.

### 4.2 권장 2계층 검증 방식

| 계층 | 검증 대상 | 방식 | 장점·역할 |
|---|---|---|---|
| **1계층 (CI 필수 관문)** | 레이아웃·색·클립·텍스트 런·커서 위치 | UI 위젯이 플랫폼 독립적인 **디스플레이 리스트**(`FillRect`, `StrokeLineSegments`, `FillCircle`, `DrawText`, `DrawImage`, `PushClip`/`PopClip`)를 생성하고, 이를 정규화 텍스트/JSON 스냅숏으로 비교 | OS·글꼴 버전에 무관하게 100% 결정적, 창 서버 없이 수 밀리초 실행 |
| **2계층 (스모크·시각 검수)** | 실제 Core Text / Core Graphics 결합 | 헤드리스 `CGBitmapContext`(`kCGColorSpaceSRGB`, 2x, 폰트 스무딩·안티앨리어싱 플래그 명시 고정)로 PNG 생성. CI에서는 크래시 없음·비어 있지 않음·PNG 디코딩 가능 여부만 검사하고, 시각 회귀는 데모 PNG 스크린샷·실창 스크린샷으로 검수 | FFI 좌표 뒤집힘, 글꼴 대체 실패, 이모지 누락, 클리핑 오류를 실제로 잡음 |

- 텍스트 줄바꿈 폭처럼 Core Text 측정에 의존하는 레이아웃 단위 시험은 `TextMeasurer` 트레이트로 추상화해, 단위 시험에서는 결정적 가짜 측정기(예: 라틴 8pt·한글 14pt)로 디스플레이 리스트 스냅숏을 검증하고, 통합 시험에서 실제 Core Text 측정기를 돌린다.

## 5. 그래프 보기: CG 경로로 노드·간선 1천 개 그리기 성능

`docs/PLAN.md` 2.2의 그래프 보기 목표는 **노드 1천 개에서 프레임 16ms 이하**다. Apple M5 Pro에서 1,000개 무작위 노드와 1,000개 / 3,000개 교차 간선을 `CGBitmapContext`에 반복 그려 실측했다(1x `1280×800 px`, 2x Retina `2560×1600 px`, `$TMPDIR/kestrel-spike-render/main.rs`·`graph2x.rs`).

### 5.1 실측 표

| 해상도 | 노드 / 간선 | 그리기 방식 | 평균 (ms) | p95 (ms) | 16.67ms 판정 |
|---|---|---|---:|---:|---|
| 1x `1280×800` | 1,000 / 1,000 | 간선 개별 `StrokePath`(1px) + 노드 개별 `FillEllipseInRect` | 19.62 | 20.16 | 초과 |
| 1x `1280×800` | 1,000 / 1,000 | **`CGContextStrokeLineSegments`(1px) + 개별 `FillEllipseInRect`** | **5.17** (`4.02+1.15`) | **5.47** | **통과** |
| 1x `1280×800` | 1,000 / 1,000 | 위 + 캐시된 `CTLine` 라벨 200개 | **5.36** | **6.52** | **통과** |
| 1x `1280×800` | 1,000 / 3,000 | `CGContextStrokeLineSegments`(1px) + 개별 `FillEllipseInRect` + 라벨 200개 | **10.15** | **10.35** | **통과** |
| 1x `1280×800` | 1,000 / 1,000 | 간선 안티앨리어싱 끔(`CGContextSetShouldAntialias(false)`) | 27.79 | — | 초과 (3배 저하) |
| 1x `1280×800` | 1,000 / 3,000 | 간선 안티앨리어싱 끔 | 98.16 | — | 초과 (7배 저하) |
| 2x `2560×1600` | 1,000 / 1,000 | **`CGContextStrokeLineSegments`(`lw=0.5pt`=1px) + 개별 `FillEllipseInRect`** | **11.75** (`10.35+1.41`) | **12.98** | **통과** |
| 2x `2560×1600` | 1,000 / 1,000 | 위 + 캐시된 `CTLine` 라벨 200개 | **12.03** | **12.40** | **통과** |
| 2x `2560×1600` | 1,000 / 3,000 | `CGContextStrokeLineSegments`(`lw=0.5pt`=1px) + 개별 `FillEllipseInRect` | 21.90 (`20.47+1.43`) | 22.84 | 초과 |
| 2x `2560×1600` | 1,000 / 1,000 | `CGContextStrokeLineSegments`(단일 배치, **`lw=1.0pt`=2px**) | **2,663.86** | — | **치명적 초과** |
| 2x `2560×1600` | 1,000 / 1,000 | `CGContextStrokeLineSegments`(32개 청크, `lw=1.0pt`=2px) | 52.33 | — | 초과 |
| 2x `2560×1600` | 1,000 / 1,000 | 간선 개별 `StrokePath`(`lw=1.0pt`=2px) | 113.55 | — | 초과 |
| 2x `2560×1600` | 1,000 노드만 | 개별 `CGContextFillEllipseInRect` vs 단일 `CGMutablePath`(`CGPathAddEllipseInRect`) vs 캐시 `CGImage` 스프라이트 | **1.32** / 6.60 / 2.03 | — | 개별 호출이 5배 빠름 |

### 5.2 실측에서 드러난 Core Graphics 성능 절벽 3가지

1. **2x Retina에서 2px 이상 굵은 교차 선분 일괄 스트로크의 O(E²) 폭발**: `CGContextScaleCTM(2.0, 2.0)` 상태에서 `lineWidth = 1.0pt`(실제 2 물리 픽셀)로 교차 간선 1,000개를 `CGContextStrokeLineSegments`(`CGContext.h:449`) 한 번에 넘기면 프레임당 **2.66초**가 걸렸다. 2px 이상 선을 하나의 경로로 스트로크하면 Core Graphics가 외곽 다각형 변환과 교차점 평면 합집합 계산을 수행하기 때문이다. 반면 물리 픽셀 1개(`lineWidth = 1.0 / scale`, 2x에서 `0.5pt`)로 맞추면 헤어라인 고속 경로를 타 **10.35ms**(257배 단축)로 떨어졌다.
2. **원(노드) 1,000개는 단일 `CGMutablePath`보다 개별 `CGContextFillEllipseInRect`가 빠름**: 1,000개 타원을 하나의 `CGMutablePath`(`CGPath.h:47,249`)에 모아 `CGContextFillPath`하면 2x에서 `6.33~6.60ms`지만, `CGContextFillEllipseInRect`(`CGContext.h:428`)를 1,000번 부르면 `1.32~1.41ms`로 4.5배 빠르다.
3. **안티앨리어싱을 끄면 오히려 3~7배 느려짐**: `CGContextSetShouldAntialias(false)`(`CGContext.h:923`)는 Core Graphics의 고속 안티앨리어싱 경로를 벗어나 1x 3,000 간선에서 `14.3ms → 98.2ms`로 악화되었다.

### 5.3 그래프 보기 설계 결론

- **1차(Core Graphics만으로 달성 가능한 범위)**: 간선 굵기를 `1.0 / scale`(1 물리 픽셀) + `CGContextStrokeLineSegments` 단일 호출 + 노드 개별 `CGContextFillEllipseInRect` + 캐시된 `CTLine` 라벨로 그리면 1,000 노드·1,000 간선에서 **2x Retina 12.03ms**(1x 5.36ms)로 16ms 목표를 통과한다. 정지 상태의 패닝·줌은 오프스크린 `CGImage` 캐시를 `CALayer.contents`에 올려 재래스터화 없이 60~120fps로 이동시킨다.
- **2차(고밀도 그래프 대응)**: 간선 3,000개 이상을 2x Retina에서 매 프레임 시뮬레이션하거나 2px 이상 굵은 간선·글로우가 필요하면 Core Graphics CPU 래스터로는 16ms를 넘는다(21.9ms~113ms). 이 경우 M8에서 그래프 뷰 한정으로 ① 시뮬레이션 중 1x 해상도로 내려 10ms 유지 후 정지 시 2x 스냅, ② 자체 CPU 안티앨리어싱 선 래스터 버퍼 → `CGImage`, ③ 그래프 뷰 전용 소형 `CAMetalLayer`(인스턴스 선·원 셰이더만, 글리프 아틀라스 없음) 중 ③은 계획서 3.1에서 제외했다.

## 6. 헤드리스 검증 결과

- **대상 문자열**: `"에이전트 워크스페이스 · Markdown 노트 · 조합 ㄱㅏ → 가 · 😀"` (UTF-8 83바이트, UTF-16 42코드 단위, 글리프 41개)
- **검증 코드**: `$TMPDIR/kestrel-spike-render/main.rs` (외부 crate 0개, 주석 0개, 창 미생성, `CoreFoundation`·`CoreGraphics`·`CoreText`·`ImageIO` 링크)
- **빌드·실행 명령**:
  ```sh
  OUT_DIR="${TMPDIR%/}/kestrel-spike-render"
  /usr/bin/time -p rustc --edition 2024 -O -D warnings "$OUT_DIR/main.rs" -o "$OUT_DIR/spike"
  /usr/bin/time -p "$OUT_DIR/spike" "$OUT_DIR"
  ```
- **결과**: **PASS** (빌드 경고 0개)
- **저장된 PNG 경로**: `$TMPDIR/kestrel-spike-render/render_verify.png` (`1600×280 px`, 2x sRGB RGBA8, 49,499 바이트). 생성된 PNG를 직접 열어 한글·영문·가운뎃점·호환 자모(`ㄱㅏ`)·화살표(`→`)·완성형(`가`)·컬러 이모지(`😀`)와 문자소 경계 눈금선이 뒤집힘·잘림 없이 선명하게 그려진 것을 확인했다.
- **소요 시간**:
  - 빌드(`rustc --edition 2024 -O -D warnings`): `real 0.86s` (`user 0.81s`, `sys 0.22s`)
  - 전체 검증 + 벤치마크 바이너리 실행: `real 2.31s`
  - 검증 렌더 + PNG 저장 세부: 글꼴 생성 `5.808ms` + 조판 `3.464ms` + `CGBitmapContext` 그리기 `3.503ms` + `CGImageDestination` PNG 저장 `4.007ms` = **총 `17.001ms`**
  - ImageIO 왕복(`CGImageSourceSetAllowableTypes` → `CGImageDestinationCreateWithData` → `CGImageSourceCreateWithData`): `allow_status=0`, `gif_blocked=true`, 메모리 PNG 인코딩 `3.051ms`, 메타데이터 조회(`1600×280`) `0.163ms`, 지연 이미지 생성 `0.011ms`, 400px 썸네일(`400×70`) 생성 `1.893ms`.

### 6.1 자동 대체된 `CTRun` 목록 (24pt `.SFNS-Regular`, 폭 `585.536pt`, `ascent=23.203`, `descent=5.070`, `leading=0.720`)

| run | UTF-16 범위 | 글리프 수 | 대체된 글꼴(PostScript 이름) | 컬러 글리프 |
|---:|---|---:|---|---|
| 0 | `0..4` (`에이전트`) | 4 | `.AppleSDGothicNeoI-Regular` | false |
| 1 | `4..5` (` `) | 1 | `.SFNS-Regular` | false |
| 2 | `5..11` (`워크스페이스`) | 6 | `.AppleSDGothicNeoI-Regular` | false |
| 3 | `11..23` (` · Markdown `) | 12 | `.SFNS-Regular` | false |
| 4 | `23..25` (`노트`) | 2 | `.AppleSDGothicNeoI-Regular` | false |
| 5 | `25..28` (` · `) | 3 | `.SFNS-Regular` | false |
| 6 | `28..30` (`조합`) | 2 | `.AppleSDGothicNeoI-Regular` | false |
| 7 | `30..31` (` `) | 1 | `.SFNS-Regular` | false |
| 8 | `31..33` (`ㄱㅏ`) | 2 | `.AppleSDGothicNeoI-Regular` | false |
| 9 | `33..36` (` → `) | 3 | `.SFNS-Regular` | false |
| 10 | `36..37` (`가`) | 1 | `.AppleSDGothicNeoI-Regular` | false |
| 11 | `37..40` (` · `) | 3 | `.SFNS-Regular` | false |
| 12 | `40..42` (`😀`) | 1 | `.AppleColorEmojiUI` | **true** |

### 6.2 문자소 경계별 x 좌표 (`CTLineGetOffsetForStringIndex` · `CTLineGetStringIndexForPosition`)

모든 경계에서 `secondaryOffset == primaryOffset`이었고, 각 문자소의 중간점 `(x_i + x_{i+1}) / 2`을 `CTLineGetStringIndexForPosition`에 넘긴 왕복 결과(`hit_mid`)는 모두 다음 문자소 경계 인덱스와 일치했다. 단 `😀`의 서로게이트 내부 인덱스 `utf16=41`을 조회하면 `offset=0.00`이 반환되었고 `CFStringGetRangeOfComposedCharactersAtIndex(41)`은 `40..42`를 반환했다.

| # | UTF-8 | UTF-16 | 문자소 | x (pt) | 폭 (pt) | `hit_mid` | # | UTF-8 | UTF-16 | 문자소 | x (pt) | 폭 (pt) | `hit_mid` |
|---:|---:|---:|---|---:|---:|---:|---:|---:|---:|---|---:|---:|---:|
| 00 | 0 | 0 | `에` | 0.00 | 20.76 | 1 | 21 | 42 | 21 | `n` | 324.68 | 12.96 | 22 |
| 01 | 3 | 1 | `이` | 20.76 | 20.76 | 2 | 22 | 43 | 22 | ` ` | 337.64 | 5.32 | 23 |
| 02 | 6 | 2 | `전` | 41.52 | 20.76 | 3 | 23 | 44 | 23 | `노` | 342.97 | 20.76 | 24 |
| 03 | 9 | 3 | `트` | 62.28 | 20.76 | 4 | 24 | 47 | 24 | `트` | 363.73 | 20.76 | 25 |
| 04 | 12 | 4 | ` ` | 83.04 | 5.32 | 5 | 25 | 50 | 25 | ` ` | 384.49 | 5.32 | 26 |
| 05 | 13 | 5 | `워` | 88.36 | 20.76 | 6 | 26 | 51 | 26 | `·` | 389.81 | 5.58 | 27 |
| 06 | 16 | 6 | `크` | 109.12 | 20.76 | 7 | 27 | 53 | 27 | ` ` | 395.40 | 5.32 | 28 |
| 07 | 19 | 7 | `스` | 129.88 | 20.76 | 8 | 28 | 54 | 28 | `조` | 400.72 | 20.76 | 29 |
| 08 | 22 | 8 | `페` | 150.64 | 20.76 | 9 | 29 | 57 | 29 | `합` | 421.48 | 20.76 | 30 |
| 09 | 25 | 9 | `이` | 171.40 | 20.76 | 10 | 30 | 60 | 30 | ` ` | 442.24 | 5.32 | 31 |
| 10 | 28 | 10 | `스` | 192.16 | 20.76 | 11 | 31 | 61 | 31 | `ㄱ` | 447.56 | 20.76 | 32 |
| 11 | 31 | 11 | ` ` | 212.92 | 5.32 | 12 | 32 | 64 | 32 | `ㅏ` | 468.32 | 20.76 | 33 |
| 12 | 32 | 12 | `·` | 218.25 | 5.58 | 13 | 33 | 67 | 33 | ` ` | 489.08 | 5.32 | 34 |
| 13 | 34 | 13 | ` ` | 223.83 | 5.32 | 14 | 34 | 68 | 34 | `→` | 494.41 | 21.81 | 35 |
| 14 | 35 | 14 | `M` | 229.16 | 20.06 | 15 | 35 | 71 | 35 | ` ` | 516.22 | 5.32 | 36 |
| 15 | 36 | 15 | `a` | 249.22 | 12.19 | 16 | 36 | 72 | 36 | `가` | 521.54 | 20.76 | 37 |
| 16 | 37 | 16 | `r` | 261.41 | 7.78 | 17 | 37 | 75 | 37 | ` ` | 542.30 | 5.32 | 38 |
| 17 | 38 | 17 | `k` | 269.19 | 11.68 | 18 | 38 | 76 | 38 | `·` | 547.63 | 5.58 | 39 |
| 18 | 39 | 18 | `d` | 280.87 | 13.33 | 19 | 39 | 78 | 39 | ` ` | 553.21 | 5.32 | 40 |
| 19 | 40 | 19 | `o` | 294.20 | 13.03 | 20 | 40 | 79 | 40 | `😀` | 558.54 | 27.00 | 42 |
| 20 | 41 | 20 | `w` | 307.23 | 17.45 | 21 | 41 | 83 | 42 | `<END>` | 585.54 | 0.00 | 42 |

### 6.3 결합 문자·NFD 자모·ZWJ 이모지 추가 프로브 (15pt `.SFNS-Regular`)

| 사례 | UTF-16 길이 | 글리프 수 | 폭 (pt) | `CTLineGetOffsetForStringIndex` (인덱스:x) | `CFStringGetRangeOfComposedCharactersAtIndex` |
|---|---:|---:|---:|---|---|
| `가` (NFC `U+AC00`) | 1 | 1 | 12.97 | `0:0.00, 1:12.97` | `0->0..1` |
| `가` (NFD `U+1100 U+1161`) | 2 | 1 | 12.97 | `0:0.00, 1:0.00, 2:12.97` | `0,1->0..2` |
| `ㄱㅏ` (호환 `U+3131 U+314F`) | 2 | 2 | 25.95 | `0:0.00, 1:12.97, 2:25.95` | `0->0..1, 1->1..2` |
| `"AB \u{1100}\u{1161} C"` | 7 | 6 | 50.94 | `3:23.48, 4:36.46, 5:36.46` | `3,4->3..5` |
| `"AB e\u{0301} C"` | 7 | 6 | 46.30 | `3:23.48, 4:31.82, 5:31.82` | `3,4->3..5` |
| `"AB 👩‍💻 C"` | 10 | 6 | 58.97 | `3:23.48, 4..8:44.48` | `3..7->3..8` |
| `"Hello 한글 😀"` | 11 | 10 | 89.90 | `9:68.90, 10:0.00, 11:89.90` | `9,10->9..11` |

## 7. Kestrel에 주는 결론

### 7.1 Crate 나눔 제안

아래는 조사 당시 제안이다. 계획서 3.4에서는 `kestrel-render`의 플랫폼 독립 부분을 `kestrel-ui`에, Core Text 캐시·그리기와 IME 브리지를 `kestrel-macos`에 배치한다. **`unsafe`는 `kestrel-sys` 하나에만 격리**하는 원칙을 유지한다.

| crate | 역할 | `unsafe` | 비고 |
|---|---|---|---|
| `kestrel-sys` | POSIX + CoreFoundation·CoreGraphics·CoreText·ImageIO C ABI + AppKit/Obj-C 창·입력 최소 래퍼. RAII 핸들(`CfOwned`, `CtFont`, `CtLine`, `CgContext`, `CgImage`)과 `NULL` 검증 제공 | **유일한 `unsafe` crate** | 모든 FFI 시그니처와 소유권 불변식을 `docs/security/unsafe.md`에 기록 |
| `kestrel-text` | UTF-8 ↔ UTF-16 오프셋 매핑, UAX #29 문자소 경계, 한글 자모 분해·초성 검색 | 금지 | Core Text 인덱스 경계 강제와 검색·편집기 공용 |
| `kestrel-render` | 플랫폼 독립 `DisplayList`, 색 토큰(tokendex 팔레트), `TextEngine` 트레이트, 문단별 `CTLine` LRU 캐시, 스냅숏 직렬화 + `CgBackend`(화면 `CGContext`·헤드리스 `CGBitmapContext`→PNG 공용) | 금지 | 1계층 결정적 스냅숏 시험과 2계층 PNG 출력의 단일 진입점 |
| `kestrel-ui` | 3단 배치, 가상 스크롤 컨테이너, 마크다운 뷰, 편집기(`NSTextInputClient` 브리지 상태), 에이전트 타임라인, 빠른 전환·명령 팔레트 | 금지 | 기존 `kestrel-term` 위젯 대체 |
| `kestrel-graph` | 힘 기반 배치(Barnes–Hut) + `DisplayList` 방출(1px 헤어라인 일괄 선분 + 개별 원 + 캐시 라벨) | 금지 | 2x 3천 간선 이상이 필요할 때만 M8에서 `kestrel-sys`에 소형 `CAMetalLayer` 백엔드 검토 |

### 7.2 위험과 대응

| 위험 | 영향 | 대응 |
|---|---|---|
| UTF-8/UTF-16 인덱스 혼동 및 클러스터 내부 조회(`0.00` 반환) | 커서·선택·클릭 위치가 줄 맨 앞으로 튀거나 깨짐 | `kestrel-text`에서 문자소 경계 정렬 + UTF-8↔UTF-16 변환 테이블을 단일 유틸리티로 강제 |
| 1만 줄 전체 선행 조판(590ms) | 큰 노트 열기 시 UI 멈춤 | 문단 단위 지연 조판 + 가시 영역 `CTLine` LRU 캐시(가시 60줄 0.88ms) |
| 한글 기울임(`AppleSDGothicNeo` `NULL`·정체 대체) | 마크다운 `*한글*` 기울임 무효 또는 패닉 | `CTFontCreateCopyWithSymbolicTraits`의 `NULL` 허용 처리 + 전단 행렬(`kCTFontMatrixAttribute`) 또는 색·강조 대체 |
| 혼합 스크립트 줄 높이 변동(`leading +0.45~0.72pt`) | 영어/한글 줄 간격 불균일, 스크롤 위치 오차 | 기준 글꼴 고정 줄 높이 채택(`CTLine` 개별 `leading`으로 행 간격 결정 금지) |
| 비정상 유니코드 입력의 조판 멈춤 | 에이전트 출력·외부 노트로 UI 동결 | `CTTypesetterCreateWithAttributedStringAndOptions`(기본 유한 레이아웃) 사용 및 `NULL` 폴백 처리 |
| ImageIO 코덱 공격 표면·압축 폭탄 | 악성 첨부 파일로 메모리 고갈·취약 코덱 실행 | 시작 시 `CGImageSourceSetAllowableTypes(["public.png", "public.jpeg"])`, `openat`+`O_NOFOLLOW` 바이트 로드, 디코딩 전 크기 확인 후 `CGImageSourceCreateThumbnailAtIndex`로 상한 디코딩 |
| 2x Retina 그래프 2px 선 일괄 스트로크(2.66초) | 그래프 보기 프레임 드롭·멈춤 | 간선 `lineWidth = 1.0 / scale`(1px) 고정, 노드 개별 `CGContextFillEllipseInRect`, 안티앨리어싱 유지, 정지 시 `CGImage` 캐시 |
| CF 객체 누수·이중 해제 | 장기 실행 데스크톱 앱 메모리 누수·크래시 | `kestrel-sys` RAII 래퍼(`Create`/`Copy`만 `Drop`에서 `CFRelease`, `Get`은 빌림 수명 바인딩) |
| OS·글꼴 버전별 픽셀 차이 | CI 스냅숏 시험의 잦은 오탐 | CI는 `DisplayList` 스냅숏으로 고정하고, PNG는 스모크·시각 검수 용도로 분리 |

### 7.3 미검증 항목

1. **실제 `NSWindow`·`NSView` 창 수명주기와 트랙패드 스크롤 VSync**: 이번 조사는 창을 띄우지 않는 헤드리스 조건이므로 `NSScrollView`/커스텀 스크롤 이벤트 병합, `drawRect:` 합성 지연, 120Hz ProMotion 프레임 페이싱은 창 프로토타입(M2)에서 실측한다.
2. **실기 한글 2벌식 IME 조합(`NSTextInputClient`)**: `setMarkedText:`·`unmarkText`·`firstRectForCharacterRange:`의 후보창 위치와 백스페이스/방향키 조합 확정 동작은 AppKit 창 실기에서 검증해야 한다.
3. **한글 합성 기울임(`kCTFontMatrixAttribute` 전단 행렬)의 시각 품질**: API 존재는 헤더로 확인했으나 실제 `AppleSDGothicNeo` 전단 렌더링 가독성은 미검증이다.
4. **JPEG(EXIF 회전 6/8, 프로그레시브·CMYK) 실디코딩**: 이번 검증은 PNG 왕복과 GIF 차단만 실행했다.
5. **양방향(BiDi: 아랍어·히브리어 혼합) 및 극단적 단일 문단(개행 없는 10만 자) 조판**: `CTTypesetterCreateWithAttributedStringAndOptions`의 실제 `NULL` 반환 임계치와 `secondaryOffset` 이중 커서는 미실측이다.
6. **`CAMetalLayer` + `MTLDevice.newLibraryWithSource:` 실측 셰이더 컴파일 시간 및 `objc_msgSend` 바인딩**: 계획서 3.1에서 Metal을 제외해 실측 일정은 없다.
7. **서로 다른 macOS 버전 간 헤드리스 PNG 픽셀 차이 폭**: macOS 27.2.1 단일 환경에서만 측정했다.
