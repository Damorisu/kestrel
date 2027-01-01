# kestrel-text 명세 (M1)

- 근거: SEC-6, UAX #29 Revision 49(Unicode 18.0.0), 유니코드 표준 3.12절
- 의존: 실행 의존 없음. 시험에서만 `kestrel-base`(SHA-256·PRNG·퍼즈). 공통 규칙은 `docs/spec/m1.md` 1장이다.

## ④ 유니코드 자료·`gen-unicode`·속성 표

- 자료: `tests/data/unicode-18.0.0/`. `https://www.unicode.org/Public/18.0.0/ucd/`에서 받은 원본이다.
  - `GraphemeBreakProperty.txt`, `WordBreakProperty.txt`, `emoji-data.txt`, `GraphemeBreakTest.txt`, `WordBreakTest.txt`
  - `DerivedCoreProperties-1.txt`·`-2.txt`: 1 MiB를 넘는 `DerivedCoreProperties.txt`를 줄 경계에서 둘로 나눈 것이다. 차례대로 이으면 원본이다.
  - `LICENSE`: Unicode License v3 전문(`https://www.unicode.org/license.txt`). 생성 표도 이 고지를 따른다.
  - `SHA256SUMS`: 자기 자신을 제외한 폴더 안 각 파일의 SHA-256(`shasum -a 256` 형식).
  - 원본 해시(받은 날 2026-12-19, 공식 해시 파일은 없다)

    | 파일 | SHA-256 |
    |---|---|
    | `GraphemeBreakProperty.txt` | `0839dcb79e4ac639ecd538b1abf7c9d22e3f9dd265b7e182d33627aa4d75b45a` |
    | `WordBreakProperty.txt` | `8dbfa17063e11084201f33c3e76d485d3b9166930c71db8e39ed1c9234171aec` |
    | `emoji-data.txt` | `80d00f8e616a0ef27fd6b8de3b758c06383b5d917e2977709578e68baf733bf1` |
    | `DerivedCoreProperties.txt`(이은 것) | `09c928886a178fcafd93c29e4bd59073a058e5a100b716d425cb563ab50f68c9` |
    | `GraphemeBreakTest.txt` | `b0cf047ee94485bbdc846de2b902f5f8a815f6b674f9d04223cddadd91c9df31` |
    | `WordBreakTest.txt` | `3dd70c071781276067c680d87303f60434adce7b067bd063194af374edad86a5` |
    | `LICENSE` | `e7a93b009565cfce55919a381437ac4db883e9da2126fa28b91d12732bc53d96` |
- 속성 형(`src/props.rs`, 손으로 쓴다)
  - `Gcb`: `Other`·`Cr`·`Lf`·`Control`·`Extend`·`Zwj`·`RegionalIndicator`·`Prepend`·`SpacingMark`·`L`·`V`·`T`·`Lv`·`Lvt`
  - `Wb`: `Other`·`Cr`·`Lf`·`Newline`·`Extend`·`Zwj`·`RegionalIndicator`·`Format`·`Katakana`·`HebrewLetter`·`ALetter`·`SingleQuote`·`DoubleQuote`·`MidNumLet`·`MidLetter`·`MidNum`·`Numeric`·`ExtendNumLet`·`WSegSpace`
  - `Incb`: `None`·`Linker`·`Consonant`·`Extend`
  - 조회 `gcb(char)`·`wb(char)`·`incb(char)`·`ext_pict(char) -> bool`: 표를 이분 탐색하고, 표에 없으면 `Other`·`None`·`false`다.
- 생성 표(`src/tables.rs`, `cargo xtask gen-unicode`가 쓴다)
  - 첫 줄은 `use crate::props::{Gcb, Incb, Wb};`다.
  - `pub(crate) const UNICODE_VERSION: (u8, u8, u8) = (18, 0, 0);`
  - `pub(crate) static GCB: [(u32, u32, Gcb); N]`, `WB`, `INCB`, `EXT_PICT: [(u32, u32); N]`. 항목마다 바로 위에 `#[rustfmt::skip]`을 붙인다.
  - 범위는 한 줄에 하나이고 `    (0x00AD, 0x00AD, Gcb::Control),`처럼 쓴다(대문자 16진수, 4자리 이상).
- 생성 규칙
  - 범위 양 끝은 포함하고, 16진수는 대소문자와 앞자리 0의 개수를 가리지 않으며 부호는 허용하지 않는다.
  - 입력은 파일마다 UTF-8로 읽고, 주석과 빈 줄을 제외한 줄에는 `;`가 있어야 하며 복합 자료에서는 대상 속성이 아닌 줄의 범위를 검사하지 않는다.
  - 속성별 범위가 없어도 빈 표를 만들며, 생성 파일 전체가 1 MiB를 넘으면 쓰기 전에 실패한다.
  - 표 파일이 없으면 생성할 수 있지만 `--check`는 읽기 오류로 실패하고, 같은 이름의 임시 파일이 있으면 덮어쓰지 않는다.
  - 읽는 것: 속성 파일의 `범위 ; 값` 줄, `DerivedCoreProperties`의 `범위 ; InCB; 값` 줄, `emoji-data.txt`의 `Extended_Pictographic` 줄. `#` 뒤와 빈 줄은 건너뛴다. `DerivedCoreProperties`는 두 조각을 이어 읽는다.
  - 시작순으로 정렬하고, 값이 같고 바로 이어지는 범위(앞 끝 + 1 = 다음 시작)를 합친다.
  - 모르는 값, 범위 겹침, 시작 > 끝, 0x10FFFF 초과, 잘못된 16진수, 읽기 오류는 실패한다.
  - 같은 자료로 몇 번을 돌려도 같은 바이트를 쓴다. 쓰기는 같은 폴더의 새 임시 파일(`O_CREAT|O_EXCL|O_NOFOLLOW_ANY`)에 쓴 뒤 `rename`으로 바꾸고, 경로에 링크가 있으면 실패한다. 파일은 M0 공통 파일 읽기(1 MiB, 링크 거부)로 읽는다.
  - 출력: `gen-unicode: gcb <n>, wb <n>, incb <n>, extpict <n> ranges`
  - `--check`: 메모리에서 만들어 파일과 비교하고, 다르면 `gen-unicode: crates/kestrel-text/src/tables.rs is stale`을 쓰고 1로 끝난다. `ci`의 test 다음 단계다.
- 완료 조건
  1. 출력이 `gen-unicode: gcb 1392, wb 1114, incb 483, extpict 156 ranges`이다. 같은 자료를 다른 방법으로 따로 센 수와 같다.
  2. `--check`가 깨끗한 작업 트리에서 통과하고, 사본에서 표 한 줄이나 생성 결과에 영향을 주는 속성 자료 한 줄을 바꾸면 실패한다.
  3. 생성기 단위 시험: 겹침, 모르는 값, 잘못된 16진수, 0x110000, 시작 > 끝이 실패한다.
  4. 자료 시험(`kestrel-text`의 `tests/`): `SHA256SUMS` 자체를 제외한 폴더의 파일 목록과 `SHA256SUMS`가 같고 해시가 모두 맞다. 두 조각을 이은 해시가 위 표와 같다. 조각마다 1 MiB 미만이고 `\n`으로 끝난다.

## ⑥ 문자소·단어 경계

- `segment::graphemes(&str)`·`grapheme_indices(&str)`: 확장 문자소 묶음(UAX #29 3.1.1절, GB1~GB13·GB999, Revision 49의 GB9c `\p{InCB=Linker} \p{InCB=Extend}* × \p{InCB=Consonant}`)을 `&str`이나 `(바이트 위치, &str)`로 차례로 돌려준다.
- `segment::words(&str)`·`word_indices(&str)`: 단어 경계(4.1.1절 WB1~WB16·WB999, 기본 규칙)로 나눈 모든 조각(공백·문장부호 포함)을 돌려준다. WB4가 무시하는 `Extend`·`Format`·`ZWJ`는 WB6·WB7·WB7b·WB7c·WB11·WB12의 앞뒤 보기에서도 건너뛴다.
- 빈 문자열은 조각이 없다. 처리 시간은 길이에 비례하고, 글자마다 할당하지 않는다.
- 완료 조건
  1. `GraphemeBreakTest.txt` 853건과 `WordBreakTest.txt` 1,944건이 모두 맞다(경계를 바이트 위치로 비교).
  2. 추가 사례: 한글 문장(`한글 단어 검색`), 이모지 ZWJ 묶음, 국기 쌍, CRLF, 결합 문자.
  3. 퍼즈 대상: 무작위 바이트를 손실 UTF-8로 바꾼 글. 조각은 비어 있지 않고, 이으면 원문이고, 경계는 글자 경계다.

## ⑧ 한글·UTF-16 위치

- 한글(현대 자모: 초성 U+1100~U+1112, 중성 U+1161~U+1175, 종성 U+11A8~U+11C2, 음절 U+AC00~U+D7A3, 유니코드 3.12절 공식)
  - `hangul::compose(l, v, t: Option<char>) -> Option<char>`, `hangul::decompose(char) -> Option<(char, char, Option<char>)>`
  - `hangul::to_nfc(&str) -> Cow<str>`: 이어진 초성+중성(+종성)과 LV 음절+종성을 음절로 합친다. 다른 글은 그대로이고, 바뀐 것이 없으면 빌린 값이다.
  - `hangul::to_nfd(&str) -> Cow<str>`: 음절을 자모로 푼다. 한글이 없는 글은 빌린 값 그대로다.
  - `hangul::INITIALS: [char; 19]`: 호환 자모 초성 `ㄱ ㄲ ㄴ ㄷ ㄸ ㄹ ㅁ ㅂ ㅃ ㅅ ㅆ ㅇ ㅈ ㅉ ㅊ ㅋ ㅌ ㅍ ㅎ`
  - `hangul::initial(char) -> Option<u8>`: 음절, 초성 자모, 초성인 호환 자모의 초성 번호(0~18)다.
  - `hangul::initials_query(&str) -> Option<Vec<u8>>`
    - 공백을 뺀 모든 글자가 초성인 호환 자모, 초성 자모, 겹받침 호환 자모 11자일 때만 `Some`이다.
    - 검색어가 비었거나 공백만 있으면 `None`이다.
    - `initials_query`와 `matches_initials`는 공백을 `char::is_whitespace`로 판정한다.
    - 겹받침은 둘로 편다: `ㄳ`→`ㄱㅅ`, `ㄵ`→`ㄴㅈ`, `ㄶ`→`ㄴㅎ`, `ㄺ`→`ㄹㄱ`, `ㄻ`→`ㄹㅁ`, `ㄼ`→`ㄹㅂ`, `ㄽ`→`ㄹㅅ`, `ㄾ`→`ㄹㅌ`, `ㄿ`→`ㄹㅍ`, `ㅀ`→`ㄹㅎ`, `ㅄ`→`ㅂㅅ`(2벌식 입력기가 이어 친 초성을 겹받침으로 합치기 때문이다).
  - `hangul::matches_initials(text: &str, query: &[u8]) -> bool`
    - 공백을 건너뛰고 이어진 글자들의 초성이 `query`와 같은 자리가 있으면 참이다. 초성이 없는 글자에서는 끊긴다.
    - 빈 `query`는 거짓이다. `text`는 `to_nfc`를 거친 글을 넘긴다.
    - `query`에 0~18 범위 밖의 초성 번호가 있으면 거짓이다.
- UTF-16 위치(AppKit의 `NSRange` 단위)
  - `utf16::len(&str) -> usize`
  - `utf16::from_utf8_offset(s, byte) -> Option<usize>`: 범위 밖이거나 글자 경계가 아니면 `None`이다.
  - `utf16::to_utf8_offset(s, unit) -> Option<usize>`: 범위 밖이거나 대리 쌍 가운데면 `None`이다.
  - `utf16::to_utf8_offset_floor(s, unit) -> usize`: 범위 밖은 끝으로, 대리 쌍 가운데는 그 글자의 시작으로 내린다.
  - `utf16::range_to_utf8(s, start, len) -> Option<Range<usize>>`: 두 끝이 모두 맞을 때만 `Some`이다. 덧셈 넘침은 `None`이다.
  - `utf16::decode(&[u16]) -> Option<String>`(짝 없는 대리는 `None`), `utf16::decode_lossy(&[u16]) -> String`(U+FFFD로 바꿈)
- 완료 조건
  1. 음절 11,172자가 모두 `decompose` 뒤 `compose`로 되돌아간다. 현대 자모 경계(U+1112는 받고 U+1113은 `None`)가 맞다.
  2. `to_nfd("각")`이 U+1100 U+1161 U+11A8이고, 임의의 한글 문자열은 `to_nfc(to_nfd(s)) == to_nfc(s)`다. 한글이 없는 글은 빌린 값 그대로다.
  3. 초성: 호환 자모 초성 19자와 겹받침 11자(`initial`은 `None`, `initials_query`는 편 값)가 표대로다. `matches_initials("검색 기능", ㄱㅅ)`과 `(…, ㄱㅅㄱ)`은 참, `("검색", ㅅㄱ)`은 거짓, `initials_query("ㅏ")`는 `None`이다.
  4. UTF-16: `abc`, U+AC00, U+1100 U+1161, U+1F600, U+1F469 U+200D U+1F4BB, U+1F1F0 U+1F1F7의 길이가 차례로 3·1·2·2·5·4이고, 대리 쌍 가운데는 `None`과 내림이 맞다. `decode_lossy([0x41, 0xD83D, 0x42])`는 `"A\u{FFFD}B"`다.
  5. 퍼즈 대상: 무작위 글의 모든 UTF-8 글자 경계에서 `from_utf8_offset`이 `s[..b].encode_utf16().count()`와 같고, `to_utf8_offset`으로 되돌아간다. `to_nfc`·`to_nfd`는 패닉 없이 끝난다.
