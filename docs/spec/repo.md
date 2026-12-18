# M0 명세: 저장소와 관문

- 계획: `docs/PLAN.md` 3.3(저장소 구조), 3.7(품질 기준), 4장(M0), 5장(작업 흐름), 6장(보안)
- 결과: 관문이 도는 빈 앱. `kestrel`은 버전과 사용법만 출력하고, `cargo xtask ci`가 그때까지 만든 관문을 모두 돌린다.

## 1. 공통 규칙

- `xtask`는 표준 라이브러리만 쓴다. 검사기는 파일을 고치지 않는다.
- 검사기마다 `cargo xtask <이름>`으로 따로 돌릴 수 있고, `ci`도 같은 함수를 부른다.
- 저장소 루트는 `xtask` 매니페스트 폴더의 부모다.
- 대상 파일 찾기(②~⑤ 공통): 루트부터 내려가며 `.git`, `target`, `.runs`, `.shots` 폴더와 `.DS_Store`를 건너뛴다. 심볼릭 링크는 따라가지 않고 건너뛴다. 결과는 경로순으로 정렬해 실행마다 같다.
- 위반 출력은 한 줄에 하나(`<경로>:<줄>:<열>: <종류>`, 경로는 루트 기준)이고, 끝에 `<검사기>: <파일 수> files, <위반 수> violations`를 쓴다. 위반이 있으면 종료 코드 1, 사용법 오류는 2, 통과는 0이다.
- 외부 입력(명령 인자, 파일 내용)을 읽는 경로에서 패닉하지 않는다. 인자는 `args_os`로 받고, UTF-8이 아닌 파일은 건너뛰고 그 수를 출력한다.
- 출력이 막혀도(닫힌 파이프) 패닉하지 않는다. 판정은 종료 코드로만 전한다.
- 신뢰 경계: `xtask`는 개발자가 자기 셸이나 CI에서 돌리는 개발 도구다. 띄우는 프로세스는 cargo 하나이고, cargo가 넘긴 절대 경로(`CARGO`)로만 찾는다. 없거나 상대 경로면 실패하고 PATH에서 찾지 않는다. 셸을 거치지 않고 고정 인자 배열로 실행한다. 환경은 그대로 물려준다: cargo·rustc·링커·시험이 개발자 설정(툴체인, SDK, 대상 폴더)대로 돌아야 하기 때문이다. 저장소 파일 내용은 실행 인자나 환경으로 흘러가지 않는다. PLAN 6.2 SEC-3의 빈 환경·허용 변수 규칙은 Kestrel이 띄우는 프로세스(에이전트, 공급자 CLI, Ghostty)에 적용한다.

## 2. 기능과 완료 조건

### ① 작업 공간 뼈대·공통 lint·`cargo xtask`

- 파일: `Cargo.toml`(작업 공간), `Cargo.lock`, `.cargo/config.toml`(`xtask` 별칭, `--locked`), `clippy.toml`, `app/`(실행 파일 `kestrel`), `xtask/`.
- 작업 공간: 멤버 `app`·`xtask`, resolver 3, edition 2024, rust-version 1.97, `publish = false`. 모든 멤버는 `[lints] workspace = true`다(앞으로 `kestrel-sys`만 예외).
- 공통 lint: `unsafe_code = "forbid"`. clippy `unwrap_used`·`expect_used`·`panic`·`indexing_slicing`·`todo`·`unimplemented`·`dbg_macro`는 deny. 시험 코드에서만 unwrap·expect·panic·인덱싱을 허용한다(`clippy.toml`).
- `kestrel`: `--version`은 `kestrel 0.0.0`, `--help`와 인자 없음은 사용법을 출력하고 0으로 끝난다. 그 밖의 인자는 표준 오류에 사용법을 쓰고 2로 끝난다. 인자 없이 창을 여는 것은 M2부터다.
- `cargo xtask ci` 단계: fmt(`cargo fmt --all --check`) → clippy(`cargo clippy --workspace --all-targets --locked -- -D warnings`) → build(`cargo build --workspace --release --locked --color never`, 표준 오류를 줄 단위로 그대로 흘려 보내며 `warning`으로 시작하는 줄이 하나라도 있으면 실패) → test(`cargo test --workspace --release --locked`). 단계마다 `ci: <단계> ok (<초>s)`를 쓰고, 실패하면 `ci: <단계> failed`를 쓰고 1로 멈춘다.
- 완료 조건
  1. 깨끗한 작업 트리에서 `cargo xtask ci`가 통과한다.
  2. 작업 공간 사본에 서식 어긋남을 넣으면 fmt에서, 시험 밖 코드에 `unwrap()`·`expect()`·`panic!`·인덱싱·`todo!`·`unimplemented!`·`dbg!`·쓰지 않는 변수를 하나씩 넣으면 clippy에서 멈춘다. 시험 코드에서는 `unwrap()`·`expect()`·`panic!`·인덱싱만 통과하고 나머지는 그대로 멈춘다(검증 기록).
  3. `kestrel`의 세 가지 인자 경우는 통합 시험으로 출력과 종료 코드를 확인한다.
  4. `Cargo.lock`에 `source` 줄이 0개다.

### ② `check-comments`

- 언어 판정: `.rs`는 Rust, `.toml`은 TOML, `.yml`·`.yaml`은 YAML, `.sh`·`.bash`·`.zsh`와 첫 줄이 `#!`이고 해석기가 sh·bash·zsh·dash·ksh인 파일은 셸이다. `.github/workflows/` 아래 YAML의 `run` 값은 셸로도 검사한다.
- 주석(위반)
  - Rust: `//`로 시작하는 줄 주석(`///`, `//!` 포함), `/* */` 블록 주석(중첩, `/** */`, `/*! */`, `/**/` 포함), `doc` 속성(`#[doc …]`, `#![doc …]`, `cfg_attr` 안의 `doc`).
  - 셸: 단어 처음에 오는 `#`부터 줄 끝까지. 첫 줄의 셔뱅은 예외다.
  - TOML: 문자열 밖의 `#`.
  - YAML: 따옴표 스칼라와 블록 스칼라 밖에서, 줄 처음이나 공백 바로 뒤에 오는 `#`.
- 주석이 아닌 것(시험으로 확인)
  - Rust: 문자열·바이트 문자열·C 문자열 안의 `//`·`/*`(이스케이프 포함), 원시 문자열(`r"…"`, `r#"…"#`, `br##"…"##`, `cr#"…"#`), 문자 리터럴(`'/'`, `'"'`, `'\''`, `'한'`, `'\u{AC00}'`, `b'#'`), 수명과 라벨(`'a`, `'static`, `'_`, `'outer:`), 원시 식별자(`r#type`), 그 밖의 속성(`#[derive(…)]`, `#![forbid(…)]`).
  - 셸: 작은따옴표·큰따옴표·`$'…'` 안, `${#var}`, `$#`, 단어 중간(`a#b`), `\#`, heredoc 본문(`<<EOF`, `<<-EOF`, `<<'EOF'`, `<<"EOF"`, 한 줄에 두 개), here-string(`<<<`). `$( … )` 안은 셸 규칙을 그대로 적용한다.
  - TOML: 기본·리터럴·여러 줄 문자열 안, 따옴표 키 안.
  - YAML: `a#b`, 작은따옴표(`''` 포함)·큰따옴표(이스케이프 포함, 여러 줄 포함) 안, 블록 스칼라(`|`, `>`, `|-`, `>+`, `|2`) 본문.
- 위반 종류 이름: `rust-line-comment`, `rust-block-comment`, `rust-doc-attribute`, `shell-comment`, `toml-comment`, `yaml-comment`.
- 완료 조건
  1. 위 목록의 주석과 주석이 아닌 경우마다 단위 시험이 있고 모두 통과한다.
  2. 저장소 전체에서 위반이 0개다.
  3. `ci`의 test 다음 단계로 들어가고, 작업 공간 사본에 넣은 `//` 하나로 `ci`가 실패한다(검증 기록).

### ③ `check-deps`

- 위반
  - `Cargo.lock`의 `[[package]]`에 `source` 키가 있다(registry·git·그 밖의 출처 모두): `lock-source`.
  - 루트 밖의 모든 `Cargo.toml`(멤버)에서: `[package]`의 `build` 키(`build-script`), 패키지 폴더의 `build.rs`(`build-script`), `proc-macro`·`proc_macro`가 참인 `[lib]`(`proc-macro`), `build-dependencies` 표(대상별 포함, `build-dependencies`).
  - 루트 `Cargo.toml`의 `[patch…]`·`[replace]` 표(`patch`).
- `ci`의 cargo 명령은 모두 `--locked`로 돌려, 매니페스트에 의존성을 넣고 잠금 파일을 고치지 않으면 빌드가 실패한다.
- 완료 조건: 위반 종류마다 합성 매니페스트·잠금 파일로 잡는 경우와 놓아주는 경우의 단위 시험이 있다. 저장소에서 0건이다. `ci` 단계로 들어간다.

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
