# kestrel-base 명세 (M1)

- 근거: SEC-4·SEC-6
- 의존: `kestrel-sys`(난수·경로·시간대). 공통 규칙은 `docs/spec/m1.md` 1장이다.
- 오류: `enum Error { Invalid(&'static str), Limit(&'static str), Sys(kestrel_sys::Error), Io(std::io::Error) }`

## ② FNV-1a·CRC-32·SHA-256·base64·hex

- `hash::fnv1a32(&[u8]) -> u32`, `hash::fnv1a64(&[u8]) -> u64`: 기준값 `0x811c9dc5`·곱수 `0x01000193`, 기준값 `0xcbf29ce484222325`·곱수 `0x100000001b3`. 해시 표의 열쇠처럼 공격자가 고를 수 있는 입력에는 쓰지 않는다(충돌을 만들 수 있다).
- `hash::Crc32`(`new`·`update`·`finish`)와 `hash::crc32(&[u8]) -> u32`: IEEE(반사 다항식 `0xEDB88320`, 초깃값·끝 XOR `0xFFFFFFFF`).
- `sha256::Sha256`(`new`·`update`·`finish -> [u8; 32]`)와 `sha256::digest(&[u8]) -> [u8; 32]`: FIPS 180-4.
- `base64`
  - `encode(&[u8]) -> String`: 표준 알파벳, `=` 채움.
  - `encode_url(&[u8]) -> String`: URL 알파벳(`-`·`_`), 채움 없음.
  - `decode(&str) -> Result<Vec<u8>>`: 표준 알파벳만 받고, 길이는 4의 배수이며 채움이 맞아야 한다. 공백, 남는 비트가 0이 아닌 끝 글자(`QR==` 등), 중간의 `=`는 `Invalid`다.
  - `decode_url(&str) -> Result<Vec<u8>>`: URL 알파벳만 받고 채움이 없어야 한다. 길이를 4로 나눈 나머지가 1이거나 남는 비트가 0이 아니면 `Invalid`다.
- `hex::encode(&[u8]) -> String`(소문자), `hex::decode(&str) -> Result<Vec<u8>>`(대소문자를 모두 받고, 홀수 길이와 다른 글자는 `Invalid`).
- 완료 조건
  1. FNV-1a: 빈 입력은 기준값이고, `"a"`는 32비트 `0xe40c292c`, 64비트 `0xaf63dc4c8601ec8c`다.
  2. CRC-32: `"123456789"`가 `0xCBF43926`이고, 나눠 넣은 결과가 한 번에 넣은 결과와 같다.
  3. SHA-256 FIPS 180-4 예제
     - 빈 입력, `"abc"`, 448비트 메시지(`"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"`), `'a'` 백만 개가 기준값과 같다.
     - 64바이트 경계 앞뒤 길이(55·56·63·64·65바이트)를 1바이트씩 나눠 넣어도 한 번에 넣은 것과 같다.
  4. base64: RFC 4648 10장의 일곱 예(`""`부터 `"foobar"`까지)가 표준·URL 모두 맞고, 0~300바이트 입력(바이트를 정해진 식으로 만든 것, PRNG는 ⑤에서 생긴다)이 되돌린 뒤 같다. 엄격 해독의 거부 사례마다 시험이 있다.
  5. hex: 되돌리기와 거부 사례(홀수 길이, `g`)가 맞다.

## ⑤ PRNG·퍼즈 도구·원자적 쓰기·`xtask fuzz`

- `rng::Rng`: xoshiro256**. 암호용이 아니다(시험·퍼즈·지터용).
  - `from_seed(u64)`: SplitMix64로 상태 네 칸을 채운다.
  - `from_entropy() -> Result<Rng>`: `kestrel_sys::random::fill`로 32바이트를 받는다. 상태가 모두 0이면 다시 받는다.
  - `next_u64`, `next_u32`(위 32비트), `fill(&mut [u8])`
  - `below(n: u64) -> u64`: 0 이상 `n` 미만을 치우침 없이 고른다(곱셈·거부 방식). `n == 0`이면 0이다.
  - `pick(&[T]) -> Option<&T>`, `chance(num: u32, den: u32) -> bool`. `chance(_, 0)`은 `false`다.
  - 같은 시드는 같은 수열을 낸다.
- `fuzz::run(name: &str, seeds: &[&[u8]], check: F) -> Result<Report, Failure>`
  - `F: Fn(&[u8]) -> Result<(), String> + Sync`. 퍼즈 대상은 각 crate의 `tests/fuzz.rs`에 있는 `#[test] #[ignore] fn fuzz_<대상>()`이고, 실패하면 시험이 실패한다.
  - 환경
    - `KESTREL_FUZZ_SECONDS`: 1~86,400초, 기본 10초.
    - `KESTREL_FUZZ_SEED`: u64. 없으면 `Rng::from_entropy`로 정하고 출력한다.
    - `KESTREL_FUZZ_DIR`: 실패 입력을 남길 폴더. 없으면 `std::env::temp_dir()/kestrel-fuzz`다.
    - `KESTREL_FUZZ_REPLAY`: 파일 경로를 주면 그 입력 하나만 검사한다.
  - 입력: 사례 번호마다 시드에서 정해진다. 무작위 바이트이거나, 씨앗 입력에 변형을 1~8번 한 것이다.
    - 변형은 비트 뒤집기, 특별한 바이트로 바꾸기(`0x00`·`0xFF`·`0x7F`·`0x80`·`"`·`\`·`{`·`}`·`[`·`]`·`,`·`:`·`0`·`-`·`e`·`.`·줄바꿈·CR·공백), 무작위 바이트 끼우기, 구간 지우기, 구간 되풀이, 다른 씨앗과 잇기다.
    - 길이는 4,096바이트까지다. 4,096바이트를 넘는 씨앗과 재생 입력은 거부한다.
  - 실패
    - `check`가 `Err`이거나 패닉하면(`catch_unwind`) 그 입력을 `<DIR>/<name>/<시드>-<사례>.bin`에 새 파일로 남기고 `Failure { path, seed, case, message }`를 돌려준다. 첫 실패에서 멈춘다.
    - 사례 하나가 2초를 넘으면 감시 스레드가 그 입력을 `<시드>-<사례>-timeout.bin`으로 남기고 경로를 표준 오류에 쓴 뒤 종료 코드 101로 프로세스를 끝낸다.
  - 끝나면 표준 오류에 `fuzz <name>: <사례 수> cases in <초>s, seed <시드>`를 쓴다.
- `atomic::write(dir: &Dir, rel: &Path, data: &[u8]) -> Result<()>`
  1. 부모 폴더를 `open_dir`로 연다(`rel`이 이름 하나면 `dir` 자신).
  2. 같은 폴더에 `.<이름>.<난수 16 hex>.tmp`를 `create_file`로 만든다(0600). 이름이 255바이트를 넘으면 원래 이름 부분을 줄인다.
  3. 모두 쓰고 `File::sync_all`(`F_FULLFSYNC`)을 부른다.
  4. `rename`으로 바꾸고 부모 폴더를 `sync`한다.
  - 임시 파일을 만든 뒤 실패하면 임시 파일을 지우고(실패는 무시) 처음 오류를 돌려준다. 결과 파일의 권한은 0600이다.
- `atomic::write_new(…)`: 4단계를 `rename_new`로 한다. 대상이 있으면 `Error::Sys`로 감싼 `Os`(`EEXIST`)이고 원래 파일은 그대로다.
- `atomic::replace(dir: &Dir, rel: &Path, seen: &[u8], data: &[u8]) -> Result<bool>`: 기존 파일을 읽고 쓰기로 열어 내용이 `seen`과 같으면 메타데이터를 옮긴 임시 파일에 쓰고 대상을 다시 확인한 뒤 원자적으로 바꾼다(내용이나 대상이 다르면 `false`이고 임시 파일을 지운다).
- `cargo xtask fuzz [--seconds N]`
  - `N`은 1~3,600, 기본 10이다.
  - `$CARGO test --workspace --release --locked -- --ignored fuzz_`를 `KESTREL_FUZZ_SECONDS=N`, `KESTREL_FUZZ_DIR=<루트>/target/fuzz`로 실행한다. 출력은 test 단계처럼 흘려 보낸다.
  - `ci`의 마지막 단계로 `--seconds 1`을 돈다(`docs/spec/repo.md` ①의 단계 목록을 함께 고친다).
- 퍼즈 대상(⑤에서 넣는 것): `base64::decode`·`decode_url`·`hex::decode`(② 되돌리기 성질 포함), `kestrel_json::parse`(③). json·text는 각각 ③·④에서 자료 해시 시험에 쓴 `kestrel-base` 경로 dev 의존을 퍼즈에도 쓴다.
- 완료 조건
  1. xoshiro256**: 상태 {1, 2, 3, 4}에서 처음 세 출력이 11520, 0, 1509978240이고, 다음 출력들은 기준 C 구현과 같다. 같은 시드의 첫 1,000개가 같다.
  2. `below`: `n` = 1, 2, 3, 7, 2^63+1에서 범위 안이다. 시드 42에서 `below(7)`을 70,000번 뽑은 빈도의 카이제곱 값(자유도 6)이 22.46(유의수준 0.001) 미만이다.
  3. 퍼즈 도구
     - 시드 1·제한 10초로 돌려, 바이트 `0xAB 0xCD`가 이어 나오는 입력에서 패닉하는 검사를 찾아 파일을 남긴다.
     - 끝나지 않는 검사는 시험이 자기 시험 실행 파일을 자식으로 띄워 종료 코드 101과 `-timeout.bin` 파일로 확인한다.
     - 같은 시드는 같은 입력열을 만든다. `KESTREL_FUZZ_REPLAY`는 그 입력 하나만 검사한다.
  4. 원자적 쓰기
     - 쓴 내용과 권한(0600)이 맞고, 있던 파일을 바꾼다.
     - 대상 자리가 폴더라 바꾸기가 실패하면 `.tmp`가 남지 않는다.
     - `write_new`는 대상이 있으면 실패하고 원래 내용이 그대로다.
     - 다른 스레드가 1 MiB 파일을 번갈아 다시 쓰는 동안 읽으면 늘 온전한 한 판만 보인다.
  5. `cargo xtask fuzz --seconds 1`이 모든 퍼즈 대상을 돌려 통과하고, `ci`의 마지막 단계로 돈다.

## 속도 시험 도구

- `speed::best(runs: usize, run: impl FnMut()) -> Duration`은 여러 번 돌려 가장 짧은 시간을 준다. 다른 작업과 겹쳐 흔들리는 몫을 덜어 내고 코드가 느려진 것만 잡으려는 값이다.
- `speed::is_within(name: &str, took: Duration, limit: Duration) -> bool`은 이름·시간·한도를 한 줄로 쓰고 한도 안인지 준다. 환경 변수 `CI`가 있으면 한도를 네 배로 한다. 함께 쓰는 장비는 느리고 고르지 않다.
- 속도 시험은 이름이 `speed_`로 시작하고 `#[ignore = "speed"]`를 붙인다. `cargo xtask ci`의 speed 단계가 하나씩 차례로 돌린다. 한도는 `m4.md` 3장에 있다.

## ⑨ 날짜·RFC 3339·ID

- `time::Date { year: i32, month: u8, day: u8 }`: 그레고리력(1582년 이전에도 같은 규칙), 연도 1~9999.
  - `Date::new(y, m, d) -> Result<Date>`: 윤년(4로 나뉘고, 100으로 나뉘면 400으로도 나뉘어야 함)을 따라 검사한다.
  - 표시(`Display`)는 `YYYY-MM-DD`이고 `Date::parse(&str) -> Result<Date>`는 꼭 그 꼴의 있는 날짜만 받는다. 아니면 `Invalid`다.
  - `to_days(&self) -> i64`(1970-01-01이 0), `Date::from_days(i64) -> Result<Date>`, `weekday(&self) -> u8`(0이 일요일).
- `time::DateTime { date, hour, minute, second, nanos: u32, offset: i32 }`: 벽시계 시각과 그 오프셋(초, 동쪽이 양수, 절댓값 86,400 미만).
  - `DateTime::from_unix(secs: i64, nanos: u32, offset: i32) -> Result<DateTime>`, `to_unix(&self) -> (i64, u32)`. `nanos`는 10억 미만이다.
    - 연도 범위는 오프셋을 더한 벽시계 날짜에 적용하며, 범위를 벗어나면 `Invalid`다.
  - `DateTime::local(secs, nanos)`: 오프셋을 `kestrel_sys::time::local_offset`으로 구한다. `now_utc()`·`now_local()`은 `SystemTime`을 쓴다.
  - `to_rfc3339(&self) -> Result<String>`
    - 꼴은 `YYYY-MM-DDTHH:MM:SS[.소수](Z|±HH:MM)`이다. 오프셋 0은 `Z`다.
    - 소수는 `nanos`가 0이면 쓰지 않는다. 그 밖에는 100만으로 나뉘면 3자리, 1,000으로 나뉘면 6자리, 아니면 9자리다.
    - 오프셋이 분 단위가 아니면 `Invalid`다.
    - 공개 필드로 직접 만든 값도 날짜·시각·나노초·오프셋 중 하나라도 범위를 벗어나면 `Invalid`다.
  - `parse_rfc3339(&str) -> Result<DateTime>`
    - 64바이트 이하. `YYYY-MM-DD`, `T` 또는 `t`, `HH:MM:SS`, 선택 `.`과 1~9자리, `Z`·`z`·`±HH:MM`(시 23·분 59 이하)이다.
    - 날짜·시각 값 범위를 검사한다. 윤초 `60`은 `Invalid`다.
    - 64바이트를 넘으면 `Limit`, 그 이내에서 형식이나 값이 잘못되면 `Invalid`다.
    - `-00:00`과 `+00:00`은 모두 오프셋 0으로 읽는다.
- `id::Id([u8; 16])`: 앞 48비트는 Unix 기준 밀리초(빅 엔디언), 뒤 80비트는 `getentropy` 난수다.
  - `Id::new() -> Result<Id>`
    - 밀리초는 `SystemTime`에서 구한다. 1970년 전이거나 2^48 이상이면 `Invalid`다.
    - 프로세스 안에서 단조롭게 늘어난다: 새 밀리초가 직전 ID의 밀리초 이하이면 직전 밀리초를 쓰고 난수 부분을 직전 값 + 1로 한다. 80비트를 넘으면 `Limit`다.
  - 표시는 Crockford base32 대문자 26자다(알파벳 `0123456789ABCDEFGHJKMNPQRSTVWXYZ`, 첫 글자 `0`~`7`).
  - `Id::parse(&str) -> Result<Id>`: 정확히 26자이고 위 알파벳 대문자이며 첫 글자가 `7` 이하여야 한다. 소문자와 `I`·`L`·`O`·`U`는 `Invalid`다.
  - `timestamp_ms(&self) -> u64`. 바이트 순서가 시간 순서다(`Ord`).
  - ID는 추측할 수 없는 값이 아니다. 인증이나 비밀 토큰으로 쓰지 않는다.
- 완료 조건
  1. `to_days`: 1970-01-01은 0, 2000-03-01은 11,017, 9999-12-31은 2,932,896이다. 0001-01-01부터 9999-12-31까지 모든 날짜가 되돌린 뒤 같다. 1900-02-29는 `Invalid`, 2000-02-29는 성공이다. 1970-01-01은 목요일(4)이다. `YYYY-MM-DD`로 쓰고 읽으면 같고, 자릿수·구분자·앞뒤 글이 다르면 `Invalid`다.
  2. RFC 3339 5.8절 예제: `1985-04-12T23:20:50.52Z`, `1996-12-19T16:39:57-08:00`, `1937-01-01T12:00:27.87+00:20`은 읽히고, 윤초 예제 둘은 `Invalid`다. 읽은 값을 다시 쓰고 읽으면 같다.
  3. 거부 사례: 날짜 범위(`2026-13-01`·`2026-02-30`), 자릿수, 구분자, 오프셋 범위(`+24:00`), 10자리 소수, 65바이트.
  4. ID: 쓰고 읽기가 되돌려지고, 잇달아 만든 10,000개의 순서가 정렬 순서와 같다. 거부 사례는 소문자, 25·27자, 첫 글자 `8`이다.
  5. 퍼즈 대상: `parse_rfc3339`(읽은 값을 다시 쓰고 읽으면 같은 값), `Id::parse`(읽힌 값을 다시 쓰면 같은 글자).

## ⑩ cron

- `cron::Cron::parse(&str) -> Result<Cron>`
  - 256바이트 이하. 공백·탭으로 나눈 필드 다섯 개다: 분(0~59), 시(0~23), 일(1~31), 월(1~12, `JAN`~`DEC`), 요일(0~7, `SUN`~`SAT`, 7도 일요일).
  - 필드는 `,`로 나눈 항목 64개 이하다. 항목은 `*`, `*/n`, `v`, `a-b`, `a-b/n`이다.
    - `n`은 1 이상 그 필드의 값 개수 이하이고, `a ≤ b`다.
    - 이름은 영어 세 글자이고 대소문자를 가리지 않으며 범위에도 쓸 수 있다.
  - 별칭: `@yearly`·`@annually` = `0 0 1 1 *`, `@monthly` = `0 0 1 * *`, `@weekly` = `0 0 * * 0`, `@daily`·`@midnight` = `0 0 * * *`, `@hourly` = `0 * * * *`. `@reboot`와 그 밖의 `@`는 `Invalid`다.
  - 일과 요일: 두 필드가 모두 `*`로 시작하지 않으면 둘 중 하나만 맞아도 된다. 하나라도 `*`로 시작하면(`*/2` 포함) 둘 다 맞아야 한다(Vixie cron).
  - 앞뒤 공백·탭도 바이트 한도에 포함한 뒤 무시하며 별칭은 소문자만 받는다.
  - 숫자는 부호 없는 ASCII 십진수로 앞자리 0을 허용하며 요일의 단계 상한은 8이다.
  - 바이트·항목 한도 초과는 `Limit`이고 문법·값 오류는 `Invalid`다.
- `Cron::next_after(&self, after: i64, offset_at: impl Fn(i64) -> Result<i32>) -> Result<Option<i64>>`
  - `after`보다 큰 Unix 초 `t` 중에서 벽시계 시각이 초 0이고 식에 맞는 가장 이른 것을 돌려준다.
  - 벽시계 날짜를 하루씩 보며 1,830일(약 5년) 안에 없으면 `None`이다.
  - `after`의 벽시계 날짜를 첫날로 세며 탐색 중 연도 9999를 넘으면 `Invalid`다.
  - 벽시계 시각 `W`(UTC처럼 센 초)의 후보는 `W − offset_at(W − 86,400)`과 `W − offset_at(W + 86,400)`이다. `offset_at(t) == W − t`인 후보만 남긴다.
    - 남은 후보가 없으면 그 시각은 없는 시각(서머타임 시작)이므로 건너뛴다.
    - 둘이면 이른 쪽을 쓴다(되풀이되는 시각은 한 번만).
    - `offset_at`의 값은 절댓값이 86,400 미만이어야 한다(아니면 `Invalid`). 시간대 전환 사이는 이틀보다 멀다고 보고, 더 가까운 전환에서는 결과를 보장하지 않는다.
  - `next_local(&self, after)`는 `offset_at`으로 `kestrel_sys::time::local_offset`의 오류를 `Error::Sys`로 변환하는 함수를 넘긴다.
- 완료 조건
  1. 읽기 거부 사례: 범위 밖 값(`60`·`24`·일 `0`·월 `13`·요일 `8`), `5-1`, `*/0`, `*/61`, 필드 4·6개, 빈 문자열, `@reboot`, 257바이트, 항목 65개.
  2. UTC(`offset_at`이 늘 0)에서 매분, `*/15 * * * *`, `0 9 * * MON-FRI`, `0 0 29 2 *`(다음 윤년), 일·요일 OR 규칙(`0 0 1 * MON`)과 AND 규칙(`0 0 */2 * MON`), 맞는 날이 없는 식(`0 0 30 2 *` → `None`)의 결과가 손으로 센 값과 같다.
  3. 서머타임이 있는 합성 `offset_at`에서 시작 때 없는 시각은 건너뛰고, 끝날 때 되풀이되는 시각은 이른 쪽 한 번만 나온다.
  4. 퍼즈 대상: `Cron::parse`. 읽힌 식에 대해 UTC 기준 `next_after(t, |_| Ok(0))` 호출이 `Ok(Some(u))`를 돌려주면 `u`는 `t`보다 크고 식에 맞는다.
