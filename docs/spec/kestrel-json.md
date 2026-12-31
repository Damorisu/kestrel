# kestrel-json 명세 (M1)

- 근거: SEC-6, RFC 8259, JSON-RPC 2.0
- 의존: 실행 의존 없음. 시험에서만 `kestrel-base`(③부터 SHA-256, ⑤부터 PRNG·퍼즈). 공통 규칙은 `docs/spec/m1.md` 1장이다.

## ③ 값·파서·출력

- `Value`: `Null`·`Bool(bool)`·`Number(Number)`·`String(String)`·`Array(Vec<Value>)`·`Object(Object)`. 접근자 `as_str`·`as_bool`·`as_array`·`as_object`·`is_null`·`get(key)`.
- `Number`: 문법을 확인한 원문을 그대로 갖는다(`as_str`).
  - `from_i64`·`from_u64`, `from_f64(f64) -> Option<Number>`(유한하지 않으면 `None`, 글자는 Rust `{:?}` 표기)
  - `as_i64`·`as_u64`: 정수 문법(`.`·`e`·`E` 없음)이고 범위 안일 때만 `Some`이다.
  - `as_f64`: 표준 라이브러리 `f64` 변환(가장 가까운 값)이고, 무한대가 되면 `None`이다.
- `Object`: 넣은 순서를 지키는 `(String, Value)` 목록이고 키는 겹치지 않는다. `get`·`get_mut`·`insert`(같은 키면 자리를 지키며 바꾸고 이전 값을 돌려줌)·`remove`·`retain`(남길 것만 남기고 순서를 지킴)·`iter`·`len`.
- `Limits { max_depth, max_bytes }`: 깊이 1~256(기본 64), 크기 1 GiB 이하(기본 16 MiB).
- `parse(&[u8]) -> Result<Value, Error>`, `parse_with(&[u8], &Limits)`
  - RFC 8259를 엄격히 따른다.
    - 값 하나와 앞뒤 공백(스페이스·탭·LF·CR)만 받는다.
    - BOM, 잘못된 UTF-8, 문자열 안의 U+0000~U+001F 원문, 정의되지 않은 이스케이프, 짝 없는 대리 이스케이프(`\uD800` 등), 앞자리 0(`01`), 빈 소수·지수, 뒤에 남은 글자는 거부한다.
    - 짝이 맞는 대리 이스케이프는 한 글자로 합친다.
  - 객체 안의 같은 키는 거부한다(`DuplicateKey`). 같은 글을 파서마다 다르게 읽는 혼동을 막기 위해서다. 검사는 해시 집합(`std` 기본 해시)으로 해서 키 수에 비례한 시간에 끝난다.
  - 크기는 파싱 전에 보고, 깊이는 여는 괄호마다 본다.
  - `Error { kind, offset }`: `kind`는 `Syntax`·`Utf8`·`Bom`·`ControlChar`·`Escape`·`LoneSurrogate`·`Number`·`DuplicateKey`·`Depth`·`Size`·`Trailing`·`Eof`이고, `offset`은 바이트 위치다. 표시는 `json: <kind> at byte <offset>`이다.
- 출력
  - `to_string(&Value) -> Result<String, Error>`: 공백 없이 쓴다.
  - `to_string_pretty(&Value) -> Result<String, Error>`: 두 칸 들여쓰기, `": "`, 빈 배열·객체는 `[]`·`{}`다.
  - `write(&mut impl Write, &Value) -> std::io::Result<()>`: 쓰기 오류는 그대로 돌려주고, 깊이 초과는 `ErrorKind::InvalidData`로 감싼 `Error`(`Depth`)다.
  - 문자열은 `"`·`\`와 U+0000~U+001F만 이스케이프한다(`\b`·`\f`·`\n`·`\r`·`\t`, 나머지는 소문자 `\u00xx`). 다른 글자는 UTF-8 그대로 쓴다.
  - 깊이가 256을 넘는 값은 `Depth`다. 쓰기 전에 검사하므로 일부만 쓰지 않고, `offset`은 0이다.
- 외부 시험 자료: `tests/data/JSONTestSuite/`
  - 출처는 `https://github.com/nst/JSONTestSuite`의 커밋 `1ef36fa01286573e846ac449e8683f8833c5b26a`(2024-11-22)이고, 라이선스는 MIT(`LICENSE`)다.
  - `test_parsing/`의 318개 파일(y 95·n 188·i 35)은 반입할 때 커밋의 git blob 해시와 모두 대조한다.
  - `SHA256SUMS`(`shasum -a 256` 형식)에 `SHA256SUMS` 자체를 뺀 파일마다 해시를 적고, 시험이 파일 목록과 해시를 확인한다.
- 완료 조건
  1. JSONTestSuite
     - `y_`는 모두 받는다. 다만 같은 키를 담은 `y_object_duplicated_key.json`·`y_object_duplicated_key_and_value.json`은 `DuplicateKey`로 거부한다.
     - `n_`은 모두 거부한다.
     - `i_`는 패닉 없이 끝나고, 결과는 이 명세의 규칙을 따른다: 큰 수·긴 소수는 받고, 잘못된 UTF-8·짝 없는 대리·BOM·깊이 초과는 거부한다. 사례별 결과 표를 시험에 둔다.
  2. 받은 `y_` 값은 `to_string` 뒤 다시 읽으면 같은 값이다.
  3. 깊이 64·65, 크기 한도 경계, 서로 다른 키 2만 개를 넣은 객체와 마지막 키만 앞의 키와 겹치는 객체(각각 성공과 `DuplicateKey`, 처리 시간은 키 수에 비례)가 시험에 있다.
  4. `Number`: `as_i64`·`as_u64` 경계(`9223372036854775807`·`-9223372036854775808`·`18446744073709551615`와 그 밖), `1.0`·`1e2`는 정수가 아니다, `1e400`의 `as_f64`는 `None`이다.
  5. 출력: 이스케이프 표, pretty 꼴, 깊이 257 거부.

## ⑦ JSONL·JSON-RPC

- `jsonl::Reader<R: Read>`
  - `new(r, max_line)`: 줄 한도는 64 MiB 이하이고 기본 8 MiB다.
    - `Reader::from(r)`은 기본값을 쓰고, `new`는 0도 받으며 64 MiB를 넘으면 `LineTooLong`을 돌려준다.
    - 줄 길이는 LF와 그 바로 앞의 CR 하나를 뺀 바이트 수로 세며, 공백 줄을 건너뛰기 전에 검사한다.
  - `next_line(&mut self) -> Result<Option<Line>>`: `Line { bytes: Vec<u8>, terminated: bool }`
    - `\n`으로 나누고, 바로 앞의 `\r` 하나는 뗀다.
    - 비었거나 JSON 공백만 있는 줄은 건너뛴다.
    - 끝에 줄바꿈 없이 남은 줄은 `terminated: false`로 돌려준다.
    - 한도를 넘는 줄은 `LineTooLong` 오류를 한 번 돌려주고, 다음 `\n`까지 모으지 않고 버린 뒤 이어 읽는다. 버퍼는 한도 + 읽기 조각(64 KiB)을 넘지 않는다.
  - `next_value(&mut self, &Limits) -> Result<Option<(Value, bool)>>`: 줄을 읽어 파싱한다(`bool`은 `terminated`).
  - 오류 `jsonl::Error`: `Io(std::io::Error)`·`LineTooLong`·`Json(crate::Error)`(③의 오류)
- `jsonl::write(&mut impl Write, &Value) -> Result<()>`: 공백 없는 출력과 `\n`. 문자열의 줄바꿈은 이스케이프되므로 한 값이 한 줄이다.
- `rpc`
  - 오류 `rpc::Error`: `Batch`·`Invalid(&'static str)`·`Limit`
  - `Mode::Strict`: 입력에 `"jsonrpc": "2.0"`이 있어야 하고 출력에 쓴다(agy ACP). `Mode::Omit`: 입력에 없거나 `"2.0"`이면 받고, 출력에 쓰지 않는다(codex app-server).
  - `Id`: `Int(i64)`·`Str(String)`(256바이트 이하). 정수 문법이 아닌 수, `null`, 불, 배열, 객체는 `Invalid`다. 오류 응답만 `null` id를 받는다(`None`).
  - `Message`
    - `Request { id, method, params: Option<Value> }`
    - `Notification { method, params }`
    - `Response { id, result: Value }`
    - `ErrorResponse { id: Option<Id>, error: RpcError { code: i64, message: String, data: Option<Value> } }`
  - `decode(Value, Mode) -> Result<Message, rpc::Error>`
    - 맨 위가 배열이면 `Batch`(일괄 요청은 쓰지 않는다)이고, 객체가 아니면 `Invalid`다.
    - `method`는 비어 있지 않은 256바이트 이하 문자열이어야 한다. `method`가 있는 메시지는 `id`가 있으면 요청, 없으면 알림이다. `params`가 있으면 배열이나 객체여야 하고, `result`·`error`가 있으면 `Invalid`다.
    - `method`가 없으면 `result`와 `error` 중 정확히 하나가 있어야 하고 `id`도 있어야 한다.
    - `error`는 `code`(정수)·`message`(문자열)·`data`(선택)를 갖는다.
    - 모르는 멤버는 무시한다.
  - `encode(&Message, Mode) -> Value`: 멤버 순서는 `jsonrpc`(Strict), `id`, `method`, `params`·`result`·`error`다.
    - 호출자가 유효한 메시지를 구성하며 `encode`는 필드를 다시 검증하지 않는다.
  - 오류 코드 상수: `PARSE_ERROR` −32700, `INVALID_REQUEST` −32600, `METHOD_NOT_FOUND` −32601, `INVALID_PARAMS` −32602, `INTERNAL_ERROR` −32603.
  - `Pending<T>`: 응답을 기다리는 요청 표
    - `new(capacity: usize) -> Result<Pending<T>>`: 용량은 1~65,536이고, 밖이면 `Invalid`다. `Default`는 1,024다.
    - `next_id() -> Id`: 1부터 늘어나는 정수다.
      - 표에 있는 번호도 건너뛰지 않으며 `i64::MAX` 다음에는 1로 돌아간다.
    - `insert(Id, T) -> Result<()>`: 가득 차면 `Limit`, 같은 id면 `Invalid`다.
      - 중복이거나 문자열이 256바이트를 넘으면 표가 가득 찼어도 `Invalid`를 먼저 돌려준다.
    - `take(&Id) -> Option<T>`, `into_values()`(남은 것 모두, 순서 없음), `len()`
- 완료 조건
  1. JSONL: CRLF, 빈 줄과 공백 줄, 줄바꿈 없는 끝 줄, 한도를 넘는 줄 뒤의 정상 줄, 읽기 조각 크기를 바꿔도 같은 줄이 나온다. 1 GiB짜리 줄을 흘려도 버퍼가 한도 + 64 KiB를 넘지 않는다.
  2. JSON-RPC 2.0 명세 7절의 예제(위치·이름 인자, 알림, 없는 메서드, 잘못된 JSON은 ③의 파싱 단계에서 거부, 일괄 요청은 `Batch`)가 맞다.
  3. 두 모드 모두 각 변형의 유효한 메시지를 `encode` 뒤 `decode`하면 같다. 거부 사례는 숫자 `method`, 문자열 `params`, 실수·불 id, `result`와 `error`가 함께 있음, 응답의 `id` 없음, Strict에서 `jsonrpc` 없음·`"1.0"`이다.
  4. `Pending`: 한도, 같은 id, `take`, `next_id`가 늘어남, 용량 0·65,537은 `Invalid`.
  5. 퍼즈 대상: `jsonl::Reader`(무작위 바이트를 무작위 조각으로 나눠 읽어도 같은 줄), `rpc::decode`(파싱된 값마다 패닉 없음).
