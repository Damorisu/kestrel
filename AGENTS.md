# kestrel

Rust로 만드는 macOS 데스크톱 앱. 코딩 에이전트 워크스페이스와 마크다운 지식 볼트를 하나로 묶고, 터미널은 Ghostty로 연다.
설계·일정·규칙의 기준은 `docs/PLAN.md`다. 계획과 다르게 만들 때는 계획을 먼저 고친다.

## 명령

| 할 일 | 명령 |
|---|---|
| 관문 전체 | `cargo xtask ci` (M0에서 만든다) |
| 빌드 | `cargo build --release` (경고 0개) |
| 시험 | `cargo test --release` |
| 화면 확인(창 없이) | `./target/release/kestrel --render <파일.png> --size 1440x900 --demo [--view <화면>]` (M2부터) |
| 실제 창 | 앱을 띄우고 `orch shot <이름> Kestrel`로 찍은 뒤 앱을 끝낸다 |

- 에이전트는 화면을 `--render`와 렌더 시험으로 확인한다. 실제 창을 띄웠으면 찍은 뒤 반드시 끝낸다.

## 규칙

- 외부 crate를 쓰지 않는다(dev·build 의존성 포함). `Cargo.lock`에 registry·git 출처가 하나도 없어야 한다. 필요한 기능은 `crates/` 아래 자체 crate로 만든다.
- 코드에 주석을 쓰지 않는다: `//`, `/* */`, `///`, `//!`, `#[doc]`, 셸·TOML·YAML의 `#` 주석(셔뱅 제외). 의도는 이름과 시험으로 드러내고, 공개 API 설명은 `docs/spec/`에 쓴다.
- unsafe는 `kestrel-sys`에만 둔다. 불변식은 `docs/security/unsafe.md` 대장에 적는다.
- 외부 입력 경로에서 `unwrap`·`expect`를 쓰지 않는다. 빌드 경고 0, clippy `-D warnings`, rustfmt.
- 셸 문자열을 조립해 실행하지 않는다. 프로세스는 인자 배열로 실행한다.
- 다른 도구의 폴더(`~/.claude`, `~/.codex`, `~/.gemini`, `~/.paseo`)에 쓰지 않는다. 인증 파일(`auth.json`, `.credentials.json`, `oauth_creds.json` 등)은 읽지 않는다.
- 시험 자료는 합성 데이터로 만든다. 실제 에이전트 기록·지시 본문·토큰 사용량·비밀값을 저장소에 넣지 않는다.
- 화면을 바꾸면 `orch shot` 스크린샷 경로를 보고에 적는다. 공개 저장소에는 `--demo` 화면만 넣는다.

## 작업 방식

- 공통 워크플로(`~/.claude/skills/workflow`)를 따른다: `orch quota` 단계, 원장(`~/.agent-synapse/ledgers/kestrel/ledger.md`), 회신 형식, 군더더기 점검, 스크린샷. 화면이 있는 마일스톤의 끝에는 ux-qa 스킬로 검수한다.
- 기능 하나의 흐름과 역할은 `docs/PLAN.md` 5장, 보안 점검은 6장, 토큰 예산은 7장을 따른다.
- 형상관리(git·gh)는 모두 codex `git` 역할이 한다. claude는 git을 직접 하지 않는다.
- 기능 1 = 이슈 1 = 브랜치 1 = PR 1 = main의 squash 커밋 1. main 직접 커밋(저장소 첫 커밋만 예외), force push, 브랜치 삭제를 하지 않는다.
- 커밋 메시지는 영어로 쓰고 `feat:`·`fix:`·`docs:`·`test:`·`ci:`·`chore:`·`refactor:`·`perf:` 접두사를 붙인다.
- 저장소 기여자는 사용자 한 명이다. 작성자·커미터는 사용자 git 설정이다. 커밋·PR·이슈·README·릴리스 노트에 AI·도구 이름, `Co-Authored-By`, "Generated with", 이모지 표기를 넣지 않는다. PR 댓글은 역할 이름(코드 검토·보안 점검·군더더기 점검·검증)으로 서명한다. push 전에 `git log --format='%an %ae | %cn %ce | %(trailers)'`로 확인한다.
- 보안 점검을 하지 않았거나 결과가 비었거나 "차단"·FAIL·BLOCKED·UNVERIFIED가 남은 PR은 병합하지 않는다. 점검 뒤 바뀐 것이 있으면 그 차이를 다시 점검한다. 보안 정책·권한 규칙·점검표·위협 모델을 바꾼 문서는 코드와 똑같이 점검한다. 공개 PR 댓글에는 판정과 가린 근거만 쓰고 민감한 재현 자료는 저장소 밖 원장 폴더에 둔다. 버전 태그는 사용자 승인 뒤에만 단다.
- README에는 프로젝트 설명만 넣는다.
- 작업 기록은 이 파일의 「작업 기록」에 최신순으로 남긴다: 날짜, 한 일, 결정, 남은 문제, PR. 토큰 실측은 저장소 밖 `~/.agent-synapse/ledgers/kestrel/budget.md`에 남긴다.

## 작업 기록

### 2026-12-16 앱 형태 변경
- 사용자 지시: "터미널 앱이 아니라, 그냥 어플리케이션이다." Ghostty의 역할을 묻자 "터미널만 Ghostty"를 골랐다: 에이전트는 앱 창에서 다루고, 셸·편집기와 에이전트 CLI 직접 조작은 Ghostty로 연다.
- 한 일: agy 조사 2건(`docs/research/appkit.md`, `text-render.md`. 화면 밖 렌더 시험 포함), `docs/PLAN.md` 개정(1·2·3·4·5.5·6·7·8·9·10장), 이 파일과 README를 앱 기준으로 고쳤다.
- 결정: macOS 데스크톱 앱. AppKit·Core Graphics·Core Text·ImageIO를 Objective-C 런타임과 C ABI로 직접 부르고, unsafe는 계속 `kestrel-sys` 한 곳에 둔다. `kestrel-term`·`kestrel-vt`를 빼고 `kestrel-ui`(플랫폼 무관 UI)와 `kestrel-macos`(AppKit 백엔드)를 넣었다. 화면 검증은 `--render`(화면 밖 PNG)와 디스플레이 리스트 스냅숏, 실제 창은 `orch shot`. 기능 수 119 → 132개.
- 검토·보안 점검: codex 검토가 계획서 1곳과 조사 문서 2곳을 직접 고쳤고, 판단 항목 10건(macOS 14.2 이상, 그래프 성능 조건, M5 ux-qa, M5 가짜 공급자 시험, 터미널 보관 의미, 이어 열기 지원표, 알림 판정, 창 복원·이미지 경계값, M2 중간 관문, 기동 경로별 역할 시험)을 모두 채택했다. 보안 점검의 차단 2건(Ghostty에서 이어 연 에이전트에 클라이언트 권한을 준 것, 같은 실행 파일의 모드와 끊긴 계보 판정)과 주의 3건(정책·설정 변경의 합성 입력, Objective-C 예외 경계, 이미지 형식 제한의 최소 버전)도 모두 채택했다: 감사 토큰의 cdhash로 신원을 확인하고, hardened runtime 번들만 앱 역할을 받고, 이어 연 에이전트는 Kestrel 하위 명령으로 띄워 등록한 뒤 공급자 CLI를 실행해 그 자손까지 도구 역할만 받는다. 합성 입력을 구분할 수 없으면 모든 승인과 정책·설정 변경을 macOS 사용자 인증으로 확정하고, 번들 없이 실행할 때 알림은 Dock 배지와 창 안 표시로만 대신한다. 재점검 결과는 PR #2의 보안 점검 댓글에 있다.
- 남은 문제: 계획서 PR 승인 대기. 실화면 한글 IME, 번들 알림, 합성 입력 이벤트 거부는 M2·M6에서 실측한다.
- PR: #2(이슈 #1). 아래 「작업 계획서」 항목도 같은 PR이다.

### 2026-12-16 작업 계획서
- 사용자 지시: Paseo 같은 에이전트 워크스페이스와 Obsidian 같은 정리 기능을 합친 앱. Ghostty, Rust, 외부 라이브러리 없음, 주석 없음, 기능 단위 커밋, 이슈·PR 소통, 보안 에이전트, 토큰 분산.
- 한 일: agy 조사 3건(`docs/research/paseo.md`, `providers.md`, `ghostty.md`), `docs/PLAN.md`, 이 파일, 이슈·PR 템플릿. 조사 문서가 출처로 적은 임시 파일 경로는 그 파일을 만든 명령으로 바꿨다.
- 검토: codex 문서 검토가 숫자·참조·사실 오류를 직접 고치고 README의 공급자 이름을 뺐다. 판단 항목 7건(기능별 완료 조건, PR 400줄 기준 기능 수 119개, v0.1 단독 실행과 M5 데몬 전환, M0 단계별 관문, `~/.codex` 쓰기 금지, 실제 공급자 호출 시점, 단계 3 검증 담당)을 모두 채택했다.
- 보안 점검: 차단 1건(계획서의 실측 사용량 수치)과 주의 11건(점검 뒤 변경 재점검, 공급자 변경 시 권한 우회, 에이전트의 승인 사칭, MCP 읽기 허용 목록과 원장 판정, 간접 프롬프트 주입, 경로 경쟁, AppleScript 재해석, 자식 프로세스 환경, 기록 위조, 누적 자원 고갈, 점검 누락·공개 댓글)을 모두 채택해 2.5·3.1·3.6·5.2·6장에 반영했다(SEC-13 추가). 재점검에서 앞선 지적 12건 해소를 확인했고, 새 주의 2건(끊긴 계보의 기본 거부와 격리 한계, 보안 정책 문서의 재점검 범위)도 채택했다.
- 결정: Ghostty 안의 TUI(위 「앱 형태 변경」에서 macOS 앱으로 바뀌었다), 데몬 + Unix 소켓 + 실행 파일 하나, 공급자는 stdio 구조화 모드(claude stream-json, codex app-server, agy ACP), 자체 crate 15개, 에이전트 자손은 PID 계보로 도구 역할만, 실제 토큰 수치와 환산 상수는 저장소 밖 예산 기록에만 둔다.
- 남은 문제: 공급자의 실행 중 메시지는 M6 시작 때 실측한다. TUI 해석과 Ghostty 한글 IME·kitty 키보드 실측은 위 「앱 형태 변경」으로 필요 없어졌다.
