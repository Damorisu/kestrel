# M2 화면 밖 그리기·글자 배치·PNG 세부 조사

- 확인 날짜: 2026-12-20
- 대상 환경: macOS 27.2.1 (`26B131`, `sw_vers`), MacOSX.sdk 27.2 (`SDKSettings.json`), Apple Silicon `arm64` (`uname -m`), `rustc 1.97.1`, `Apple clang 21.0.0`. Kestrel 최소 대상은 macOS 14.2 이상 Apple Silicon이다.
- 기준 문서: `docs/PLAN.md` 2.4·3.4·4장·5.5, `docs/research/text-render.md`(겹치는 기본 내용은 가리키고 생략, 5장 그래프 보기는 쓰지 않는다), `docs/spec/kestrel-text.md` ⑧, `docs/security/THREAT_MODEL.md` T-13·T-15·T-16.
- 전제·표기: 외부 crate·C 심·빌드 스크립트 없이 `CoreFoundation`·`CoreGraphics`·`CoreText`·`ImageIO`를 Rust `unsafe extern "C"`로 부른다. 아래 짧은 헤더 경로는 `xcrun --show-sdk-path` 아래 `System/Library/Frameworks/<Framework>.framework/Headers/` 기준 상대 경로다. 모든 실험은 화면 밖(`CGBitmapContext`)에서만 `ulimit -f 200000`과 `timeout 60` 아래 실행했다.

## 1. 화면 밖 비트맵 (`CGBitmapContext`)

### 1.1 생성 인자와 픽셀 형식

`CGBitmapContextCreate(data, width, height, bitsPerComponent, bytesPerRow, space, bitmapInfo)` (`CoreGraphics/CGBitmapContext.h:76-78`, macOS 10.0+):

- `data`: `NULL`을 넘기면 Core Graphics가 버퍼를 자동 할당하고 `CGContextRelease` 때 해제한다(`CGBitmapContext.h:69-71`). 호출자 버퍼를 쓸 때는 최소 `bytesPerRow * height` 바이트여야 한다.
- `bitsPerComponent`: 8비트 RGBA/BGRA에서 `8`.
- `bytesPerRow`: `0`을 넘기면 Core Graphics가 정렬된 줄 바이트를 자동 계산한다. 실측(`width=101, height=50, bpc=8`, `CGBitmapContextGetBytesPerRow`·`GetData`): `bpr=416`(32바이트 배수, `101*4=404` 올림), `bpp=32`, 포인터 32바이트 정렬. 버퍼를 직접 읽을 때는 반드시 `CGBitmapContextGetBytesPerRow`를 써야 하며 `width * 4`로 가정하면 안 된다. `width=0`은 `NULL`을 반환한다(실측).
- 색 공간: `CGColorSpaceCreateWithName(kCGColorSpaceSRGB)` (`CoreGraphics/CGColorSpace.h:92,324`, macOS 10.5+). 반환 핸들은 `CGColorSpaceRelease`로 해제한다.
- `CGBitmapInfo` 상수 조합(`CoreGraphics/CGImage.h:22-91`, `clang` 실측):

| 형식 | `CGBitmapInfo` 조합 | 값(hex) | 메모리 바이트 순서 | `CGBitmapContextCreate` 실측 | 비고 |
|---|---|---:|---|---|---|
| BGRA8 (권장) | `kCGImageAlphaPremultipliedFirst \| kCGImageByteOrder32Little` | `0x2002` | `[B, G, R, A]` | 성공 (`bpr=416`) | `arm64` 호스트 순서(`32Host=0x2000`), PNG 빠름 |
| RGBA8 | `kCGImageAlphaPremultipliedLast \| kCGImageByteOrder32Big` | `0x4001` | `[R, G, B, A]` | 성공 (`bpr=416`) | PNG 픽셀 순서와 동일, 인코딩 속도 BGRA8과 동등 |
| BGRX8 (불투명) | `kCGImageAlphaNoneSkipFirst \| kCGImageByteOrder32Little` | `0x2006` | `[B, G, R, X]` | 성공 (`bpr=416`) | PNG 알파 제외(`ct=2`)되나 인코딩 2.4배 느림(6장) |
| RGBX8 (불투명) | `kCGImageAlphaNoneSkipLast \| kCGImageByteOrder32Big` | `0x4005` | `[R, G, B, X]` | 성공 (`bpr=416`) | 불투명 32비트 |
| 비프리멀티 RGBA8 | `kCGImageAlphaLast \| kCGImageByteOrder32Big` | `0x4003` | — | **`NULL`** | 비트맵 컨텍스트 미지원 |
| 24비트 RGB8 | `kCGImageAlphaNone \| kCGImageByteOrder32Big` | `0x4000` | — | **`NULL`** | 24비트 미지원(32비트 Skip만 허용) |

### 1.2 Retina 배율 2와 상단-좌측 원점(위아래 뒤집기) 변환

- **배율 2 크기·변환**: 논리 크기 `(W_pt, H_pt)`에서 픽셀 버퍼는 `(W_pt * scale, H_pt * scale)`(예: `1440×900pt @2x` → `2880×1800px`)로 만들고 `CGContextScaleCTM(ctx, scale, scale)`을 적용한다.
- **상단-좌측 원점 뒤집기**: `CGContextScaleCTM(ctx, scale, scale)` 뒤에 `CGContextTranslateCTM(ctx, 0.0, H_pt)` → `CGContextScaleCTM(ctx, 1.0, -1.0)`을 적용한다. 실측(`200×100px @2x`, `rect(0, 0, 40, 20)` 빨강 채움): 버퍼 상단 `(10, 10)`이 `[0, 0, 255, 255]`(BGRA 빨강), 하단 `(10, 90)`이 흰색 `[255, 255, 255, 255]`로 위→아래 좌표계가 성립한다.
- **뒤집힌 CTM에서 `CTLineDraw` 실측(중요)**: `CTLine.h:301-303`은 아래→위 텍스트 행렬을 기대한다고 적고 있다(`docs/research/text-render.md` 1.6 참고). 뒤집힌 CTM(`d = -1`)에서 두 방식을 비반전 기준 컨텍스트와 픽셀 대조한 실측 결과(`18pt .SFNS-Regular`, `@2x`):

| 방식 | 라틴 `"Ag"` | 한글 `"가나"` | 결합기호 `"é à́"` | 밑줄 `"Ag"` | 컬러 이모지 `U+1F600` | 분수 y (`19.75`/`30.25`) |
|---|---|---|---|---|---|---|
| A. 국소 CTM 복원(`SaveGState; Translate(x,y); Scale(1,-1); SetTextMatrix(I)`) | 0px 차이 | 0px 차이 | 0px 차이 | 0px 차이 | **1,330px 차이(max 183, y 1px 하향)** | — |
| B. 뒤집힌 CTM 유지 + `SetTextMatrix({1, 0, 0, -1, x, y})` | **0px 차이** | **0px 차이** | **0px 차이** | **0px 차이** | **0px 차이** | **0행 차이** |
| C. 비반전 CTM + `SetTextMatrix({1, 0, 0, -1, x, y})` (순 반전 오류) | 1,051px (max 255) | 1,125px | 1,187px | 1,095px | 2,312px | — |

방식 B는 `CTM × TextMatrix`의 순 변환이 `d = (-1)×(-1) = +1`(정방향)을 유지하면서도 `SaveGState`/`RestoreGState` 호출을 줄이고 컬러 이모지(`sbix`) 1px 어긋남까지 없앤다.
- **뒤집힌 CTM에서 `CGContextDrawImage`**: 그대로 그리면 이미지가 상하 반전된다(실측: 원본 상단 빨강 `[0,0,255,255]`이 파랑 `[255,0,0,255]`으로 뒤집힘). `CGContextSaveGState` → `CGContextTranslateCTM(ctx, 0.0, rect.y * 2.0 + rect.h)` → `CGContextScaleCTM(ctx, 1.0, -1.0)` → `CGContextDrawImage(ctx, rect, img)` → `CGContextRestoreGState`로 국소 복원하면 원본과 일치한다(실측 `[0,0,255,255]`).

## 2. PNG 인코딩과 메타데이터 (`ImageIO`)

기본 경로 개요는 `docs/research/text-render.md` 3.2를 참고한다.

- **함수 호출 순서**:
  1. `let data = CFDataCreateMutable(kCFAllocatorDefault, 0)` (`CoreFoundation/CFData.h:35`)
  2. `let img = CGBitmapContextCreateImage(ctx)` (`CoreGraphics/CGBitmapContext.h:252`, Copy-on-Write 스냅숏이므로 추가 그리기 전에 완료·해제 권장)
  3. `let uti = CFStringCreateWithBytes(..., "public.png", ...)` (`CoreFoundation/CFString.h:186`)
  4. `let dst = CGImageDestinationCreateWithData(data, uti, 1, NULL)` (`ImageIO/CGImageDestination.h:155`)
  5. `CGImageDestinationAddImage(dst, img, props)` (`CGImageDestination.h:205`; `props = NULL` 또는 DPI 딕셔너리)
  6. `let ok = CGImageDestinationFinalize(dst)` (`CGImageDestination.h:241`, `true` 확인 필수)
  7. `CFDataGetBytePtr(data)`·`CFDataGetLength(data)` (`CFData.h:41,44`)로 바이트 복사 후 `CFRelease(dst)`·`CGImageRelease(img)`·`CFRelease(uti)`·`CFRelease(data)` 순서로 해제한다.
- **결정성 실측**: `1440×900pt @2x` 60줄 장면을 단일 프로세스 내 5회 + 별도 프로세스 재실행 + 앞선 실행 저장 파일과 비교한 결과 모든 실행의 PNG 바이트가 **완전히 일치**했다(`1,019,560B`, SHA-256 `bd44e84c105c7af7124c818444a9ad1b84b28ec23d17faabe0cfe707f6df73e8`). 같은 그림의 `BGRA8`(`0x2002`)과 `RGBA8`(`0x4001`)도 `666B` 동일 SHA-256(`e3e407cfe80b0084…`)을 생성했다.
- **삽입 메타데이터 청크 실측** (`160×80px`, `rustc --edition 2024 -O` PNG 청크 파서):
  - `BGRA8`/`RGBA8`, `props=NULL`: `IHDR(160x80, bd=8, ct=6)`, `sRGB(intent=0)`, `eXIf(68B)`, `IDAT`, `IEND`. `eXIf` 내부를 파싱한 결과 `IFD0`은 `ExifIFD(0x8769)` 포인터만, `ExifIFD`는 `0xa001 ColorSpace=1(sRGB)`, `0xa002 PixelXDimension=160`, `0xa003 PixelYDimension=80` 3개 태그만 포함한다. **`tIME`·경로·호스트명 등 비결정적·개인정보 청크는 들어가지 않는다.**
  - `BGRX8`, `props=NULL`: `IHDR(ct=2, RGB)`, `sRGB(intent=0)`, `eXIf(68B)`, `IDAT`, `IEND` (`480B`).
  - `kCGImagePropertyDPIWidth`/`DPIHeight = 144.0` 지정 시: `pHYs(5669x5669, unit=1)`와 `eXIf(120B: 0x011a XRes=144/1, 0x011b YRes=144/1, 0x0128 ResUnit=2)`가 추가된다. 미지정 시 `pHYs`는 쓰지 않는다.

## 3. 글자 배치·줄 나누기·커서 위치 (`CoreText`)

시스템 글꼴 생성·굵게/기울임(`AppleSDGothicNeo` 기울임 `NULL`)·혼합 스크립트 줄 높이 변동·`CFAttributedString` 생성/해제와 `NoCopy` 회피·유한 조판 옵션(`kCTTypesetterOptionAllowUnboundedLayout`)은 `docs/research/text-render.md` 1.1~1.7을 그대로 따른다. 아래는 M2 구현에 필요한 추가 실측 세부다.

### 3.1 시스템·고정폭 글꼴과 고정폭 대체 글꼴

`CTFontCreateUIFontForLanguage(uiType, size, NULL)` (`CoreText/CTFont.h:301-329,388-406`, `size=0.0`이면 OS 기본 크기):

| `uiType` | `size` | PostScript 이름 (실측) | 실제 크기(pt) | ascent / descent / leading | `symbolicTraits` |
|---|---:|---|---:|---|---|
| `kCTFontUIFontSystem` (`2`) | `0.0` | `.SFNS-Regular` | `13.00` | `12.57 / 2.74 / 0.00` | `0x0` |
| `kCTFontUIFontEmphasizedSystem` (`3`) | `0.0` | `.SFNS-Bold` | `13.00` | `12.57 / 2.74 / 0.00` | `0x2` (Bold) |
| `kCTFontUIFontUserFixedPitch` (`1`) | `0.0` | `Menlo-Regular` | `10.00` | `9.28 / 2.36 / 0.00` | `0x80000400` (Mono) |
| `kCTFontUIFontUserFixedPitch` (`1`) | `13.0` | `Menlo-Regular` | `13.00` | `12.07 / 3.07 / 0.00` | `0x80000400` (Mono) |

- **고정폭 한글·이모지 자동 대체 실측**: `Menlo-Regular 13pt`에 `"fn main() 한글 <U+1F600> <U+1F469+ZWJ+U+1F4BB>"`(UTF-16 21단위)을 넘기면 6개 `CTRun`으로 자동 분할된다 — 라틴·공백 `Menlo-Regular`, 한글 `AppleSDGothicNeo-Regular`, 이모지·ZWJ 이모지 `AppleColorEmoji`(`kCTFontTraitColorGlyphs = 0x2000` 설정, 글리프 각 1개). 시스템 글꼴 대체는 `text-render.md` 6.1 참고.

### 3.2 `CFAttributedString` 핵심 속성

- `kCTFontAttributeName` (`"NSFont"`, `CTFontRef`, `CTStringAttributes.h:35`): 생략 시 Helvetica 12pt 기본값.
- `kCTForegroundColorAttributeName` (`"CTForegroundColor"`, `CGColorRef`, `CTStringAttributes.h:126`): 생략 시 검정.
- `kCTForegroundColorFromContextAttributeName` (`"CTForegroundColorFromContext"`, `CFBooleanRef`, `CTStringAttributes.h:52`): `kCFBooleanTrue`로 설정하면 `CTLineDraw` 시점의 컨텍스트 채움색을 사용한다(실측: 빨강 채움색으로 119px 채색 확인). 테마 전환·선택 강조 색만 바꿀 때 `CTLine`을 다시 만들지 않고 재사용할 수 있다.
- `kCTUnderlineStyleAttributeName` (`"NSUnderline"`, `CFNumberRef` SInt32, `CTStringAttributes.h:196,304-325`)와 `kCTUnderlineColorAttributeName` (`"CTUnderlineColor"`, `CGColorRef`, `CTStringAttributes.h:217`): IME 조합 중 밑줄(`kCTUnderlineStyleSingle=1`)에 쓴다.

### 3.3 줄 나누기(`CTTypesetter`)와 커서 위치(`CTLine`) 경계 실측

- **줄 나누기 경계(`CTTypesetterSuggestLineBreak`·`SuggestClusterBreak`, `CTTypesetter.h:225,276`)**:
  - `"Hello 한글 world\nNext line"` 실측: `w=1000` → 둘 다 `15`(강제 개행 `\n` 포함 위치에서 정지), `w=80` → `line_break=9`(단어 경계) vs `cluster_break=10`, `w=20` → `2/2`, `w=0` 및 `w=-10` → 둘 다 `1`(최소 1클러스터 전진해 무한 루프 방지).
  - 공백 없는 긴 영단어 `"Supercalifragilisticexpialidocious"` `w=80` → 둘 다 `12`(단어가 폭을 넘으면 자동으로 클러스터 분할).
  - 빈 문자열 `""`: `CTTypesetterCreateWithAttributedStringAndOptions` 비NULL, `SuggestLineBreak=0`, `CTLineGetTypographicBounds=(0, 0, 0, 0)`, `CTLineGetOffsetForStringIndex(0)=0.00`, `CTLineGetStringIndexForPosition(0,0)=kCFNotFound(-1)`.
- **UTF-16 단위·전역 인덱스·`kestrel-text` ⑧ 연계(`CTLine.h:455-504`)**:
  - 모든 `CFIndex`·`CFRange`는 **UTF-16 코드 단위**다. `"A한<U+1F600>B"`(UTF-16 길이 5, 폭 `50.44pt`) 실측: `GetOffsetForStringIndex`는 `idx=-1→0.00`, `0→0.00`, `1→9.28`, `2→21.39`, `3`(서로게이트 내부)→`41.39`, `4→41.39`, `5→50.44`, `6/100→50.44`를 돌려준다(줄 끝 서로게이트 내부의 `0.00` 함정은 `text-render.md` 1.3 참고). `GetStringIndexForPosition`은 `x<0→0`, `x>w→5`(줄 끝), 빈 줄 `-1`을 돌려준다.
  - **래핑된 둘째 줄은 문단 전역 인덱스를 쓴다(실측)**: `CTTypesetterCreateLine(ts, CFRange { location: 9, length: 9 })`에서 `CTLineGetStringRange`는 `9..18`이며, `CTLineGetOffsetForStringIndex`에 `0`을 넘기면 범위 밖으로 `0.00`을, 전역 인덱스 `9`/`11`/`18`을 넘겨야 `0.00`/`18.54`/`63.13`을 돌려준다. `CTLineGetStringIndexForPosition`도 전역 인덱스 `9`/`11`/`18`을 반환한다.
  - **연계 규칙**: `kestrel-text`의 `utf16::from_utf8_offset`·`to_utf8_offset`·`to_utf8_offset_floor`·`range_to_utf8`(`docs/spec/kestrel-text.md` ⑧)은 문단 전체 `&str` 기준으로 적용하고, 호출 전후에 `kestrel-text::segment::graphemes` 경계로 스냅해 서로게이트·결합 문자 내부 조회를 원천 차단한다.

## 4. 그리기 기본형과 색 (`CoreGraphics`)

| 범주 | 핵심 함수 (모두 `CoreGraphics/CGContext.h`·`CGPath.h`·`CGColor.h`) | 주의 사항·실측 |
|---|---|---|
| 사각형 | `CGContextFillRect`(400), `CGContextStrokeRect`(411), `CGContextStrokeRectWithWidth`(417), `CGContextClearRect`(423) | `Stroke`는 선 중심이 경계에 걸쳐 1px 선은 `0.5/scale` 정렬 필요 |
| 둥근 사각형 | `CGPathCreateWithRoundedRect`(CGPath.h:113) → `CGContextAddPath`(301) → `CGContextFillPath`(384)/`StrokePath`(396)/`DrawPath`(375) → `CGPathRelease`(162) | **반지름 사전 클램프 필수**(실측: `100×40`에 `r=(25,25)` 전달 시 `NULL`은 아니나 `r=(20,20)`과 다른 픽셀 생성, `r=(-5,5)`는 직사각형으로 퇴화). 호출 전 `0 <= r <= min(w,h)/2` 및 `w>0, h>0` 강제 |
| 선·원 | `CGContextMoveToPoint`(227), `CGContextAddLineToPoint`(234), `CGContextStrokePath`(396), `CGContextStrokeLineSegments`(449), `CGContextSetLineWidth`(183), `SetLineCap`(189), `SetLineJoin`(195), `FillEllipseInRect`(429), `StrokeEllipseInRect`(435) | 다수 선분은 `StrokeLineSegments` 일괄 호출 |
| 잘라내기 | `CGContextClipToRect`(509), `CGContextAddPath` + `CGContextClip`(457) | `ClipToRect`는 현재 경로를 비운다(`CGContext.h:506`). 클립 해제는 `SaveGState`/`RestoreGState`로만 가능 |
| 상태 저장·복원 | `CGContextSaveGState`(141), `CGContextRestoreGState`(148) | **비포함 상태 주의**(`clang` 실측): `CTM`과 클립은 복원되나 **현재 경로(`pathEmpty=0`)·`textMatrix`·`textPosition`은 복원되지 않는다**(`CGContext.h:138,220`) |
| 이미지 | `CGContextDrawImage`(682), `CGContextSetInterpolationQuality`(718) | 뒤집힌 CTM에서는 국소 y 반전 필요(1.2절). `Medium=4`, `High=3`(순서 비단조, `CGContext.h:64-65`) |
| 색·합성 | `CGColorCreateSRGB`(CGColor.h:52, macOS 10.15+), `CGColorRelease`(105), `CGContextSetFillColorWithColor`(524), `SetStrokeColorWithColor`(530), `SetAlpha`(210), `SetBlendMode`(215) | sRGB 비트맵에서는 `SetRGBFillColor`(`DeviceRGB`)와 동일(`[204,128,51,255]`)하나, Display P3 창에서 `DeviceRGB`는 색이 틀어지므로 **항상 `CGColorCreateSRGB` 사용** |

## 5. 글자 부드럽게 하기·감마 설정과 화면 밖 결과 차이

`CGContextSetAllows*` 4종은 컨텍스트 속성(GState 미포함), `CGContextSetShould*` 4종은 GState 속성이며 둘 다 `true`여야 동작한다(`CGContext.h:922-993`). `14pt .SFNS-Regular`("Kestrel 에이전트 0123456789 AaGg") 실측 결과(기준: `kCGColorSpaceSRGB`, `BGRA8`, 불투명 배경 선채움, 4종 모두 `true`):

| 비교 조건 | 라이트 2x (다른 px / max) | 다크 2x (다른 px / max) | 라이트 1x (다른 px / max) | 다크 1x (다른 px / max) |
|---|---:|---:|---:|---:|
| 미설정 기본값 (`def`) | `0 / 0` | `0 / 0` | `0 / 0` | `0 / 0` |
| `ShouldSmoothFonts = false` | `3,092 / 101` | `3,457 / 179` | `1,393 / 57` | `1,526 / 108` |
| `ShouldSubpixelPositionFonts = false` | `1,702 / 113` | `1,680 / 110` | `1,208 / 150` | `1,257 / 147` |
| `ShouldSubpixelQuantizeFonts = false` | `2,622 / 111` | `2,623 / 112` | `1,230 / 73` | `1,252 / 72` |
| `BGRX8` 불투명 포맷 (`NoneSkipFirst`) | `0 / 0` | `0 / 0` | `0 / 0` | `0 / 0` |
| `kCGColorSpaceLinearSRGB` (감마 1.0) | `4,448 / 35` | `96,000 / 29` | `1,378 / 35` | `24,000 / 29` |
| `kCGColorSpaceDisplayP3` | `3,581 / 1` | `96,000 / 1` | `963 / 1` | `24,000 / 1` |

- **투명 배경 스무딩 함정**: 배경을 채우지 않은 투명 비트맵에서 `smooth=true` vs `false`는 `3,489px (max 208)` 차이를 낸다. 스무딩은 배경 밝기를 기준으로 굵기를 보정하므로, 화면 밖 비트맵에서도 반드시 불투명 배경을 먼저 채운 뒤 글자를 그린다.
- **감마·색 공간**: `LinearSRGB`는 8비트에서 어두운 영역 양자화와 감마 차이로 전 픽셀이 크게 어긋나므로 쓰지 않는다. `DisplayP3`는 sRGB 색 변환으로 ±1LSB 차이가 나므로 화면 밖 기준 색 공간은 `kCGColorSpaceSRGB`로 고정하고, 안티앨리어싱·스무딩·서브픽셀 8개 함수를 컨텍스트 생성 직후 명시적으로 `true` 고정한다.

## 6. 시간 측정 (`1440×900pt @2x`, 60줄)

측정 장면: `2880×1800px` `BGRA8` sRGB 비트맵, 3단 레이아웃 배경·사이드바·둥근 카드 10개·구분선 4개 + 한글·영문·고정폭 혼합 60줄. `rustc --edition 2024 -O` 빌드, 5회 실행 중앙값(Apple Silicon `arm64`, macOS 27.2.1):

| 단계 | 1차 실행 중앙값 (ms) | 2차 프로세스 중앙값 (ms) | 비고 |
|---|---:|---:|---|
| 컨텍스트 생성 + 배경·카드 10개·선 4개 | `1.820` | `1.674` | `CGBitmapContextCreate` + 채움·경로 |
| `CTLine` 60줄 생성 (`CFAttributedString` 포함) | `2.190` | `2.215` | 1줄당 약 `0.037ms` |
| `CTLineDraw` 60줄 (신규 줄, 국소 반전) | `0.591` | `0.600` | 첫 회 콜드 `3.84~4.83ms`(글리프 캐시 워밍업) |
| `CTLineDraw` 60줄 (캐시, `SetTextMatrix` B방식) | `0.560` | — | 전체 배경 채움 포함 `0.723ms` (콜드 `2.16`/`3.44ms`) |
| `CGBitmapContextCreateImage` + 메모리 PNG | `34.258` | `35.091` | `1,019,560B`, 디스크 쓰기 별도 `0.309ms` |
| 전체 합계 (렌더 + 메모리 PNG) | `38.688` | `39.510` | `--render` CLI 1회 실행 예산으로 충분 |

- **포맷별 PNG 인코딩 5회 중앙값**: `BGRA8` `34.26~35.09ms` (`1,019,560B`) ≈ `RGBA8` `34.82~35.77ms` (`1,030,683B`) ≪ `BGRX8` `84.95~85.14ms` (`933,758B`). `BGRX8`은 용량을 8.4% 줄이는 대신 인코딩이 2.4배 느려 기본 포맷은 `BGRA8`이 유리하다.
- **`PLAN.md` 3.7 목표 대비**: 한 프레임 그리기 목표 `8ms` 이하에 대해, 캐시된 `CTLine` 기준 배경+60줄 그리기는 `~2.4ms`(재조판 포함 `~4.6ms`)로 여유 있게 충족한다. PNG 인코딩(`~35ms`)은 오프라인 검증(`--render`)에만 쓰인다.

## 7. 스냅숏 시험 전략

- **같은 기기 결정성**: 동일 기기·OS에서 2개 프로세스 10회 + 이전 산출물 모두 PNG 바이트 SHA-256이 100% 일치했다(2장).
- **macOS 판 변경 시 달라지는 근거**: `docs/research/text-render.md` 4.1의 4가지 요인(시스템 글꼴 업데이트, 스무딩·서브픽셀 기본값, 색 공간, 러너 환경)에 더해 ImageIO의 PNG 필터·zlib 압축기 버전이 바뀌면 픽셀이 같아도 `IDAT` 바이트가 달라진다. 로컬(macOS 27.2)과 GitHub Actions CI 러너(macOS 15, `docs/security/THREAT_MODEL.md` 5장)는 OS 판이 다르므로 PNG 바이트 일치 비교는 CI에서 유지할 수 없다.
- **디스플레이 리스트 글 스냅숏(기본) + PNG 허용 오차 비교(보조) 장단점**:

| 방식 | 장점 | 단점·위험 | Kestrel 역할 |
|---|---|---|---|
| 표시 목록 글 스냅숏 (가짜 글자 측정기) | OS·글꼴·러너 무관 100% 결정적, 수 ms 실행, 배치·클립·색·커서 회귀 정확 포착 | FFI 선언 오류, 좌표 뒤집힘, 글꼴 대체 실패, 스무딩 결함은 잡지 못함 | **1계층 CI 필수 관문** (`kestrel-ui`) |
| PNG 허용 오차 비교 (예: 디코딩 픽셀 채널 차/비율) | 실제 CG/CT 래스터·좌표·이모지·클립 회귀 검출, OS 마이너 차이를 오차 범위로 흡수 | 작은 글자 1자 누락이 전체 픽셀 비율(예: 0.5%)에 묻히는 미탐, OS 메이저 업데이트 때 기준 PNG 갱신 부담 | **보조 회귀 검증**(동일 기기·고정 OS 비교). CI에서는 PNG 스모크(디코딩·크기·비공백·색 샘플)만 강제하고 시각 검수는 `--render --demo`·실화면 ux-qa로 수행 |

## 8. 이미지 읽기 한도와 허용 형식 제한

`docs/PLAN.md` 2.2·SEC-6·`docs/security/THREAT_MODEL.md` T-13 기준: 파일 `20MB` 이하, 가로·세로 각 `10,000px` 이하, PNG·JPEG만 허용, 형식 제한을 걸지 못하면 디코딩 금지, 화면 크기 축소본으로 디코딩.

1. **파일 읽기와 머리 바이트 선확인**: `kestrel-sys`의 `Dir` 핸들(`O_NOFOLLOW_ANY`)로 `20MB` 상한 안에 읽은 뒤 PNG(`\x89PNG\r\n\x1a\n`)·JPEG(`\xff\xd8\xff`) 매직 바이트를 ImageIO 호출 전에 먼저 검사한다.
2. **허용 형식 제한(`CGImageSourceSetAllowableTypes`, `ImageIO/CGImageSource.h:627`, macOS 14.2+)**:
   - `["public.png", "public.jpeg"]` `CFArray`를 넘긴다. **핵심 실측(`rustc --edition 2024 -O` ImageIO 탐침)**: 첫 호출은 `OSStatus = 0`(`noErr`)을 반환하지만 **두 번째 호출은 `-50`(`paramErr`)을 반환하며 무시된다**(`CGImageSource.h:616,623`). 따라서 `std::sync::OnceLock<Result<(), i32>>`로 프로세스당 정확히 1회 초기화하고, `Err`이면 모든 이미지 디코딩을 거부한다.
   - 제한 적용 후 실측: `GIF89a`와 `TIFF`는 모두 `CGImageSourceGetType=NULL`, `GetCount=0`, `GetStatus=-4(kCGImageStatusInvalidData)`, `CreateImageAtIndex=NULL`로 차단되었다.
   - 참고: 소스별 옵션 키 `kCGImageSourceAllowableTypes`(`CGImageSource.h:111`)는 **macOS 27.0+ 전용**이므로 macOS 14.2 대상에서는 쓸 수 없다.
3. **디코드 전 가로·세로 화소 검사(`CGImageSourceCopyPropertiesAtIndex`, `CGImageSource.h:129,331,414`)**:
   - `CFDataCreate` → `CGImageSourceCreateWithData(data, NULL)` → `CGImageSourceGetType`이 `"public.png"` 또는 `"public.jpeg"`이고 `GetCount >= 1`인지 확인한다.
   - 옵션 `{ kCGImageSourceShouldCache: kCFBooleanFalse }`로 `CGImageSourceCopyPropertiesAtIndex(src, 0, opts)`를 호출해 `kCGImagePropertyPixelWidth`·`kCGImagePropertyPixelHeight`·`kCGImagePropertyOrientation`(`ImageIO/CGImageProperties.h:160,166,212`)을 `CFNumberGetValue(..., kCFNumberSInt64Type)`으로 읽는다.
   - **실측(`rustc --edition 2024 -O` ImageIO 탐침)**: 실제 `10,001×2` PNG(`0.538ms`)·JPEG(`0.102ms`)와 `IHDR` 변조 `200×100` PNG(`0.058ms`)는 픽셀을 풀지 않고 헤더 크기를 반환했다. 손상 PNG와 `10,001×10,001` 변조 PNG는 `CopyPropertiesAtIndex`가 `NULL`(`0.033~0.049ms`)을 반환했다. 따라서 **`props == NULL`, 키 누락, 값 `<= 0`, 값 `> 10_000`은 모두 실패로 처리(fail-closed)**하고 디코딩을 진행하지 않는다.
4. **축소 디코딩과 EXIF 회전(`CGImageSourceCreateThumbnailAtIndex`, `CGImageSource.h:234,246,258,460`)**:
   - 옵션 `{ kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceThumbnailMaxPixelSize: max_px, kCGImageSourceCreateThumbnailWithTransform: true, kCGImageSourceShouldCacheImmediately: true }`를 넘긴다. 실측: `160×80` `Orientation=6`(90도 회전) JPEG에서 `props=(160x80, ori=6)` 확인 후 `max_px=80` 썸네일이 `40×80`으로 자동 회전·축소되었다.

## 9. C 시그니처·Rust FFI·상수·소유권 표 및 C 탐침 대조 목록

### 9.1 소유권 규칙과 핵심 FFI 표

- **CF 소유권(`CoreFoundation/CFBase.h:778-781`)**: 이름에 `Create`·`Copy`가 있으면 호출자 소유(`NULL` 검사 필수, 해제 시 `CFRelease` 또는 전용 `*Release`). `Get` 함수는 빌림 참조이므로 해제 금지(보관 시 `CFRetain` 후 해제). **`CFRelease(NULL)`은 크래시**하며, `CGContextRelease`/`CGColorRelease`/`CGColorSpaceRelease`/`CGPathRelease`/`CGImageRelease`는 `NULL` 안전이나 `kestrel-sys`는 `NonNull<c_void>` RAII 래퍼로 `NULL` 진입 자체를 막는다.
- 공통 불투명 핸들: `*const c_void`(불변 `Ref`) / `*mut c_void`(`CGContextRef`, `CFMutableDataRef`, `CGImageDestinationRef`). `CGFloat = f64`, `CFIndex = isize`, `CFOptionFlags = usize`, `Boolean = u8`, `bool = bool`, `OSStatus = i32`.

| 함수 | C 원형 요약 (SDK 헤더:줄) | Rust FFI 반환·주의 | 소유권 |
|---|---|---|---|
| `CFRelease` / `CFRetain` | `void CFRelease(CFTypeRef)` / `CFTypeRef CFRetain(CFTypeRef)` (`CFBase.h:778,781`) | `()` / `*const c_void` (비NULL) | 해제 / +1 |
| `CFStringCreateWithBytes` | `(CFAllocatorRef, const UInt8*, CFIndex, CFStringEncoding, Boolean)` (`CFString.h:186`) | `CFStringRef` (nullable) | Create |
| `CFDataCreate` / `CreateMutable` | `(CFAllocatorRef, const UInt8*, CFIndex)` / `(CFAllocatorRef, CFIndex)` (`CFData.h:25,35`) | `CFDataRef` / `CFMutableDataRef` | Create |
| `CFDataGetLength` / `GetBytePtr` | `(CFDataRef) -> CFIndex` / `const UInt8*` (`CFData.h:41,44`) | `isize` / `*const u8` (빈 데이터 시 NULL 가능) | Get |
| `CFArrayCreate` | `(CFAllocatorRef, const void**, CFIndex, const CFArrayCallBacks*)` (`CFArray.h:174`) | `CFArrayRef` (`&kCFTypeArrayCallBacks`) | Create |
| `CFDictionaryCreate` / `GetValue` | `(..., const void**, const void**, CFIndex, kcb, vcb)` / `(dict, key)` (`CFDictionary.h:285,514`) | `CFDictionaryRef` / `*const c_void` (nullable) | Create / Get |
| `CFNumberCreate` / `GetValue` | `(alloc, CFNumberType, const void*)` / `(num, CFNumberType, void*) -> Boolean` (`CFNumber.h:73,104`) | `CFNumberRef` / `u8` (`!=0` 성공) | Create / — |
| `CFAttributedStringCreate` | `(CFAllocatorRef, CFStringRef, CFDictionaryRef)` (`CFAttributedString.h:50`) | `CFAttributedStringRef` (nullable) | Create |
| `CFAttributedStringCreateMutable` / `ReplaceString` / `SetAttribute` | `(alloc, maxLen)` / `(aStr, CFRange, CFStringRef)` / `(aStr, CFRange, key, val)` (`CFAttributedString.h:106,113,130`) | `CFMutableAttributedStringRef` / `()` (`CFRange` UTF-16) | Create / — |
| `CGColorSpaceCreateWithName` / `Release` | `(CFStringRef) -> CGColorSpaceRef` (`CGColorSpace.h:324,335`) | nullable (`kCGColorSpaceSRGB`) | Create / 해제 |
| `CGColorCreateSRGB` / `Release` | `(CGFloat, CGFloat, CGFloat, CGFloat) -> CGColorRef` (`CGColor.h:52,105`) | macOS 10.15+, `f64×4` | Create / 해제 |
| `CGBitmapContextCreate` | `(void*, size_t, size_t, size_t, size_t, CGColorSpaceRef, CGBitmapInfo)` (`CGBitmapContext.h:76`) | `CGContextRef` (nullable, `usize×4, u32`) | Create |
| `CGBitmapContextGetData` / `GetBytesPerRow` | `(CGContextRef) -> void*` / `size_t` (`CGBitmapContext.h:183,208`) | `*mut u8` / `usize` | Get |
| `CGBitmapContextCreateImage` | `(CGContextRef) -> CGImageRef` (`CGBitmapContext.h:252`) | `CGImageRef` (nullable, `CGImageRelease`) | Create |
| `CGContextRelease` / `SaveGState` / `RestoreGState` | `(CGContextRef)` (`CGContext.h:141,148,895`) | `()` | 해제 / — |
| `CGContextScaleCTM` / `TranslateCTM` | `(CGContextRef, CGFloat, CGFloat)` (`CGContext.h:155,163`) | `()` | — |
| `CGContextFillRect` / `StrokeRect` / `ClipToRect` | `(CGContextRef, CGRect)` (`CGContext.h:400,411,509`) | `()` (`CGRect` 값 전달) | — |
| `CGContextSetFillColorWithColor` / `SetStrokeColorWithColor` | `(CGContextRef, CGColorRef)` (`CGContext.h:524,530`) | `()` | — |
| `CGContextSetLineWidth` / `SetLineCap` / `SetLineJoin` | `(c, CGFloat)` / `(c, CGLineCap)` / `(c, CGLineJoin)` (`CGContext.h:183,189,195`) | `()` (`u32`/`i32` 4B) | — |
| `CGContextMoveToPoint` / `AddLineToPoint` / `StrokePath` | `(c, CGFloat, CGFloat)` / `(c)` (`CGContext.h:227,234,396`) | `()` | — |
| `CGContextStrokeLineSegments` | `(CGContextRef, const CGPoint*, size_t)` (`CGContext.h:449`) | `()` (`count`는 점 개수, 짝수) | — |
| `CGContextAddPath` / `FillPath` / `DrawPath` / `Clip` | `(c, CGPathRef)` / `(c)` / `(c, CGPathDrawingMode)` / `(c)` (`CGContext.h:301,375,384,457`) | `()` | — |
| `CGContextDrawImage` / `SetInterpolationQuality` | `(c, CGRect, CGImageRef)` / `(c, CGInterpolationQuality)` (`CGContext.h:682,718`) | `()` | — |
| `CGContextSetTextMatrix` / `SetTextPosition` | `(c, CGAffineTransform)` / `(c, CGFloat, CGFloat)` (`CGContext.h:811,823`) | `()` (GState 비포함) | — |
| `CGContextSetAllows*` / `SetShould*` (안티앨리어싱·스무딩·서브픽셀 8종) | `(CGContextRef, bool)` (`CGContext.h:922-993`) | `()` (`bool` 1B) | — |
| `CGPathCreateWithRoundedRect` / `Release` | `(CGRect, CGFloat, CGFloat, const CGAffineTransform*)` (`CGPath.h:113,162`) | `CGPathRef` (반지름 사전 클램프) | Create / 해제 |
| `CGImageGetWidth` / `GetHeight` / `Release` | `(CGImageRef) -> size_t` / `void` (`CGImage.h:308,314,296`) | `usize` / `()` | — / 해제 |
| `CTFontCreateUIFontForLanguage` | `(CTFontUIFontType, CGFloat, CFStringRef) -> CTFontRef` (`CTFont.h:403`) | nullable (`u32, f64`) | Create |
| `CTFontGetAscent` / `GetDescent` / `GetLeading` | `(CTFontRef) -> CGFloat` (`CTFont.h:862,874,886`) | `f64` | — |
| `CTTypesetterCreateWithAttributedStringAndOptions` | `(CFAttributedStringRef, CFDictionaryRef) -> CTTypesetterRef` (`CTTypesetter.h:131`) | **nullable** (비정상 유니코드 거부) | Create |
| `CTTypesetterSuggestLineBreak` / `SuggestClusterBreak` | `(CTTypesetterRef, CFIndex, double) -> CFIndex` (`CTTypesetter.h:225,276`) | `isize` (UTF-16 길이) | — |
| `CTTypesetterCreateLine` | `(CTTypesetterRef, CFRange) -> CTLineRef` (`CTTypesetter.h:176`) | `CTLineRef` (범위 사전 검증 필수) | Create |
| `CTLineCreateWithAttributedString` / `Draw` | `(CFAttributedStringRef) -> CTLineRef` / `(CTLineRef, CGContextRef)` (`CTLine.h:142,308`) | `CTLineRef` / `()` | Create / — |
| `CTLineGetTypographicBounds` / `GetStringRange` | `(line, *mut f64×3) -> double` / `(line) -> CFRange` (`CTLine.h:254,352`) | `f64` / `CFRange` (전역 UTF-16) | — |
| `CTLineGetOffsetForStringIndex` / `GetStringIndexForPosition` | `(line, CFIndex, *mut CGFloat) -> CGFloat` / `(line, CGPoint) -> CFIndex` (`CTLine.h:463,501`) | `f64` / `isize` (`kCFNotFound=-1`) | — |
| `CGImageSourceSetAllowableTypes` | `(CFArrayRef) -> OSStatus` (`CGImageSource.h:627`, macOS 14.2+) | `i32` (`0` 성공, 재호출 `-50`) | — |
| `CGImageSourceCreateWithData` / `GetType` / `GetCount` | `(CFDataRef, CFDictionaryRef)` / `(isrc) -> CFStringRef` / `size_t` (`CGImageSource.h:331,372,386`) | nullable / Get(nullable) / `usize` | Create / Get / — |
| `CGImageSourceCopyPropertiesAtIndex` | `(CGImageSourceRef, size_t, CFDictionaryRef) -> CFDictionaryRef` (`CGImageSource.h:414`) | nullable (`CFRelease`) | Copy |
| `CGImageSourceCreateThumbnailAtIndex` | `(CGImageSourceRef, size_t, CFDictionaryRef) -> CGImageRef` (`CGImageSource.h:460`) | nullable (`CGImageRelease`) | Create |
| `CGImageDestinationCreateWithData` / `AddImage` / `Finalize` | `(CFMutableDataRef, CFStringRef, size_t, CFDictionaryRef)` / `(dst, img, props)` / `(dst) -> bool` (`CGImageDestination.h:155,205,241`) | nullable / `()` / `bool` | Create / — / — |

### 9.2 C 탐침(`clang`) ABI 대조 목록 (`kestrel-sys` 시험용)

`clang -Wall -Wextra -Werror -arch arm64 -mmacosx-version-min=14.2`로 프레임워크(`CoreFoundation`, `CoreGraphics`, `CoreText`, `ImageIO`)를 링크해 대조한 실측값:

- **스칼라·열거형 크기·정렬(B)**: `Boolean`(1/1), `OSStatus`·`CGBitmapInfo`·`CGImageAlphaInfo`·`CGImageComponentInfo`·`CGImageByteOrderInfo`·`CGLineCap`·`CGLineJoin`·`CGPathDrawingMode`·`CGBlendMode`·`CGInterpolationQuality`·`CTFontUIFontType`·`CTFontSymbolicTraits`·`CTUnderlineStyle`·`CTUnderlineStyleModifiers`·`CTLineTruncationType`·`CGImageSourceStatus`·`CFStringEncoding`(모두 4/4), `CGFloat`·`CFIndex`·`CFOptionFlags`·`CFTypeID`·`CTLineBoundsOptions`·`CFNumberType`(모두 8/8).
- **구조체 크기·정렬·필드 오프셋(B)**:
  - `CGPoint`(16/8): `x@0(8)`, `y@8(8)` · `CGSize`(16/8): `width@0(8)`, `height@8(8)`
  - `CGRect`(32/8): `origin@0(16)`, `size@16(16)` · `CFRange`(16/8): `location@0(8)`, `length@8(8)`
  - `CGAffineTransform`(48/8): `a@0`, `b@8`, `c@16`, `d@24`, `tx@32`, `ty@40` (각 8B)
- **상수 값**:
  - 비트맵: `AlphaNone=0`, `PremultipliedLast=1`, `PremultipliedFirst=2`, `NoneSkipLast=5`, `NoneSkipFirst=6`, `ByteOrder32Little=0x2000`, `ByteOrder32Big=0x4000`, `ByteOrder32Host=0x2000`, `ComponentFloat=0x100`.
  - 그리기: `LineCap(Butt=0, Round=1, Square=2)`, `LineJoin(Miter=0, Round=1, Bevel=2)`, `PathMode(Fill=0, EOFill=1, Stroke=2, FillStroke=3, EOFillStroke=4)`, `BlendMode(Normal=0, Multiply=1, Clear=16, Copy=17, SourceAtop=20, PlusLighter=27)`, `Interpolation(Default=0, None=1, Low=2, High=3, Medium=4)`.
  - 글자·CF·ImageIO: `UIFont(User=0, UserFixedPitch=1, System=2, EmphasizedSystem=3, SmallSystem=4)`, `Trait(Italic=1, Bold=2, MonoSpace=0x400, ColorGlyphs=0x2000)`, `Underline(None=0, Single=1, Thick=2, Double=9, Dot=0x100, Dash=0x200)`, `kCFStringEncodingUTF8=0x08000100`, `kCFNotFound=-1`, `CFNumber(SInt32=3, SInt64=4, Float64=6, Int=9, CGFloat=16)`, `ImageStatus(UnexpectedEOF=-5, InvalidData=-4, UnknownType=-3, Complete=0)`.
- **외부 `CFStringRef` 심볼 대조**: `kCGColorSpaceSRGB`, `kCTFontAttributeName`, `kCTForegroundColorAttributeName`, `kCTForegroundColorFromContextAttributeName`, `kCTUnderlineStyleAttributeName`, `kCTUnderlineColorAttributeName`, `kCTTypesetterOptionAllowUnboundedLayout`, `kCGImagePropertyPixelWidth`, `kCGImagePropertyPixelHeight`, `kCGImagePropertyOrientation`, `kCGImagePropertyDPIWidth`, `kCGImagePropertyDPIHeight`, `kCGImageSourceCreateThumbnailFromImageAlways`, `kCGImageSourceThumbnailMaxPixelSize`, `kCGImageSourceCreateThumbnailWithTransform`, `kCGImageSourceShouldCache`, `kCGImageSourceShouldCacheImmediately`가 비NULL이고 링크되는지 확인.

## 10. Kestrel 적용 결론·위험·미검증

### 10.1 적용 결론

1. **화면 밖 컨텍스트 표준**: `kCGColorSpaceSRGB` + `BGRA8`(`0x2002`) + `bpr=0` + `Scale(scale, scale)` + `Translate(0, H_pt)` + `Scale(1, -1)` + 8개 안티앨리어싱/스무딩/서브픽셀 플래그 명시 `true` + 불투명 배경 선채움.
2. **글자·이미지 방향 규약**: 뒤집힌 CTM에서 `CTLineDraw`는 `CGContextSetTextMatrix({1, 0, 0, -1, x, y})`로 그려 이모지 1px 어긋남과 GState 오버헤드를 없애고, `CGContextDrawImage`만 `SaveGState`/`RestoreGState`로 국소 y 반전한다.
3. **안전한 FFI 경계(`kestrel-sys`)**: 모든 `Create`/`Copy` 반환값을 `NonNull` RAII 래퍼로 감싸고, `CGPathCreateWithRoundedRect` 반지름 클램프, `CTTypesetter` `NULL` 처리, `CTLine` 전역 UTF-16 인덱스와 `kestrel-text` 문자소 경계 정렬, `CGImageSourceSetAllowableTypes` `OnceLock` 1회 초기화(실패 시 디코딩 전면 차단)와 `CopyPropertiesAtIndex` fail-closed 검사를 강제한다.
4. **2계층 스냅숏**: CI 필수 관문은 `kestrel-ui` 디스플레이 리스트 글 스냅숏으로 두고, `--render` PNG는 크래시·크기·디코딩 스모크와 시각 검수에 쓴다.

### 10.2 주요 위험

| 위험 | 대응 |
|---|---|
| `CGImageSourceSetAllowableTypes` 중복 호출 시 `-50` 반환 | `OnceLock`으로 프로세스당 1회만 호출하고 결과를 캐시 |
| `CTLine` 래핑 둘째 줄의 전역 UTF-16 인덱스 혼동 | `CTLineGetStringRange().location` 기준으로 문단 `&str`에서 `kestrel-text::utf16` 변환 |
| `CGContextRestoreGState`가 경로·`textMatrix`·`textPosition` 미복원 | 그리기 명령마다 명시적 `SetTextMatrix`와 `BeginPath`/경로 소비 보장 |
| `CGPathCreateWithRoundedRect` 과대·음수 반지름 왜곡 | 호출 전 `0 <= r <= min(w,h)/2` 클램프, 비양수 사각형 무시 |
| 로컬·CI 간 macOS 판 차이로 PNG 바이트 불일치 | CI 관문은 디스플레이 리스트 스냅숏으로 분리 |

### 10.3 미검증 항목

1. **macOS 14.2 실기 검증**: 모든 실측은 macOS 27.2.1 단일 환경에서 수행했으며, 최소 대상 macOS 14.2(및 CI macOS 15)에서의 `CTLineDraw` 이모지 1px 차이·`CGPathCreateWithRoundedRect` 과대 반지름 동작·PNG 메타데이터 청크 일치 여부는 미검증이다.
2. **서로 다른 macOS 버전 간 실제 PNG 픽셀 오차 폭**: 단일 기기에서만 측정해 버전 간 구체적 허용 오차 임계값은 미실측이다.
3. **실창(`NSView`·`CALayer`·Display P3)과 화면 밖(`CGBitmapContext`·sRGB) 간 글자 스무딩 차이**: 창을 띄우지 않는 조건이므로 M2 최소 창 관문에서 비교한다.
4. **비정상 유니코드 입력에서 `CTTypesetterCreateWithAttributedStringAndOptions`의 실제 `NULL` 임계치**: 헤더 명세로만 확인했고 실제 `NULL`을 유발하는 합성 입력은 미검증이다.
5. **실제 고압축 유효 `10,001×10,001` PNG 및 CMYK·프로그레시브 JPEG 디코딩**: 실측은 `10,001×2` 유효 PNG/JPEG, `10,001×10,001` 변조 PNG(`NULL` 반환), `Orientation=6` JPEG에 한정했다.
