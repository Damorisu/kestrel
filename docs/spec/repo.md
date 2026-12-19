# M0 명세: 저장소와 관문

- 계획: `docs/PLAN.md` 3.3(저장소 구조), 3.7(품질 기준), 4장(M0), 5장(작업 흐름), 6장(보안)
- 결과: 관문이 도는 빈 앱. `kestrel`은 버전과 사용법만 출력하고, `cargo xtask ci`가 그때까지 만든 관문을 모두 돌린다.

## 1. 공통 규칙

- `xtask`는 표준 라이브러리만 쓴다. 검사기는 파일을 고치지 않는다.
- 검사기마다 `cargo xtask <이름>`으로 따로 돌릴 수 있고, `ci`도 같은 함수를 부른다.
- 저장소 루트는 `xtask` 매니페스트 폴더의 부모다.
- 대상 파일 찾기(②~⑤ 공통): 루트부터 내려가며 `.git`, `target`, `.runs`, `.shots` 폴더와 `.DS_Store`를 건너뛴다. 심볼릭 링크는 따라가지 않고 건너뛴다. 결과는 경로순으로 정렬해 실행마다 같다.
- 파일 읽기(②~⑤ 공통): 루트를 실제 경로로 바꾼 뒤, 경로 어디에든 링크가 있으면 열지 않는다(`O_NOFOLLOW_ANY`, 막히지 않게 `O_NONBLOCK`). 연 파일이 일반 파일이 아니면(FIFO·장치 등) 검사가 실패한다. 한 파일은 1 MiB까지만 읽고, 넘으면 검사가 실패한다. 목록을 만든 뒤 파일이 링크로 바뀌어도 루트 밖은 읽지 않는다. 목록은 이름만 모으므로, 검사 중에 폴더를 링크로 바꾸면 그 안의 이름이 목록에 들어올 수는 있지만 읽기가 링크에서 실패해 검사가 실패한다(바깥 이름은 오류 메시지에만 나온다). 검사 중에 작업 트리를 바꾸는 동시 공격자는 그 밖에 신뢰 경계 밖으로 본다: 그런 공격자는 `xtask` 자체를 고칠 수 있다. 이 플래그 값은 macOS 것이라 `xtask`는 macOS에서만 빌드된다.
- 위반 출력은 한 줄에 하나(`<경로>:<줄>:<열>: <종류>`, 경로는 루트 기준, 제어 문자와 양방향 제어 문자는 `\u{…}`로 바꿔 씀)이고, 끝에 `<검사기>: <파일 수> files, <위반 수> violations`를 쓴다. 위반이 있으면 종료 코드 1, 사용법 오류는 2, 통과는 0이다.
- 외부 입력(명령 인자, 파일 내용)을 읽는 경로에서 패닉하지 않는다. 인자는 `args_os`로 받는다. UTF-8이 아닌 파일을 어떻게 다루는지는 검사기마다 정한다. 처리 시간은 입력 크기에 비례하고, 메모리는 읽은 크기(1 MiB 이하)에 비례한다.
- 출력이 막혀도(닫힌 파이프) 패닉하지 않는다. 판정은 종료 코드로만 전한다. cargo의 표준 출력·표준 오류는 `xtask`가 고정 크기 버퍼로 받아 그대로 흘려 보내므로, 받는 쪽이 닫혀도 cargo와 시험은 그것을 모른다.
- 신뢰 경계: `xtask`는 개발자가 자기 셸이나 CI에서 돌리는 개발 도구다. 띄우는 프로세스는 cargo 하나이고, cargo가 넘긴 절대 경로(`CARGO`)로만 찾는다. 없거나 상대 경로면 실패하고 PATH에서 찾지 않는다. 셸을 거치지 않고 고정 인자 배열로 실행한다. 환경은 그대로 물려준다: cargo·rustc·링커·시험이 개발자 설정(툴체인, SDK, 대상 폴더)대로 돌아야 하기 때문이다. 저장소 파일 내용은 실행 인자나 환경으로 흘러가지 않는다. PLAN 6.2 SEC-3의 빈 환경·허용 변수 규칙은 Kestrel이 띄우는 프로세스(에이전트, 공급자 CLI, Ghostty)에 적용한다.

## 2. 기능과 완료 조건

### ① 작업 공간 뼈대·공통 lint·`cargo xtask`

- 파일: `Cargo.toml`(작업 공간), `Cargo.lock`, `.cargo/config.toml`(`xtask` 별칭, `--locked`), `clippy.toml`, `app/`(실행 파일 `kestrel`), `xtask/`.
- 작업 공간: 멤버 `app`·`xtask`, resolver 3, edition 2024, rust-version 1.97, `publish = false`. 모든 멤버는 `[lints] workspace = true`다(앞으로 `kestrel-sys`만 예외).
- 공통 lint: `unsafe_code = "forbid"`. clippy `unwrap_used`·`expect_used`·`panic`·`indexing_slicing`·`todo`·`unimplemented`·`dbg_macro`는 deny. 시험 코드에서만 unwrap·expect·panic·인덱싱을 허용한다(`clippy.toml`).
- `kestrel`: `--version`은 `kestrel 0.0.0`, `--help`와 인자 없음은 사용법을 출력하고 0으로 끝난다. 그 밖의 인자는 표준 오류에 사용법을 쓰고 2로 끝난다. 인자 없이 창을 여는 것은 M2부터다.
- `cargo xtask ci` 단계: fmt(`cargo fmt --all --check`) → clippy(`cargo clippy --workspace --all-targets --locked -- -D warnings`) → build(`cargo build --workspace --release --locked --color never`, 표준 오류를 고정 크기 버퍼로 흘려 보내며 줄 첫머리(앞 공백 제외)가 `warning`인 줄이 하나라도 있으면 실패) → test(`cargo test --workspace --release --locked`). 단계마다 `ci: <단계> ok (<초>s)`를 쓰고, 실패하면 `ci: <단계> failed`를 쓰고 1로 멈춘다.
- 완료 조건
  1. 깨끗한 작업 트리에서 `cargo xtask ci`가 통과한다.
  2. 작업 공간 사본에 서식 어긋남을 넣으면 fmt에서, 시험 밖 코드에 `unwrap()`·`expect()`·`panic!`·인덱싱·`todo!`·`unimplemented!`·`dbg!`·쓰지 않는 변수를 하나씩 넣으면 clippy에서 멈춘다. 시험 코드에서는 `unwrap()`·`expect()`·`panic!`·인덱싱만 통과하고 나머지는 그대로 멈춘다(검증 기록).
  3. `kestrel`의 세 가지 인자 경우는 통합 시험으로 출력과 종료 코드를 확인한다.
  4. `Cargo.lock`에 `source` 줄이 0개다.

### ② `check-comments`

- 언어 판정: `.rs`는 Rust, `.toml`은 TOML, `.yml`·`.yaml`은 YAML, `.sh`·`.bash`·`.zsh`와 첫 줄이 `#!`이고 해석기가 sh·bash·zsh·dash·ksh인 파일은 셸이다. 확장자로 정해지지 않은 파일은 첫 256바이트만 읽어 셔뱅을 본다. 검사할 언어로 정해진 파일이 UTF-8이 아니면 위반이다(`not-utf8`).
- 워크플로 파일(`.github/workflows/` 아래 YAML과 복합 액션 `action.yml`·`action.yaml`)의 `run` 값은 셸로도 검사한다. 셸로 넘어가는 글자를 그대로 꺼낼 수 있도록 워크플로 파일은 다음 형태만 쓴다. 어기면 위반이다(`workflow-form`).
  - `run` 값은 같은 줄의 한 줄 일반 스칼라나 `|` 블록 스칼라(`|-`, `|+`, `|2` 포함)다. 따옴표 스칼라, `>` 접힘 스칼라, 흐름 컬렉션(`{run: …}`) 안의 `run`, 값이 없거나 다음 줄에서 시작하는 `run`, 다음 줄로 이어지는 일반 스칼라는 위반이다.
  - 앵커(`&`), 별칭(`*`), 태그(`!`), 복합 키(`? `), 이스케이프가 든 큰따옴표 키를 쓰지 않는다.
- 주석(위반)
  - Rust: `//`로 시작하는 줄 주석(`///`, `//!` 포함), `/* */` 블록 주석(중첩, `/** */`, `/*! */`, `/**/` 포함), `doc` 속성(`#[doc …]`, `#![doc …]`, `cfg_attr` 안의 `doc`, 원시 식별자로 쓴 `r#doc`·`r#cfg_attr`). `cfg_attr`가 32단을 넘게 겹치면 `doc` 속성으로 본다.
  - 셸: 단어 처음에 오는 `#`부터 줄 끝까지. 첫 줄의 셔뱅은 해석기와 인자만 허용하고, 그 줄의 다른 `#`은 위반이다. 명령 치환(`$( )`)은 어디에 있든(큰따옴표, `${x:-…}`, 산술식, 따옴표 없는 heredoc 본문 안 포함) 같은 규칙으로 검사한다. 줄 잇기(`\`와 줄바꿈)는 bash처럼 없는 것으로 본다: 작은따옴표·`$'…'`·주석·따옴표 있는 heredoc 본문 밖에서는 `<\⏎<`, `$\⏎(`, `a \⏎#`처럼 이어 읽는다. 단어는 공백·탭·줄바꿈과 `;&|<>()`에서만 끊는다(CR·U+00A0 같은 글자는 단어의 일부다). 산술 명령 `(( ))`이 끝난 자리는 단어의 경계다. `<&`·`>&` 바로 뒤(공백·탭은 건너뛴다)의 `-`는 혼자 한 단어라 그 뒤도 단어의 경계다(`<&-#`의 `#`은 주석이다). 연산자는 bash처럼 가장 긴 것을 한 덩어리로 읽으므로 `&>-#`·`>>-#`·`>&3-#`의 `-#`·`3-#`은 단어다. 산술 문맥(`(( ))`, `$(( ))`) 안에서 단어 처음에 오는 `#`도 위반이다: 올바른 산술식에는 나오지 않으므로, 닫히지 않은 `((`가 뒤의 주석을 가리지 못하게 한다. 치환을 읽다가 64단을 넘으면 위반이다(`nesting-limit`).
  - TOML: 문자열 밖의 `#`.
  - YAML: 따옴표 스칼라와 블록 스칼라 밖에서, 줄 처음이나 공백 바로 뒤에 오는 `#`. 줄바꿈은 LF·CRLF·CR과 U+0085·U+2028·U+2029를 모두 줄의 끝으로 본다. 블록 스칼라 본문은 들여쓰기 지정(`|2`)이나 첫 줄 들여쓰기보다 덜 들여 쓴 줄에서 끝나므로, 그 줄의 `#`은 주석이다.
- 주석이 아닌 것(시험으로 확인)
  - Rust: 문자열·바이트 문자열·C 문자열 안의 `//`·`/*`(이스케이프 포함), 원시 문자열(`r"…"`, `r#"…"#`, `br##"…"##`, `cr#"…"#`), 문자 리터럴(`'/'`, `'"'`, `'\''`, `'한'`, `'\u{AC00}'`, `b'#'`), 수명과 라벨(`'a`, `'static`, `'_`, `'outer:`), 원시 식별자(`r#type`), 그 밖의 속성(`#[derive(…)]`, `#![forbid(…)]`).
  - 셸: 작은따옴표·큰따옴표·`$'…'` 안(큰따옴표 안의 `$'`는 글자다), `${#var}`, `$#`, 단어 중간(`a#b`), `\#`, heredoc 본문(`<<EOF`, `<<-EOF`, `<<'EOF'`, `<<"EOF"`, 한 줄에 두 개). 따옴표 없는 heredoc은 줄 잇기를 풀어 끝 줄을 찾고, 본문 안의 명령 치환은 위 규칙대로 검사한다. 끝 문자열은 따옴표 제거 규칙대로 읽는다(`<<"E\OF"`의 끝 줄은 `E\OF`, `<<''`의 끝 줄은 빈 줄). `<<-`는 줄을 그대로 먼저 비교하고, 맞지 않으면 줄 앞의 탭을 지운 뒤 다시 비교한다(탭으로 시작하는 끝 문자열도 끝난다). `${…}`는 따옴표와 안쪽 `${…}` 밖의 첫 `}`에서 끝나고(`${x:-{}`), 그 안의 따옴표는 지키며(`${x:-'}'}`. 큰따옴표 안 `${…}`의 작은따옴표는 아래 형태 제한), 따옴표 밖의 프로세스 치환은 아래 형태 제한에 따라 거부한다. here-string(`<<<`). 산술 `(( ))`(`for((`처럼 붙여 쓴 것 포함)·`$(( ))` 안의 `<<`는 시프트이고 따옴표는 지키며, 숫자 뒤의 `#`은 진법 표기(`2#101`)다.
  - TOML: 기본·리터럴·여러 줄 문자열 안, 따옴표 키 안.
  - YAML: `a#b`, 작은따옴표(`''` 포함)·큰따옴표(이스케이프 포함, 여러 줄 포함) 안, 블록 스칼라(`|`, `>`, `|-`, `>+`, `|2`) 본문.
- 셸 형태 제한: 검사기가 bash 5와 macOS 기본 bash 3.2 양쪽과 같은 자리에서 주석을 찾도록, 둘이 다르게 읽거나 검사기가 따로 해석하지 않는 형태는 위반이다(`shell-form`).
  - 백틱 명령 치환, `${ …; }`·`${| …; }`, `$[ … ]`. `$( )`와 `$(( ))`를 쓴다.
  - 첫 `)`가 바로 `)`로 이어지지 않는 `((`·`$((`. 중첩 서브셸로 다시 읽히므로 `( (`·`$( (`로 띄어 쓴다.
  - `[[ ]]` 안의 `((`(`$((`는 제외). bash는 명령이 시작될 수 있는 자리에서만 `((`를 산술 명령으로 읽고 `[[ ]]` 안에서는 괄호 둘로 읽어 `)` 바로 뒤의 `#`이 주석이 된다.
  - 단어 안 대괄호(`a[…]`, `[…]` 패턴, 복합 대입 `(…)` 안에서 단어 처음에 오는 `[`)에 든 공백·줄바꿈·`;&|<>()`. 첨자 안의 `<<`가 위치에 따라 시프트도 heredoc도 된다. 단독 `[`·`[[`(시험 명령)는 해당하지 않는다.
  - 프로세스 치환 `<( )`·`>( )`. bash 3.2는 프로세스 치환이 든 낱말에 중괄호 확장을 먼저 해 치환 안 글의 연산자·낱말 경계·주석을 바꾼 뒤 읽는다(`<(echo {#,a})`, `<(echo {0<,0<}&-#h)`).
  - 명령 치환 안의 `case`와 heredoc, 이스케이프한 공백·탭 바로 뒤의 `#`(산술식·`${…}` 안 포함). bash 3.2는 치환의 끝을 괄호·따옴표·공백 뒤 `#`만 세어 찾는다.
  - 명령 치환과 산술식 안에서 따옴표 없는 `${…}`에 든 `(`·`)`·공백 뒤 `#`, `${…}`(큰따옴표 안 포함) 안쪽 코드의 따옴표 없는 `}`, 큰따옴표 안 `${…}`의 작은따옴표(`$'` 포함). bash 3.2는 이 자리의 `${…}`를 따로 읽지 않고(`"${x:-$(echo })"`는 안쪽 `}`에서 끝난다), bash 5는 POSIX 모드에서 큰따옴표 안 `${…}`의 작은따옴표를 글자로 읽는다.
  - heredoc 끝 문자열의 `$`·백틱(큰따옴표 안 포함)과 끝 문자열 자리의 `(`·`<(`·`>(`. bash는 `<<x<(y)`·`<<@(x)`(extglob)의 끝 문자열을 `x<(y)`·`@(x)`로 읽는다.
  - 단독 낱말 `=~` 바로 다음 낱말(`[[ … =~ … ]]`의 정규식 자리. `[[ ]]` 밖에서도 같게 본다)에 든 따옴표 밖 `(`·`|`·`<`·`>`. bash는 정규식 괄호 안을 코드로 읽지 않는다(`(<<E)`의 `<<`는 글자다). 정규식은 변수에 담아 `[[ $x =~ $re ]]`로 쓴다.
  - `$$` 바로 뒤의 `'`·`(`·`{`·`[`. bash 3.2는 치환·큰따옴표 안에서 앞의 `$` 하나만 보고 `$$'…'`를 `$'…'`로, `"$$(…)"`를 명령 치환으로 읽지만, bash 5는 어디서나 `$$`를 한 덩어리로 읽는다.
  - bash 3.2에 없는 연산자 `|&`·`;&`·`;;&`·`&>>`. bash 3.2는 이것을 나눠 읽어(`&>>(…)`는 `&>`와 `>(…)`, `|&>&-`는 `|`·`&>`·`&`) 뒤의 치환과 `>&-`의 경계가 bash 5와 달라진다. `2>&1 |`·`>>파일 2>&1`로 쓴다.
  - `?(`·`*(`·`+(`·`@(`·`!(`처럼 붙여 쓴 패턴 묶음. extglob이 켜지면 안쪽을 패턴으로 읽어 heredoc·주석이 사라진다. 부정은 `! (`로 띄어 쓴다.
  - NUL·U+0001·U+007F 바이트. bash는 NUL을 읽지 않거나 파일 실행을 거부하고, U+0001·U+007F는 내부 인용 표지로 다뤄 치환 안에서 `$` 바로 뒤에 오면 다음 작은따옴표를 `$'…'`로 읽는다.
  - 파일 끝까지 닫히지 않은 따옴표·`$'…'`·명령 치환·`${…}`·산술식·heredoc. 위치는 여는 자리이고, 앞에서 다른 형태 위반이 나왔으면 따로 알리지 않는다.
- 위반 종류 이름: `rust-line-comment`, `rust-block-comment`, `rust-doc-attribute`, `shell-comment`, `toml-comment`, `yaml-comment`, `workflow-form`, `not-utf8`, `nesting-limit`, `shell-form`.
- 범위 밖: 문자열이나 heredoc 본문에 담아 다른 해석기에 넘기는 코드(`bash -c '…'`, `eval "…"`, `trap '…'`, `sh <<EOF`)와 별칭(`alias`)으로 바뀌는 낱말은 데이터로 보고 검사하지 않는다. 그런 문자열 안의 주석은 코드 검토가 맡는다.
- 완료 조건
  1. 위 목록의 주석과 주석이 아닌 경우마다 단위 시험이 있고 모두 통과한다.
  2. 저장소 전체에서 위반이 0개다.
  3. `ci`의 test 다음 단계로 들어가고, 작업 공간 사본에 넣은 `//` 하나로 `ci`가 실패한다(검증 기록).

### ③ `check-deps`

- 읽는 파일: 모든 `Cargo.toml`, `Cargo.lock`, `.cargo/config.toml`·`.cargo/config`. TOML은 ②의 TOML 주석 검사와 같은 자체 낱말 분석기로 읽고, 표 머리·점 키·인라인 표·여러 줄 배열·네 가지 문자열(이스케이프 포함)을 실제 키 경로로 풀어 본다. 대상 파일이 UTF-8이 아니면 검사가 실패한다(cargo도 읽지 못한다).
- 파일명과 폴더명은 ASCII 대소문자를 구분하지 않는다. 유니코드 전체 대소문자 접기에서 ASCII가 되는 11자(ß·ẞ→ss, ſ→s, K→k, ﬀ→ff, ﬁ→fi, ﬂ→fl, ﬃ→ffi, ﬄ→ffl, ﬅ·ﬆ→st)도 그 결과로 비교한다(이 기기 APFS 실측). 매니페스트의 키는 대소문자를 구분한다.
- 위반
  - 인라인 표 안의 줄바꿈·주석·끝 쉼표, 기본 문자열의 TOML 1.1 전용 이스케이프(`\e`, `\xHH`), 알 수 없는 글자·형태, 닫히지 않은 문자열·표·배열, 분석 실패와 경로 예산 초과는 `toml-form`이다. 따옴표 없는 값은 불리언·십진수·inf·nan만 읽는다. 끝까지 읽지 못하면 파일 전체를 거부한다. ②는 거부된 형태 뒤에도 주석을 계속 찾는다.
  - `Cargo.lock`에 `source` 키가 있다(registry·git·그 밖의 출처 모두): `lock-source`.
  - 모든 `Cargo.toml`(루트와 멤버를 가리지 않는다)에서
    - `project`에도 모든 `package` 규칙을 적용한다.
    - `package.build`(값이 `false`가 아니면), `Cargo.toml` 옆의 `build.rs`: `build-script`.
    - `lib`·`bin`·`example`·`test`·`bench`의 표와 배열 표에서 `proc-macro`·`proc_macro`가 `true`이거나 `crate-type`·`crate_type` 배열에 `"proc-macro"`가 있으면 `proc-macro`다.
    - 키 경로 어디든 `build-dependencies`·`build_dependencies`(대상별 표 포함): `build-dependencies`.
    - 맨 위의 `patch`·`replace` 표와 키: `patch`.
    - `workspace.members`·`workspace.default-members`(`project.workspace` 아래 포함)의 항목에 `*`·`?`·`[`·`]`·`{`·`}`·`!` 중 하나라도 있으면 `member-glob`이다. Cargo가 glob을 펼치면 검사 제외 폴더나 그 안의 링크가 멤버가 될 수 있어 검사기가 직접 확인할 수 있는 명시 경로만 허용한다.
    - `path` 키, `package.workspace`, `workspace.members`·`default-members`의 값이 절대 경로이거나 저장소 루트 밖을 가리키거나, 명시 경로에서 `.`·`..`를 정리한 뒤 `target`·`.git`·`.runs`·`.shots` 성분이 하나라도 남으면 `outside-path`다. 검사하지 않는 폴더의 매니페스트·코드는 검사를 거치지 않는다. 저장소 밖 경로 의존성은 `Cargo.lock`에 `source`가 없어 출처 검사로 잡히지 않기 때문이다.
  - `.cargo/config.toml`·`.cargo/config`에 `[alias]` 밖의 표·키가 있다(`rustc-wrapper`, 링커, 실행기, `[patch]`, `[source]` 등): `cargo-config`.
  - 두 설정 파일의 `[alias]`에는 TOML 해석 후 `xtask = "run --package xtask --locked --"`만 허용한다. 다른 키·값과 표 배열은 `cargo-alias`다. 별칭 인자로 `--config`·`-Z`·`--manifest-path`·`+툴체인`을 넣어 설정이나 실행 대상을 바꾸지 못하게 한다.
  - 검사 대상 어디서든 `rust-toolchain`·`rust-toolchain.toml`은 내용과 관계없이 `toolchain-file`이다. 두 파일은 툴체인의 채널이나 경로를 정할 수 있다. 이름 비교는 다른 특수 파일과 같다.
  - 저장소 밖의 설정(상위 폴더·`CARGO_HOME`의 cargo 설정, rustup 기본 툴체인)은 1장 신뢰 경계에 따라 개발자 환경으로 보고 검사하지 않는다.
  - 저장소 안의 심볼릭 링크(파일·폴더 모두): `link`. cargo는 링크를 따라가지만 검사기는 따라가지 않으므로 링크 자체를 막는다.
- `ci`의 cargo 명령은 모두 `--locked`로 돌려, 매니페스트에 의존성을 넣고 잠금 파일을 고치지 않으면 빌드가 실패한다.
- 완료 조건: 위반 종류마다 합성 매니페스트·잠금 파일·설정으로 잡는 경우와 놓아주는 경우의 단위 시험이 있다. 저장소에서 0건이다. `ci`의 check-comments 다음 단계로 들어가고, 작업 공간 사본에 넣은 `build.rs` 하나로 `ci`가 실패한다(검증 기록).

### ④ `scan-secrets`

- 대상: 대상 파일 찾기 규칙의 모든 UTF-8 텍스트 파일.
- 위반(정규식 엔진 없이 직접 판정. 값은 앞 4자 뒤를 `…`로 가려 출력한다)
  - `private-key`: `-----BEGIN `으로 시작해 `PRIVATE KEY-----`로 끝나는 머리.
  - `github-token`: `ghp_`·`gho_`·`ghu_`·`ghs_`·`ghr_` 뒤 영숫자 36자 이상, `github_pat_` 뒤 `[A-Za-z0-9_]` 22자 이상.
  - `aws-key`: `AKIA`·`ASIA` 뒤 대문자·숫자 16자.
  - `api-key`: `sk-ant-` 뒤 20자 이상, `sk-proj-` 뒤 20자 이상, `sk-` 뒤 영숫자 32자 이상, `AIza` 뒤 `[0-9A-Za-z_-]` 35자, `xoxb-`·`xoxp-`·`xoxa-`·`xoxr-`·`xoxs-` 뒤 10자 이상.
  - `jwt`: `eyJ`로 시작하는 base64url 10자 이상 조각이 `.`으로 세 개 이어진 것.
  - `email`: 이메일 주소. 다만 도메인이 `example.com`·`example.org`·`example.net`이거나 `.example`·`.invalid`·`.test`·`.localhost`로 끝나는 것, 로컬 부분이 `noreply`·`no-reply`인 것, `users.noreply.github.com`은 허용한다.
  - `home-path`: `/Users/<이름>/`·`/home/<이름>/`. 이름이 `Shared`·`runner`·`user`·`me`·`example`이거나 `<`로 시작하면 허용한다.
  - `machine-path`: `/var/folders/<두 글자>/`로 시작하는 임시 경로.
- 앞뒤 경계: 토큰·키는 앞 글자가 영숫자·`_`·`-`가 아닐 때만 잡는다.
- 시험 자료의 가짜 비밀값은 실행 중에 조각을 이어 만든다. 저장소에 그 문자열이 그대로 있지 않게 한다.
- 완료 조건: 종류마다 잡는 경우와 놓아주는 경우(허용 도메인·이름, 짧은 값, 단어 중간)의 단위 시험이 있다. 저장소에서 0건이다. `ci` 단계로 들어간다.

### ⑤ `check-unsafe`

- Rust 파일에서 주석·문자열 밖의 `unsafe` 낱말을 찾는다(②의 Rust 낱말 분석을 함께 쓴다).
- 대장 `docs/security/unsafe.md`의 표: `| 파일 | 함수 | 순번 | 불변식 |`. 파일은 루트 기준 경로, 함수는 그 `unsafe`를 감싼 가장 안쪽 `fn` 이름(`unsafe fn`이면 그 함수, 없으면 `-`), 순번은 같은 파일·함수 안에서 나온 차례(1부터)다.
- 위반
  - `outside-sys`: `crates/kestrel-sys/` 밖의 `unsafe`.
  - `unlisted`: sys 안의 `unsafe`인데 대장에 그 자리가 없다.
  - `stale`: 대장 항목인데 코드에 그 자리가 없다.
  - `empty-invariant`: 불변식 칸이 비었다.
  - `lints-not-inherited`: sys가 아닌 멤버 매니페스트에 `[lints]`의 `workspace = true`가 없다.
- 완료 조건: 위반 종류마다 합성 파일·대장으로 단위 시험이 있다. 대장은 빈 표로 만들고 저장소에서 0건이다. `ci` 단계로 들어간다.

### ⑥ CI

- `.github/workflows/ci.yml`: `pull_request`와 main `push`에서 돈다. 작업 하나(`ci`), 러너 `macos-15`, `permissions: contents: read`, `concurrency`로 같은 참조의 이전 실행을 취소한다.
- 외부 액션을 쓰지 않는다(`uses:` 0개). 저장소는 `git`으로 받아 `GITHUB_SHA`와 같은지 확인하고, 툴체인은 `rustup`으로 1.97.1과 clippy·rustfmt를 설치한 뒤 `cargo xtask ci`를 돌린다. 비밀값·캐시·자동 커밋을 쓰지 않는다.
- 완료 조건: 이 PR에서 CI가 통과한다. 작업 흐름 파일에 `uses:`·`secrets.`가 0개이고 권한은 `contents: read`뿐이다. `check-comments`가 이 파일의 YAML과 `run` 셸을 검사해 0건이다.

### ⑦ 라벨·마일스톤·템플릿

- 라벨: `type/feature|bug|security|docs|chore`, `status/needs-spec|ready|in-progress|blocked`, `area/app`·`area/xtask`·`area/ci`·`area/docs`. crate가 생기는 마일스톤을 시작할 때 `area/<crate>`를 더한다. GitHub 기본 라벨은 지우지 않는다.
- 마일스톤 M0~M10. 제목은 `M<n> <목표>`(PLAN 4장), 설명은 그 행의 결과다.
- 템플릿: 기능 이슈 템플릿의 라벨은 `type/feature`, `status/needs-spec`이다. 버그·보안 템플릿은 `status/needs-spec`을 더한다.
- 완료 조건: 라벨·마일스톤 목록이 위와 같다. M0 이슈 8개가 마일스톤 M0와 `type`·`area` 라벨을 단다. 템플릿 머리가 위와 같다.

### ⑧ 역할 지시서 틀·위협 모델

- `docs/agents/`: `git.md`, `impl.md`, `review.md`, `security.md`, `research.md`, `slop.md`. 역할마다 목적, 지시서가 줄 값(원장 경로·대상 ID·기준 SHA·허용/동결 목록), 할 일, 하지 않을 일, 회신 형식(25줄 이내)을 쓴다. 지시서는 틀을 가리키고 바뀌는 값만 쓴다.
- `docs/security/THREAT_MODEL.md`: 지킬 자산, 신뢰 경계, 공격자, 구성 요소별 위협과 대응(SEC ID), 남는 위험. PLAN 6.4의 위협을 모두 담는다.
- 완료 조건: 역할마다 틀이 있다. 위협 모델이 PLAN 6.4의 위협을 빠짐없이 SEC ID에 잇는다. 보안 정책 문서이므로 코드와 같은 기준으로 보안 점검을 받는다.

## 3. 이슈 목록

| 순서 | 이슈 제목 | 라벨 | 브랜치 | 커밋 접두사 |
|---|---|---|---|---|
| ① | 작업 공간 뼈대·공통 lint·cargo xtask | type/feature, area/app, area/xtask | `feat/<번호>-workspace` | `feat:` |
| ② | check-comments 관문 | type/feature, area/xtask | `feat/<번호>-check-comments` | `feat:` |
| ③ | check-deps 관문 | type/feature, area/xtask | `feat/<번호>-check-deps` | `feat:` |
| ④ | scan-secrets 관문 | type/feature, area/xtask | `feat/<번호>-scan-secrets` | `feat:` |
| ⑤ | check-unsafe 관문과 unsafe 대장 | type/feature, area/xtask | `feat/<번호>-check-unsafe` | `feat:` |
| ⑥ | GitHub CI | type/chore, area/ci | `chore/<번호>-ci` | `ci:` |
| ⑦ | 라벨·마일스톤·템플릿 | type/chore, area/docs | `chore/<번호>-labels` | `chore:` |
| ⑧ | 역할 지시서 틀·위협 모델 | type/docs, area/docs | `docs/<번호>-agents-threat-model` | `docs:` |
