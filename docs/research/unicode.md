# M1 `kestrel-text` 유니코드 자료와 규칙 조사

- 확인 날짜: 2026-12-19
- 대상 환경: macOS 27.2.1(APFS, `arm64`), `MacOSX.sdk`(`xcrun --show-sdk-path`), `rustc 1.97.1`, `python3` 3.14(`unicodedata.unidata_version = 16.0.0`), `clang`
- 전제: 외부 crate 0개(`docs/PLAN.md` 1.3·3.4). `cargo xtask gen-unicode`가 UCD 자료로 정적 범위 표를 만들고, 생성된 표와 적합성 시험 자료가 공개 저장소에 들어갈 수 있다.
- 표기 규약: macOS SDK 헤더 경로는 `xcrun --show-sdk-path` 기준 상대 경로다(`Foundation.framework/Headers/...`, `CoreFoundation.framework/Headers/...`, `AppKit.framework/Headers/...`는 모두 `System/Library/Frameworks/` 아래). 문서 본문에는 실제 이모지 글리프 대신 유니코드 코드 포인트 표기(`U+1F600` 등)를 쓴다.
- 결정: 자료 반입 위치·표 형식·API는 `docs/spec/kestrel-text.md`가 정한다. 이 문서의 권고와 다르면 명세를 따른다.
- 메인 실측(2026-12-19): 아래 9.3의 미검증 1~3은 `unicode.org`에서 직접 내려받아 닫았다(4.1절). 4는 대조하지 않았다.
- 제약 고지: 본 조사 환경은 외부 네트워크가 차단된 샌드박스이며 권한 상승 없이 수행했다. 따라서 공식 규격·변경 이력·2차 매니페스트 수치는 웹 검색으로 확인했고, 한글 3.12·호환 자모·APFS·`NSString`/`CFString` UTF-16 대리 쌍·이진 탐색 비교 횟수는 로컬 임시 폴더 실험으로 직접 검증했으나, `unicode.org`에서 UCD 18.0.0 원문을 직접 내려받아 바이트 크기·전체 줄 수·인접 병합 후 정확 범위 수를 세는 작업은 미검증이다(9.3절).

## 1. 최신 유니코드 판과 UAX #29 판 (2026-12 기준)

| 항목 | 값 | 출처 |
|---|---|---|
| 최신 유니코드 표준 | **Unicode 18.0.0** (신규 문자 13,047자 추가, 후속 18.0.1/18.1 없음) | `https://www.unicode.org/versions/Unicode18.0.0/`, `https://www.unicode.org/Public/UCD/latest/ReadMe.txt` |
| Unicode 18.0.0 배포일 | **2026-09-16** | `https://www.unicode.org/versions/Unicode18.0.0/` |
| 최신 UAX #29 판 | **Revision 49** (Unicode 18.0.0 동기화) | `https://www.unicode.org/reports/tr29/tr29-49.html` |
| UAX #29 Rev 49 문서 날짜 | **2026-09-01** | `https://www.unicode.org/reports/tr29/tr29-49.html` |
| 직전 주요 판 | Unicode 17.0.0 (2025-09-09) / UAX #29 Revision 47 | `https://www.unicode.org/versions/Unicode17.0.0/`, `https://www.unicode.org/reports/tr29/tr29-49.html` |

### 최근 판(Rev 45~49) UAX #29 주요 변경 이력

- **Revision 49 (Unicode 18.0.0, 2026-09-01)**:
  - **규칙 GB9c 변경**(UTC #187 합의 `[187-C47]`, `L2/26-093`, `L2/26-096` 5.1절): 기존 15.1~17.0의 앞선 `InCB=Consonant` 선행 문맥 요구를 제거해 `\p{InCB=Linker} \p{InCB=Extend}* × \p{InCB=Consonant}`로 단순화했다. 구판 규칙으로 구현하면 18.0.0 시험 모음에서 실패한다.
  - `Indic_Conjunct_Break`(`InCB`) 파생 규칙이 `Script` 대신 `Script_Extensions`를 반영하도록 개선되었다(벵골어 등 정밀도 향상).
  - 3장에 문자 수 상한 관련 주석이 추가되었고, 4.2.1절 주석이 4.2.2절로 분리되었다.
- **Revision 47 (Unicode 17.0.0, 2025-09-09)**: `Word_Break=ALetter` 파생에 `U+00B8 CEDILLA` 추가(`[184-C27]`).
- **Revision 45 (Unicode 16.0.0)**: `GCB=V`에 Kirat Rai 모음 기호 추가, GB6~GB8 설명 보강, `InCB=Extend` 파생 오류 수정.

출처: `https://www.unicode.org/reports/tr29/tr29-49.html`, `https://www.unicode.org/L2/L2026/` (`L2/26-093`, `L2/26-096`).

## 2. 문자소 경계 규칙 (GB1~GB999)과 필요 속성·파일

확장 문자소 클러스터(Extended Grapheme Cluster) 기준이다. 표기에서 `÷`는 경계 허용(분할), `×`는 경계 금지(결합), `sot`는 문자열 시작, `eot`는 문자열 끝을 뜻한다. 규칙은 위에서 아래로 먼저 일치하는 하나를 적용한다(`https://www.unicode.org/reports/tr29/tr29-49.html`).

### 2.1 규칙 목록 (UAX #29 Rev 49, 3.1.1절)

| 규칙 | 식 | 설명 | 필요 속성 |
|---|---|---|---|
| GB1 | `sot ÷ Any` | 빈 문자열이 아니면 시작에서 분할 | 없음 |
| GB2 | `Any ÷ eot` | 빈 문자열이 아니면 끝에서 분할 | 없음 |
| GB3 | `CR × LF` | CRLF 사이를 끊지 않음 | `GCB`: `CR`, `LF` |
| GB4 | `(Control \| CR \| LF) ÷` | 제어 문자·CR·LF 뒤에서 분할 | `GCB`: `Control`, `CR`, `LF` |
| GB5 | `÷ (Control \| CR \| LF)` | 제어 문자·CR·LF 앞에서 분할 | `GCB`: `Control`, `CR`, `LF` |
| GB6 | `L × (L \| V \| LV \| LVT)` | 한글 초성·모음·음절 시퀀스 유지 | `GCB`: `L`, `V`, `LV`, `LVT` |
| GB7 | `(LV \| V) × (V \| T)` | 한글 중성·종성 시퀀스 유지 | `GCB`: `LV`, `V`, `T` |
| GB8 | `(LVT \| T) × T` | 한글 종성 시퀀스 유지 | `GCB`: `LVT`, `T` |
| GB9 | `× (Extend \| ZWJ)` | 결합 확장 문자·ZWJ 앞에서 끊지 않음 | `GCB`: `Extend`, `ZWJ` |
| GB9a | `× SpacingMark` | 공간 결합 표지 앞에서 끊지 않음(확장 클러스터) | `GCB`: `SpacingMark` |
| GB9b | `Prepend ×` | 선행 표지 뒤에서 끊지 않음(확장 클러스터) | `GCB`: `Prepend` |
| GB9c | `\p{InCB=Linker} \p{InCB=Extend}* × \p{InCB=Consonant}` | 인도계 결합 자음(연결자 뒤 확장 0개 이상 + 자음) 유지(확장 클러스터, **Rev 49 변경**) | `InCB`: `Linker`, `Extend`, `Consonant` |
| GB11 | `\p{Extended_Pictographic} Extend* ZWJ × \p{Extended_Pictographic}` | 이모지 ZWJ 시퀀스 유지 | `Extended_Pictographic`, `GCB`: `Extend`, `ZWJ` |
| GB12 | `sot (RI RI)* RI × RI` | 문두에서 홀수 번째 지역 지시자(국기) 쌍 결합 | `GCB`: `Regional_Indicator` |
| GB13 | `[^RI] (RI RI)* RI × RI` | 비-RI 뒤 홀수 번째 지역 지시자 쌍 결합 | `GCB`: `Regional_Indicator` |
| GB999 | `Any ÷ Any` | 그 밖의 모든 경계에서 분할 | 없음 |

- **GB10 이력**: 구 `E_Base`/`E_Modifier` 규칙이던 GB10은 Unicode 11.0에서 삭제되었으며 Rev 49에도 존재하지 않는다.
- **GB9c 버전 주의**: Unicode 15.1~17.0(Rev 43~47)에서는 `\p{InCB=Consonant} [\p{InCB=Extend} \p{InCB=Linker}]* \p{InCB=Linker} [\p{InCB=Extend} \p{InCB=Linker}]* × \p{InCB=Consonant}`로 선행 `InCB=Consonant`를 요구했다. Unicode 18.0.0(Rev 49, `[187-C47]`)에서는 선행 자음 요구가 없어져 상태 기계가 `Linker` 관측 여부 + 후속 `InCB=Extend` 추적만으로 단순해진다.
- **속성 직교성 주의**: `Grapheme_Cluster_Break`(`GCB`, 14종: `Other` + 표의 13종), `Indic_Conjunct_Break`(`InCB`, 4종: `None`·`Linker`·`Consonant`·`Extend`), `Extended_Pictographic`(불리언)은 서로 배타적이지 않다. 예를 들어 `U+200D`는 `GCB=ZWJ`이면서 `InCB=Extend`에 해당하고, 결합 비라마는 `GCB=Extend`이면서 `InCB=Linker`에 해당한다. 단일 열거형으로 합치려 하지 말고 비트필드 또는 별도 표로 조회해야 한다.

### 2.2 문자소 경계에 필요한 UCD 파일 (Unicode 18.0.0)

| 파일 이름 | 포함 속성 | 공식 URL (`unicode.org`) | 크기(바이트) | 전체 줄 수 | 데이터 레코드 수 (2차 출처) |
|---|---|---|---|---|---|
| `GraphemeBreakProperty.txt` | `Grapheme_Cluster_Break` (13종, 기본 `Other`) | `https://www.unicode.org/Public/18.0.0/ucd/auxiliary/GraphemeBreakProperty.txt` | 미검증(추정 약 150~250 KB) | 미검증 | 1,435건 |
| `DerivedCoreProperties.txt` | `Indic_Conjunct_Break` (`InCB`: `Linker`·`Consonant`·`Extend`) 외 다수 | `https://www.unicode.org/Public/18.0.0/ucd/DerivedCoreProperties.txt` | 미검증(추정 **> 1 MiB**) | 미검증 | 13,601건(전체 속성 합계) |
| `emoji-data.txt` | `Extended_Pictographic` (총 2,830 요소) 외 이모지 속성 | `https://www.unicode.org/Public/18.0.0/ucd/emoji/emoji-data.txt` | 미검증(추정 약 120~200 KB) | 미검증 | 1,243건(전체 속성 합계) |

- 출처: URL은 `https://www.unicode.org/Public/18.0.0/ucd/`, `Extended_Pictographic` 총 요소 수 `2830`은 `https://www.unicode.org/Public/18.0.0/ucd/emoji/emoji-data.txt` 검색 결과, 데이터 레코드 수는 2차 출처 `https://github.com/roc-lang/unicode` (`vendor/unicode/manifest.json`, Unicode 18.0.0 고정 기록). 바이트 크기와 주석 포함 전체 줄 수는 직접 내려받기 불가로 미검증이다.

## 3. 단어 경계 규칙 (WB1~WB999)과 필요 속성·파일

UAX #29 Rev 49 4.1절(Default Word Boundary Specification) 기준이다(`https://www.unicode.org/reports/tr29/tr29-49.html`).

### 3.1 매크로 (Table 3a)

- `AHLetter = (ALetter | Hebrew_Letter)`
- `MidNumLetQ = (MidNumLet | Single_Quote)`

### 3.2 규칙 목록 (UAX #29 Rev 49, 4.1.1절)

| 규칙 | 식 | 설명 | 필요 속성 |
|---|---|---|---|
| WB1 | `sot ÷ Any` | 시작에서 분할 | 없음 |
| WB2 | `Any ÷ eot` | 끝에서 분할 | 없음 |
| WB3 | `CR × LF` | CRLF 사이 유지 | `WB`: `CR`, `LF` |
| WB3a | `(Newline \| CR \| LF) ÷` | 줄바꿈 뒤에서 분할 | `WB`: `Newline`, `CR`, `LF` |
| WB3b | `÷ (Newline \| CR \| LF)` | 줄바꿈 앞에서 분할 | `WB`: `Newline`, `CR`, `LF` |
| WB3c | `ZWJ × \p{Extended_Pictographic}` | 이모지 ZWJ 시퀀스 유지 | `WB`: `ZWJ`, `Extended_Pictographic` |
| WB3d | `WSegSpace × WSegSpace` | 가로 공백 연속 유지 | `WB`: `WSegSpace` |
| WB4 | `X (Extend \| Format \| ZWJ)* → X` | `sot`·`CR`·`LF`·`Newline` 바로 뒤를 제외하고 `Extend`·`Format`·`ZWJ` 무시(`Any × (Extend \| Format \| ZWJ)` 효과 포함) | `WB`: `Extend`, `Format`, `ZWJ` |
| WB5 | `AHLetter × AHLetter` | 문자 연속 유지(한글 완성형 포함) | `WB`: `ALetter`, `Hebrew_Letter` |
| WB6 | `AHLetter × (MidLetter \| MidNumLetQ) AHLetter` | 단어 중간 문장부호 앞 유지(예: `don't`, `e.g.`) | `WB`: `ALetter`, `Hebrew_Letter`, `MidLetter`, `MidNumLet`, `Single_Quote` |
| WB7 | `AHLetter (MidLetter \| MidNumLetQ) × AHLetter` | 단어 중간 문장부호 뒤 유지 | WB6과 동일 |
| WB7a | `Hebrew_Letter × Single_Quote` | 히브리 문자 뒤 작은따옴표 유지 | `WB`: `Hebrew_Letter`, `Single_Quote` |
| WB7b | `Hebrew_Letter × Double_Quote Hebrew_Letter` | 히브리 문자 사이 큰따옴표 앞 유지 | `WB`: `Hebrew_Letter`, `Double_Quote` |
| WB7c | `Hebrew_Letter Double_Quote × Hebrew_Letter` | 히브리 문자 사이 큰따옴표 뒤 유지 | `WB`: `Hebrew_Letter`, `Double_Quote` |
| WB8 | `Numeric × Numeric` | 숫자 연속 유지 | `WB`: `Numeric` |
| WB9 | `AHLetter × Numeric` | 문자 뒤 숫자 유지(예: `A3`) | `WB`: `ALetter`, `Hebrew_Letter`, `Numeric` |
| WB10 | `Numeric × AHLetter` | 숫자 뒤 문자 유지(예: `3a`) | WB9와 동일 |
| WB11 | `Numeric (MidNum \| MidNumLetQ) × Numeric` | 소수점·천 단위 쉼표 뒤 숫자 유지(예: `3.14`, `1,000`) | `WB`: `Numeric`, `MidNum`, `MidNumLet`, `Single_Quote` |
| WB12 | `Numeric × (MidNum \| MidNumLetQ) Numeric` | 소수점·쉼표 앞 숫자 유지 | WB11과 동일 |
| WB13 | `Katakana × Katakana` | 가타카나 연속 유지 | `WB`: `Katakana` |
| WB13a | `(AHLetter \| Numeric \| Katakana \| ExtendNumLet) × ExtendNumLet` | 밑줄(`_`) 등 연결자 앞 유지 | `WB`: `ALetter`, `Hebrew_Letter`, `Numeric`, `Katakana`, `ExtendNumLet` |
| WB13b | `ExtendNumLet × (AHLetter \| Numeric \| Katakana)` | 연결자 뒤 유지 | WB13a와 동일 |
| WB15 | `sot (RI RI)* RI × RI` | 문두 지역 지시자 쌍 결합 | `WB`: `Regional_Indicator` |
| WB16 | `[^RI] (RI RI)* RI × RI` | 비-RI 뒤 지역 지시자 쌍 결합 | `WB`: `Regional_Indicator` |
| WB999 | `Any ÷ Any` | 그 밖의 모든 경계에서 분할 | 없음 |

- **WB14 이력**: 구 `E_Base`/`E_Modifier` 규칙이던 WB14는 Unicode 11.0에서 삭제되었으며 Rev 49에도 존재하지 않는다.
- **WB4 구현 주의**: WB4는 WB3d 다음에 적용된다. `sot`·`CR`·`LF`·`Newline` 바로 뒤에 온 `Extend`/`Format`/`ZWJ`는 흡수되지 않고 독립 문자로 남는다. 또한 WB6·WB7·WB7b·WB7c·WB11·WB12는 다음 유효 문자를 1단계 이상 미리 보기(lookahead)해야 하며, 그 사이에 끼어 있는 `Extend`/`Format`/`ZWJ`를 건너뛰고 판정해야 한다. 단 WB3c(`ZWJ × Extended_Pictographic`)는 WB4보다 먼저 평가되므로 `ZWJ` 직후가 `Extended_Pictographic`이면 붙는다.
- **한국어·CJK 동작 특성**: `WordBreakProperty.txt`에서 현대 한글 완성형 전체(`AC00..D7A3`)는 `ALetter` 단일 범위로 지정되어 있어 한글 어절은 WB5로 묶인다. 반면 한자(`Ideographic=Yes`)와 히라가나는 기본 `Other`여서 WB999로 글자마다 분할되며, 가타카나는 WB13으로 묶인다. 이는 `docs/PLAN.md` 3.4 `kestrel-search`(라틴 단어 + 한글·CJK 2-gram) 설계와 부합한다.

### 3.3 단어 경계에 필요한 UCD 파일 (Unicode 18.0.0)

| 파일 이름 | 포함 속성 | 공식 URL (`unicode.org`) | 크기(바이트) | 전체 줄 수 | 데이터 레코드 수 (2차 출처) |
|---|---|---|---|---|---|
| `WordBreakProperty.txt` | `Word_Break` (18종: `CR`·`LF`·`Newline`·`Extend`·`ZWJ`·`Regional_Indicator`·`Format`·`Katakana`·`Hebrew_Letter`·`ALetter`·`Single_Quote`·`Double_Quote`·`MidNumLet`·`MidLetter`·`MidNum`·`Numeric`·`ExtendNumLet`·`WSegSpace`, 기본 `Other`) | `https://www.unicode.org/Public/18.0.0/ucd/auxiliary/WordBreakProperty.txt` | 미검증(추정 약 150~250 KB) | 미검증 | 1,449건 |
| `emoji-data.txt` | `Extended_Pictographic` (WB3c 공용, 2.2절과 동일 파일) | `https://www.unicode.org/Public/18.0.0/ucd/emoji/emoji-data.txt` | 미검증(추정 약 120~200 KB) | 미검증 | 1,243건(전체 속성 합계) |

- 출처: URL은 `https://www.unicode.org/Public/18.0.0/ucd/`, 레코드 수는 2차 출처 `https://github.com/roc-lang/unicode` (`vendor/unicode/manifest.json`).

## 4. 적합성 시험 파일 (`GraphemeBreakTest.txt`·`WordBreakTest.txt`)

| 파일 | 공식 URL (Unicode 18.0.0) | 사례 수 (2차 출처) | 크기·전체 줄 수 |
|---|---|---|---|
| `GraphemeBreakTest.txt` | `https://www.unicode.org/Public/18.0.0/ucd/auxiliary/GraphemeBreakTest.txt` | **853건** | 미검증 |
| `WordBreakTest.txt` | `https://www.unicode.org/Public/18.0.0/ucd/auxiliary/WordBreakTest.txt` | **1,944건** | 미검증 |

- 출처: URL은 `https://www.unicode.org/Public/18.0.0/ucd/auxiliary/`, 사례 수는 2차 출처 `https://github.com/roc-lang/unicode` (`vendor/unicode/manifest.json`, Unicode 18.0.0).

### 파일 형식과 파싱 규칙

- 인코딩은 UTF-8이며 빈 줄과 `#`로 시작하는 줄은 주석이다.
- 각 시험 줄은 `#` 앞쪽이 시험 데이터, `#` 뒤쪽이 사람용 설명(문자 이름, 속성, 적용 규칙 번호)이다.
- 시험 데이터는 경계 기호와 16진 유니코드 스칼라 값(4~6자리)이 공백으로 번갈아 나온다.
  - `÷` (`U+00F7`, DIVISION SIGN): 이 위치에 **경계가 있어야 함**(분할).
  - `×` (`U+00D7`, MULTIPLICATION SIGN): 이 위치에 **경계가 없어야 함**(결합).
  - 모든 사례는 맨 앞에 `÷`(GB1/WB1), 맨 뒤에 `÷`(GB2/WB2)가 붙는다.
  - 예시(설명 열 생략): `÷ 000D × 000A ÷` (CRLF 1개 클러스터), `÷ 0061 × 0062 ÷` (`ab` 1개 단어).
- **대리 코드포인트 미포함**: 과거 Unicode 판에는 `D800` 같은 고아 대리가 `Control`로 들어 있어 UTF-8 구현과 충돌했으나, 현행 UAX #29는 대리 코드포인트를 `Other`로 분류하고 `GraphemeBreakTest.txt`에서 제거했다(`https://www.unicode.org/reports/tr29/`). 따라서 모든 사례의 16진 코드포인트를 Rust `char::from_u32`로 읽어 UTF-8 `String`으로 조합한 뒤 바이트 오프셋 경계 목록을 대조하면 된다.

### 4.1 메인 실측 (2026-12-19, `curl`로 `https://www.unicode.org/Public/18.0.0/ucd/`에서 받음)

| 파일 | 바이트 | SHA-256 |
|---|---:|---|
| `auxiliary/GraphemeBreakProperty.txt` | 100,009 | `0839dcb79e4ac639ecd538b1abf7c9d22e3f9dd265b7e182d33627aa4d75b45a` |
| `auxiliary/WordBreakProperty.txt` | 116,210 | `8dbfa17063e11084201f33c3e76d485d3b9166930c71db8e39ed1c9234171aec` |
| `emoji/emoji-data.txt` | 108,719 | `80d00f8e616a0ef27fd6b8de3b758c06383b5d917e2977709578e68baf733bf1` |
| `DerivedCoreProperties.txt` | 1,159,889 | `09c928886a178fcafd93c29e4bd59073a058e5a100b716d425cb563ab50f68c9` |
| `auxiliary/GraphemeBreakTest.txt` | 137,090 | `b0cf047ee94485bbdc846de2b902f5f8a815f6b674f9d04223cddadd91c9df31` |
| `auxiliary/WordBreakTest.txt` | 322,136 | `3dd70c071781276067c680d87303f60434adce7b067bd063194af374edad86a5` |
| `https://www.unicode.org/license.txt` | 1,995 | `e7a93b009565cfce55919a381437ac4db883e9da2126fa28b91d12732bc53d96` |

- 시험 사례: `GraphemeBreakTest.txt` 853줄, `WordBreakTest.txt` 1,944줄(`÷`로 시작하는 줄).
- 공식 해시 파일: `ucd/` 폴더 목록에 해시·서명 파일이 없다.
- 범위 수(독립 Python 집계, 값이 같고 바로 이어지는 범위를 합침): GCB 1,435건 → 1,392개, WB 1,449건 → 1,114개, InCB 515건 → 483개, Extended_Pictographic 455건 → 156개.
- GB9c 문구는 `https://www.unicode.org/reports/tr29/tr29-49.html`(Revision 49, Unicode 18.0.0, 2026-09-01) 원문과 같다.

## 5. 저장소 반입 조건 (라이선스·범위·무결성)

### 5.1 Unicode License v3 요구 사항

- 공식 전문: `https://www.unicode.org/license.txt` (SPDX 식별자: `Unicode-3.0`, 저작권 표기 `Copyright © 1991-2026 Unicode, Inc.`).
- 허용 범위: 데이터 파일(Data Files)과 소프트웨어의 사용·복제·수정·병합·게시·배포·판매를 무상으로 제한 없이 허용한다.
- **필수 조건**: 아래 둘 중 하나를 충족해야 한다.
  - **(a)** 데이터 파일이나 소프트웨어의 모든 사본에 저작권 및 허가 고지 전문을 포함한다.
  - **(b)** **연관 문서(associated Documentation)**에 저작권 및 허가 고지 전문을 포함한다.
- **상표·홍보 제한**: 서면 허가 없이 저작권자의 이름을 광고나 홍보에 사용할 수 없다.
- **Kestrel 주석 금지 규칙과의 조화**: `cargo xtask check-comments`(`docs/spec/repo.md` 2장 ②)는 모든 `.rs` 파일의 주석과 `#[doc]`을 금지하므로 생성된 Rust 표 파일 안에 라이선스 주석을 넣을 수 없다. 따라서 **조항 (b)**에 따라 `tests/data/unicode/LICENSE`(평문이라 `check-comments` 대상 아님)에 Unicode License v3 전문을 원문 그대로 두고, `docs/spec/kestrel-text.md`에서 해당 파일을 가리킨다(README에는 프로젝트 설명만 둔다).

### 5.2 원본 파일 반입 vs 생성 표만 반입

`docs/spec/repo.md` 1장의 `xtask` 공통 파일 읽기 규칙에 따라 **저장소 안의 검사 대상 파일은 1 MiB를 넘으면 `cargo xtask ci`가 실패한다**(`scan-secrets`가 저장소 모든 일반 파일을 읽으며 1 MiB 초과 시 실패).

| 대상 | 저장소 반입 여부 | 근거 |
|---|---|---|
| 생성된 Rust 범위 표 (`crates/kestrel-text/src/tables.rs`) | **반입** | 주석 없음, 오프라인 빌드·CI 재현성 보장, 크기 수십 KB(1 MiB 미만) |
| 적합성 시험 파일 (`GraphemeBreakTest.txt`, `WordBreakTest.txt`) | **반입** (`tests/data/unicode/`) | `docs/PLAN.md` 1.3·3.3에서 시험 자료 저장소 반입 명시. 오프라인 `cargo test`에서 2,797건(2차 출처 기준) 전수 검증. 단 내려받기 시 각 파일이 1 MiB 미만인지 실측 확인 필수 |
| 라이선스·출처 매니페스트 (`tests/data/unicode/LICENSE`, `MANIFEST.txt`) | **반입** | Unicode License v3 조항 (b) 충족 및 원본 URL·버전·SHA-256 기록 |
| 원본 속성 파일 4종 (`GraphemeBreakProperty.txt`, `WordBreakProperty.txt`, `DerivedCoreProperties.txt`, `emoji-data.txt`) | **미반입** | `DerivedCoreProperties.txt`(전체 13,601 레코드)는 주석 포함 시 **1 MiB 상한 초과 위험**이 크며, Kestrel이 쓰는 속성은 `InCB`·`Extended_Pictographic` 등 일부뿐이다. `cargo xtask gen-unicode <로컬 폴더>`가 로컬 원본을 검증·파싱해 `tables.rs`를 결정적으로 재생성하면 충분하다 |

### 5.3 내려받은 파일의 무결성 확인

- **공식 해시 현황**: `L2/17-406`("Unicode Data Publication Security", 2017-10-23)에서 `SHASUM512.txt` 및 GPG 서명(`.asc`) 도입이 제안되었고 CLDR·ICU 배포판은 해시 매니페스트를 제공하나, `unicode.org/Public/<버전>/ucd/`의 UCD 개별 텍스트 파일은 전통적으로 별도 공식 `SHA256SUMS`/`SHASUM512.txt` 없이 HTTPS 전송에 의존해 배포된다(`https://www.unicode.org/Public/18.0.0/`, `L2/17-406`). Unicode 18.0.0 UCD 디렉터리에 공식 해시 파일이 추가되었는지는 직접 내려받기 차단으로 미검증이다.
- **Kestrel 검증 절차**:
  1. 최초 반입 시 `https://www.unicode.org/Public/18.0.0/ucd/`(또는 `UCD.zip`)에서 직접 HTTPS로 내려받고, 공식 개발 저장소 `https://github.com/unicode-org/unicodetools`의 해당 릴리스 태그와 대조한다.
  2. 내려받은 파일 6종의 SHA-256을 `shasum -a 256`으로 계산해 `tests/data/unicode/MANIFEST.txt`에 고정한다(참고: 2차 출처 `roc-lang/unicode` 매니페스트가 기록한 Unicode 18.0.0 SHA-256과 교차 비교 가능).
  3. `cargo xtask gen-unicode`는 입력 파일의 SHA-256을 `kestrel-base`의 SHA-256 구현(또는 표준 라이브러리 자체 구현)으로 검증하고, 하나라도 일치하지 않으면 코드 생성을 거부한다.

## 6. 한글 처리 (조합·분해·초성·정규화)

### 6.1 유니코드 3.12절 음절 조합·분해 공식과 상수

출처: The Unicode Standard 18.0.0, Chapter 3, Section 3.12 Conjoining Jamo Behavior (`https://www.unicode.org/versions/Unicode18.0.0/core-spec/chapter-3/`).

```rust
const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = V_COUNT * T_COUNT;
const S_COUNT: u32 = L_COUNT * N_COUNT;
```

- 범위: 완성형 음절 `U+AC00..=U+D7A3`(`S_COUNT = 11,172`, 이 중 LV 399자 + LVT 10,773자), 현대 첫소리 `L` `U+1100..=U+1112`(19자), 가운뎃소리 `V` `U+1161..=U+1175`(21자), 끝소리 `T` `U+11A8..=U+11C2`(27자, `T_BASE = 0x11A7`이므로 `TIndex = 1..=27`).
- **정준 분해 (3.12.2절, 완성형 `s` → NFD 자모)**:
  - `SIndex = s - S_BASE` (`0 <= SIndex < 11172`)
  - `LPart = L_BASE + SIndex / N_COUNT` (`N_COUNT = 588`)
  - `VPart = V_BASE + (SIndex % N_COUNT) / T_COUNT` (`T_COUNT = 28`)
  - `TIndex = SIndex % T_COUNT`
  - `TIndex == 0`이면 `<LPart, VPart>`(2자), `TIndex > 0`이면 `<LPart, VPart, T_BASE + TIndex>`(3자).
- **정준 조합 (3.12.3절, NFD 자모 → 완성형 `s`)**:
  - `L + V → LV`: `0 <= LIndex < 19`이고 `0 <= VIndex < 21`이면 `LV = S_BASE + (LIndex * N_COUNT) + (VIndex * T_COUNT)`.
  - `LV + T → LVT`: `LV`가 `U+AC00..=U+D7A3`이고 `(LV - S_BASE) % T_COUNT == 0`이며 `1 <= TIndex < 28`이면 `LVT = LV + TIndex`.
  - 중간에 비-자모 starter나 차단 결합 문자(non-starter)가 끼어 있으면 조합하지 않는다.
- **전수 검증 결과**: `python3`(Unicode 16.0.0 내장 `unicodedata.normalize`)로 전체 **11,172음절**을 위 수식과 대조한 결과 `lv=399`, `lvt=10773`, `nfd_mismatch=0`, `nfc_mismatch=0`이었다(실행: `ulimit -f 204800` + `timeout 30 python3` 전수 대조 스크립트). 한글 3.12 음절 집합과 공식은 Unicode 2.0 이후 불변이다.
- **옛한글 자모 주의**: UAX #29의 `GCB` `L`/`V`/`T`에는 옛한글(`U+1113..=U+115F`, `U+1176..=U+11A7`, `U+11C3..=U+11FF`, Hangul Jamo Extended-A `U+A960..=U+A97C`, Extended-B `U+D7B0..=U+D7FB`)이 포함되므로 문자소 경계(GB6~GB8)는 UCD 표를 따르고, 3.12 음절 조합·분해는 현대 `L(19)·V(21)·T(27)` 범위만 대상으로 한다.

### 6.2 초성 추출: 겹자음과 호환 자모 처리

한글 입력·검색 경로에는 세 종류의 코드 포인트가 섞여 들어온다.

| 입력 종류 | 코드 범위 | 개수 | 특징 |
|---|---|---|---|
| 완성형 음절 | `U+AC00..=U+D7A3` | 11,172 | `LIndex = (cp - 0xAC00) / 588`로 초성 19종(`0..=18`) 직접 산출 |
| 첫가끝 초성 자모(NFD) | `U+1100..=U+1112` | 19 | `LIndex = cp - 0x1100`으로 1:1 대응 |
| 호환 자모 자음(Compatibility Jamo) | `U+3131..=U+314E` | **30** | macOS 2벌식 IME가 단독 초성 질의(`ㅇㅈㅌ`)를 입력할 때 내보내는 블록. 초성 19자 사이에 **종성 전용 겹받침 11자**가 끼어 있어 연속 인덱스가 아님 |

`python3`으로 `U+3131..=U+314E` 30자를 전수 열거해 확인한 매핑 규칙은 다음과 같다.

1. **쌍자음(된소리) 5종**: `ㄲ(U+3132, LIndex=1)`, `ㄸ(U+3138, 4)`, `ㅃ(U+3143, 8)`, `ㅆ(U+3146, 10)`, `ㅉ(U+3149, 13)`.
   - 이들은 19개 초성에 속하는 독립 자음이다. 문서 제목의 초성 추출 시 `까 → ㄲ`, `쌍 → ㅆ`처럼 **단일 초성으로 유지**한다(`ㄱㄱ`으로 쪼개지 않는다).
2. **종성 전용 겹받침 11종**: `ㄳ(U+3133)`, `ㄵ(U+3135)`, `ㄶ(U+3136)`, `ㄺ(U+313A)`, `ㄻ(U+313B)`, `ㄼ(U+313C)`, `ㄽ(U+313D)`, `ㄾ(U+313E)`, `ㄿ(U+313F)`, `ㅀ(U+3140)`, `ㅄ(U+3144)`.
   - 완성형 음절의 초성 자리에는 절대 나타나지 않는다.
   - **빠른 전환 초성 검색(`M4`)의 중요 함정**: 사용자가 `"검색"`을 찾으려고 2벌식 IME로 `ㄱ` 다음 `ㅅ`을 연속 입력하면 macOS IME가 이를 단일 호환 자모 `ㄳ(U+3133)`으로 조합해 버린다. 따라서 **초성 검색 질의 정규화**에서는 겹받침 11자를 구성 자음 두 개(`ㄳ → ㄱㅅ`, `ㄵ → ㄴㅈ`, `ㄶ → ㄴㅎ`, `ㄺ → ㄹㄱ`, `ㄻ → ㄹㅁ`, `ㄼ → ㄹㅂ`, `ㄽ → ㄹㅅ`, `ㄾ → ㄹㅌ`, `ㄿ → ㄹㅍ`, `ㅀ → ㄹㅎ`, `ㅄ → ㅂㅅ`)로 분해해 매칭해야 한다.
3. **정규 출력 표현**: 문서 색인과 질의 양쪽 모두 19개 표준 초성(호환 자모 배열 `[ㄱ, ㄲ, ㄴ, ㄷ, ㄸ, ㄹ, ㅁ, ㅂ, ㅃ, ㅅ, ㅆ, ㅇ, ㅈ, ㅉ, ㅊ, ㅋ, ㅌ, ㅍ, ㅎ]` 또는 `u8` 인덱스 `0..19`)으로 통일하면 완성형(NFC)·NFD 자모·호환 자모 입력이 동일한 키로 매칭된다.

### 6.3 정규화(NFC·NFD)가 한글 밖에서도 필요한지 판단 근거

- **macOS APFS 실측 결과**(`ulimit -f 204800` + `timeout 30 python3` 임시 폴더 실험):
  - NFC 파일명(`U+AC00` + `.txt`)을 만들면 `readdir`(`os.listdir`)이 NFC 바이트 그대로 반환하고, NFD 경로(`U+1100 U+1161` + `.txt`)로 `stat`/`open`해도 열린다(`open_via_nfd=True`).
  - 반대로 NFD 파일명을 만들면 `readdir`이 **NFD 바이트 그대로** 반환하고, NFC 경로로도 열린다(`open_via_nfc=True`).
  - 즉 APFS는 경로 조회는 정규화 비구분이지만 **디렉터리 목록 바이트는 생성 당시 형태를 보존**한다. Finder·HFS+ 이관·압축 해제·외부 도구가 만든 NFD 파일명이 볼트에 들어오면 파일 열기는 되더라도, 메모리 내 문자열 해시맵 비교(`kestrel-vault` 위키링크·백링크·이름 바꾸기, `kestrel-search` 색인)에서는 NFC 노트 본문과 **불일치**한다.
- **한글 밖 사례**: `python3` 대조에서 라틴 발음 구별 기호(`é`: `U+00E9` vs `U+0065 U+0301`), 일본어 탁점(`が`: `U+304C` vs `U+304B U+3099`), 베트남어·유럽어 인명/외래어 노트 파일명과 본문에서도 동일한 NFC/NFD 불일치가 발생한다.
- **비용 대 효과 판단**:
  - **한글 전용 NFC/NFD(3.12절)**: 생성 표 **0바이트**, 코드 약 40줄, O(n) 실행으로 한국어 볼트 문제의 대부분을 해결한다.
  - **전체 UAX #15 NFC/NFD**: `UnicodeData.txt`(정준 결합 클래스 CCC + 정준 분해 매핑, 원본 약 1.9 MB 추정)와 `DerivedNormalizationProps.txt`(`Full_Composition_Exclusion`, `NFC_QC`)에서 약 수천 개 항목의 표를 더 생성해야 한다.
  - **권장안**: M1 `kestrel-text`에서는 **한글 3.12 NFC/NFD**를 기본 제공한다. 한글 외 라틴 발음 구별 기호·가나 탁점 등의 NFD 파일명/위키링크 일치가 필요해지는 M3(`kestrel-vault`) 명세 시점에, 플랫폼 독립성을 유지하려면 `gen-unicode`에 최소 UAX #15 NFC 표를 추가하고(원본 `UnicodeData.txt`는 1 MiB 초과이므로 미반입), macOS 전용 경계 정규화로 족하면 `kestrel-macos`의 `CFStringNormalize`를 보조로 검토한다(단 `kestrel-vault` 단위 시험의 OS 독립성 측면에서는 `gen-unicode` 소형 표가 유리하다).

## 7. UTF-16 위치: AppKit(`NSString`) 단위와 대리 쌍 경계 문제

### 7.1 AppKit·Core Foundation의 위치 단위

- `unichar`는 `typedef unsigned short unichar;`로 정의된 **16비트 UTF-16 코드 단위**다(`Foundation.framework/Headers/NSString.h:33`).
- `NSString.length`는 UTF-16 코드 단위 수이며(`NSString.h:207`), `NSRange { NSUInteger location; NSUInteger length; }` (`Foundation.framework/Headers/NSRange.h:13-16`)와 `CFRange` (`CoreFoundation.framework/Headers/CFString.h:461`) 모두 UTF-16 코드 단위 오프셋·길이로 해석된다.
- `NSTextInputClient` 11개 메서드(`selectedRange`, `markedRange`, `insertText:replacementRange:`, `setMarkedText:selectedRange:replacementRange:`, `attributedSubstringForProposedRange:actualRange:`, `firstRectForCharacterRange:actualRange:`, `characterIndexForPoint:`) 역시 전부 UTF-16 단위다(`AppKit.framework/Headers/NSTextInputClient.h:33-77`, `docs/research/appkit.md` 3.2절).
- BMP(`U+0000..=U+FFFF`, ASCII·한글 완성형·NFD 자모 각 1자)는 UTF-16 **1단위**, 보충 평면(`U+10000..=U+10FFFF`, 다수 이모지·확장 한자)은 상위 대리(`0xD800..=0xDBFF`) + 하위 대리(`0xDC00..=0xDFFF`) **2단위**다.

### 7.2 대리 쌍 경계에서 발생하는 문제 (macOS 27.2.1 실측)

`clang -fobjc-arc -framework Foundation -framework CoreFoundation`으로 헤드리스 프로브(`ulimit -f 204800`, `timeout 30`)를 실행해 실측한 결과와 `docs/research/text-render.md`(1.3·6.3절)의 Core Text 실측을 종합하면 네 가지 구체적 결함 경로가 있다.

| 사례 | UTF-8 바이트 | UTF-16 단위 | 코드 단위 목록 |
|---|---:|---:|---|
| `"abc"` | 3 | 3 | `[0x0061, 0x0062, 0x0063]` |
| `U+AC00` (NFC `가`) | 3 | 1 | `[0xAC00]` |
| `U+1100 U+1161` (NFD `가`) | 6 | 2 | `[0x1100, 0x1161]` |
| `U+1F600` (보충 평면) | 4 | 2 | `[0xD83D, 0xDE00]` |
| `U+1F469 U+200D U+1F4BB` (ZWJ 시퀀스) | 11 | 5 | `[0xD83D, 0xDC69, 0x200D, 0xD83D, 0xDCBB]` |
| `U+1F1F0 U+1F1F7` (지역 지시자 쌍) | 8 | 4 | `[0xD83C, 0xDDF0, 0xD83C, 0xDDF7]` |

1. **고아 대리(Unpaired Surrogate) 포함 시 UTF-8 변환 전면 실패**:
   - `U+1F600`에 `substringWithRange:{0,1}`(상위 대리 `0xD83D`) 또는 `{1,1}`(하위 대리 `0xDE00`)을 호출하면 고아 대리가 든 유효한 `NSString` 객체가 생성된다.
   - 이 문자열뿐 아니라 정상 문자 사이에 고아 대리가 1개만 섞인 `[0x0041, 0xD83D, 0x0042]`에서도 실측 결과 **`[ns UTF8String]`이 `NULL`**, **`dataUsingEncoding:NSUTF8StringEncoding`(심지어 `allowLossyConversion:YES`에서도!)이 `nil`**, **`CFStringGetBytes(..., kCFStringEncodingUTF8, 0, ...)`가 변환 0단위·출력 0바이트**를 반환했다.
   - 따라서 AppKit/클립보드/IME에서 넘어온 `NSString`을 Rust `String`으로 바꿀 때 `UTF8String` 포인터를 널 검사 없이 쓰면 즉시 UB이며, 널 검사만 해도 고아 대리가 섞인 입력 전체가 유실된다. `getCharacters:range:`(`NSString.h:267`)로 `u16` 버퍼를 읽은 뒤 Rust `char::decode_utf16`으로 디코딩(고아 대리는 `U+FFFD` 치환 또는 명시 오류)하는 경로가 안전하다.
2. **UTF-8 바이트 오프셋과의 비일대일 대응**:
   - UTF-8 4바이트 문자(`U+10000..=U+10FFFF`)는 UTF-16에서 2단위를 차지하므로, 하위 대리 오프셋(`utf16_offset + 1`)에 대응하는 유효한 UTF-8 경계가 존재하지 않는다.
   - `kestrel-text`의 `utf16_to_utf8` API는 대리 쌍 중간이나 문자소 내부 오프셋이 들어와도 절대 패닉하지 않고, **앞쪽 스칼라 경계로 내림 정렬**(또는 문자소 경계 정렬)과 정확한 변환 실패/정렬 여부 구분을 명확히 제공해야 한다.
3. **Core Text 커서 좌표 오작동**:
   - `docs/research/text-render.md` 1.3·6.3절 실측에서 줄 끝 대리 쌍 하위 단위 인덱스(`U+1F600`의 두 번째 단위)를 `CTLineGetOffsetForStringIndex`에 넘기면 실패 sentinel **`0.00`**이 반환되어 커서가 줄 맨 앞으로 튀었다. 줄 중간 결합 시퀀스 내부 인덱스는 클러스터 뒤쪽 끝 좌표를 돌려 일관되지 않았다.
4. **범위 초과 시 Objective-C 예외**:
   - 길이 2인 `NSString`에 `substringWithRange:{0,3}`을 호출하자 `NSInvalidArgumentException`이 발생했다(`NSString.h:257`은 `NSRangeException` 명시). `docs/PLAN.md` 3.7·SEC-10에 따라 Rust 콜백 경계에 예외가 닿으면 앱이 종료되므로, 모든 `NSRange`는 FFI 전달 전에 반드시 `[0..=utf16_len]` 범위와 문자소/스칼라 경계를 사전 검증해야 한다.
5. **AppKit 보조 API 실측**:
   - `rangeOfComposedCharacterSequenceAtIndex:`(`NSString.h:478`)와 `rangeOfComposedCharacterSequencesForRange:`(`NSString.h:486`)는 `U+1F600`의 인덱스 `1`과 범위 `{1,1}`을 `{0,2}`로 확장했고, 5단위 ZWJ 시퀀스의 모든 인덱스 `0..=4`를 `{0,5}`로 확장했다(실측 확인).

```rust
pub fn utf8_to_utf16_offset(s: &str, utf8_byte: usize) -> Option<usize>;
pub fn utf16_to_utf8_offset(s: &str, utf16_unit: usize) -> Option<usize>;
pub fn utf16_to_utf8_floor(s: &str, utf16_unit: usize) -> usize;
```

## 8. 범위 표 크기와 이진 탐색 비교 횟수

### 8.1 범위 수와 이진 탐색 비교 횟수

정렬된 서로소 구간 배열 `[(u32, u32, Prop); N]`에서 표준 이진 탐색 1회의 최악 비교 횟수는 `floor(log2(N)) + 1`(= `ceil(log2(N + 1))`)회다(`python3` 시뮬레이션 검증).

| 속성 표 | 출처 파일 | 원시 레코드 수 (2차 출처 / 추정) | 인접 병합·최적화 후 추정 범위 수 `N` | 최악 비교 횟수 `floor(log2(N))+1` | 평균 적중 비교 횟수 |
|---|---|---:|---:|---:|---:|
| `Grapheme_Cluster_Break` (그대로) | `GraphemeBreakProperty.txt` | 1,435 (2차 출처) | 1,100~1,435 (추정) | **11회** | 약 9.3~9.6회 |
| `Grapheme_Cluster_Break` (**한글 음절 수식 분리**) | `GraphemeBreakProperty.txt` | 1,435 − 798 = **637** | **≤ 637** (추정) | **10회** (한글·ASCII **0회**) | 약 8.3회 |
| `Indic_Conjunct_Break` (`InCB`) | `DerivedCoreProperties.txt` (부분) | 미검증 (전체 13,601 중 일부) | 약 250~450 (추정) | **8~9회** | 약 7.3~7.8회 |
| `Extended_Pictographic` | `emoji-data.txt` (부분, 2,830요소) | 미검증 (전체 1,243 중 일부) | 약 300~500 (추정) | **9회** | 약 7.7~8.0회 |
| `Word_Break` | `WordBreakProperty.txt` | 1,449 (2차 출처) | 1,200~1,449 (추정) | **11회** (ASCII **0회**) | 약 9.4~9.6회 |

- **직접 내려받기 미검증 고지**: 위 1,435·1,449는 2차 출처 `https://github.com/roc-lang/unicode` (`vendor/unicode/manifest.json`, Unicode 18.0.0) 값이며, 실제 `unicode.org` 파일을 내려받아 인접 동일 속성 구간을 병합해 센 정확한 `N`은 네트워크 차단으로 미검증이다. M1 구현 시 `cargo xtask gen-unicode`가 정확한 병합 후 범위 수와 메모리 크기를 출력·기록한다.

### 8.2 Kestrel용 핵심 최적화 2가지

1. **한글 음절(`U+AC00..=U+D7A3`) O(1) 수식 분리**: `GraphemeBreakProperty.txt`는 현대 한글 완성형 11,172자를 `LV`(399줄)와 `LVT`(399줄)로 번갈아 나열하므로 **798줄(전체 1,435레코드의 55.6%)**이 순수 한글 음절 구간이다(`https://www.unicode.org/Public/18.0.0/ucd/auxiliary/GraphemeBreakProperty.txt`). 조회 함수 맨 앞에서 `0xAC00..=0xD7A3` 범위를 검사해 `(cp - 0xAC00) % 28 == 0`이면 `LV`, 아니면 `LVT`로 즉시 반환하면(동시에 `InCB=None`, `Extended_Pictographic=false`, `WB=ALetter`), `GCB` 표가 **절반 이하(≤ 637개)**로 줄고 한국어 텍스트 조회는 **이진 탐색 0회**가 된다.
2. **ASCII 직접 조회 표(`cp < 0x80`)**: 128바이트 정적 배열 2개(`GCB`, `WB`)를 두면 코드·마크다운의 대다수를 차지하는 ASCII 문자가 **이진 탐색 0회**(배열 1회 참조)로 끝난다.
3. **메모리 풋프린트**: 구간 1개를 `(u32, u32, u8)`(패딩 포함 12B) 대신 `u32` 시작·끝 패킹 또는 `(u32, u32)` + 병렬 `u8` 배열(항목당 9B, 불리언 표는 `(u32, u32)` 8B)로 두면 4개 표 전체 합계가 **약 20~30 KB** 수준으로 CPU L1 데이터 캐시에 들어간다.

## 9. Kestrel 적용 결론 · 위험 · 미검증

### 9.1 Kestrel 적용 결론

1. **기준 규격 고정(Unicode 18.0.0 / UAX #29 Rev 49)**: M1 `kestrel-text`는 Unicode 18.0.0과 UAX #29 Rev 49(2026-09-01)를 기준으로 구현한다. 특히 **Rev 49에서 바뀐 GB9c**(`\p{InCB=Linker} \p{InCB=Extend}* × \p{InCB=Consonant}`, UTC `[187-C47]`)를 반영해야 18.0.0 적합성 시험을 통과한다.
2. **저장소 반입 구조와 관문 호환**: `DerivedCoreProperties.txt` 등 원본 속성 파일은 `xtask` 1 MiB 파일 크기 상한을 넘길 위험이 크므로 저장소에 넣지 않는다. 저장소에는 **주석 없는 생성 표**(`crates/kestrel-text/src/tables.rs`)와 **적합성 시험 2종**(`GraphemeBreakTest.txt`, `WordBreakTest.txt`), **Unicode License v3 전문**(`tests/data/unicode/LICENSE`, 조항 b 충족), **SHA-256 고정 매니페스트**(`MANIFEST.txt`)만 두고, `cargo xtask gen-unicode`가 로컬 원본의 SHA-256을 검증한 뒤 표를 결정적으로 재생성한다.
3. **성능·안전 경계 설계**: `kestrel-text`의 속성 조회는 **ASCII 128B 표 + 한글 완성형 `U+AC00..=U+D7A3` O(1) 수식 분리 + 나머지 이진 탐색(최대 9~11회)**으로 구성해 `GCB` 표를 55% 이상 축소한다. 한글 초성 검색 질의는 호환 자모 겹받침 11자를 두 초성으로 펼치고 쌍자음 5자는 단일 초성으로 유지한다. `kestrel-macos`의 `NSString` ↔ Rust 브리지는 고아 대리 시 `UTF8String == NULL`이 되는 함정을 피하기 위해 `getCharacters:range:` + `char::decode_utf16`과 `kestrel-text`의 경계 정렬 UTF-8/UTF-16 변환을 강제한다.

### 9.2 위험과 대응

| 위험 | 영향 | 대응 |
|---|---|---|
| 구판 GB9c(15.1~17.0) 구현 | Unicode 18.0.0 `GraphemeBreakTest.txt` 실패 | Rev 49 `[187-C47]` 규칙으로 구현하고 18.0.0 시험 모음 전수 통과 확인 |
| 1 MiB 초과 UCD 원본 파일 저장소 반입 | `cargo xtask ci`(`scan-secrets`) 실패 | 생성 표 + 시험 파일 2종 + LICENSE/MANIFEST만 반입(시험 파일 2종도 반입 시 크기 실측) |
| 생성 Rust 파일에 라이선스 주석 삽입 | `cargo xtask check-comments` 실패 | Unicode License v3 조항 (b)에 따라 별도 `LICENSE` 평문·명세 문서에 고지 |
| 공식 UCD 해시 부재로 인한 공급망 변조 | 생성 표 오염 | HTTPS 공식 URL + `unicode-org/unicodetools` 교차 검증 후 저장소 매니페스트에 SHA-256 고정, `gen-unicode` 검증 강제 |
| `NSString.UTF8String` 고아 대리 `NULL` 반환 | FFI UB·충돌 또는 문자열 전체 유실 | `getCharacters:range:`(`u16`) + Rust `char::decode_utf16` 브리지 사용, FFI 전 `NSRange` 경계 사전 검사 |
| APFS NFD 파일명과 NFC 위키링크 불일치 | 볼트 링크 끊김·검색 누락 | M1에 한글 3.12 NFC/NFD 구현, 한글 외 NFD 대응은 M3 명세 시 `gen-unicode` 소형 NFC 표 확장으로 검토 |
| 호환 자모 겹받침(`ㄳ` 등) 미분해 | 2벌식 IME 초성 검색 실패 | 질의 정규화 단계에서 겹받침 11자 분해 매핑 적용 |

### 9.3 미검증 항목

1. **UCD 18.0.0 파일 6종의 실제 바이트 크기·전체 줄 수·인접 병합 후 정확 범위 수**: 샌드박스 외부 네트워크 차단과 권한 상승 금지 원칙으로 `unicode.org`에서 직접 내려받아 세지 못했다(`GraphemeBreakProperty.txt`·`WordBreakProperty.txt`·`DerivedCoreProperties.txt`·`emoji-data.txt`·`GraphemeBreakTest.txt`·`WordBreakTest.txt`). M1 `gen-unicode` 구현 시 네트워크가 열린 단계에서 직접 내려받아 실측·확정한다.
2. **Unicode 18.0.0 UCD 디렉터리의 공식 해시 파일 유무 실확인**: `https://www.unicode.org/Public/18.0.0/` 디렉터리 목록을 직접 HTTP 조회하지 못했다. 최초 내려받기 시 `SHASUM512.txt`·`.asc` 존재 여부를 확인한다.
3. **`GraphemeBreakTest.txt`·`WordBreakTest.txt` 각 파일의 1 MiB 미만 여부 실측**: 크기 추정상 1 MiB 미만이나, 저장소 반입 전에 실제 바이트 크기를 확인해야 한다.
4. **2차 출처(`roc-lang/unicode`)에 기록된 Unicode 18.0.0 SHA-256과 레코드 수의 공식 파일 직접 대조**: 공식 `unicode.org` 파일과 1:1 대조는 미수행이다.
