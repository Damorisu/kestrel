# Kestrel 위협 모델

- 기준: `docs/PLAN.md`(1장, 2.3·2.5장, 3.1·3.2·3.5~3.7장, 6장), `docs/spec/repo.md`(1장, 2장 ①~⑥), `AGENTS.md`
- 범위: macOS 14.2 이상(Apple Silicon)의 사용자 한 명, 로컬 실행. 원격 접속·네트워크 리스너·플러그인 런타임·공증 배포는 v1 범위 밖이다.
- 보안 정책 문서이므로 코드와 같은 기준으로 보안 점검을 받는다. 계획에 없는 대응은 새로 만들지 않고, 막지 못하거나 아직 검증하지 않은 빈 곳은 「남는 위험」에 적는다.

## 1. 지킬 자산

| 자산 | 위치·대상 | 지켜야 할 성질 |
|---|---|---|
| 승인·정책·설정 | `~/.kestrel/config.json`, 권한 대기열, 작업 공간 신뢰 해시, 정리 노트 상태 확정(`kept`) | 무결성: 앱 창의 실제 사용자 입력(구분 불가 시 macOS 사용자 인증)으로만 바뀐다 |
| 작업 공간·저장소 코드 | 등록 프로젝트, git worktree(`~/.kestrel/worktrees/`), 볼트 밖 사용자 파일 | 무결성·기밀성: 허용 밖 쓰기·파괴 명령·무단 외부 전송을 막는다 |
| 지식 볼트·정리 노트 | `<볼트>/` 마크다운 노트·첨부, 정리 폴더(`정리/`), `<볼트>/.kestrel/` 캐시 | 무결성·가용성: 볼트 밖 탈출·기존 파일 덮어쓰기·확정 뒤 무단 변경을 막는다 |
| 데몬 상태·신뢰 기록 | `~/.kestrel/state/`, `~/.kestrel/agents/<id>/`, `~/.kestrel/audit/`, `~/.kestrel/run/kestreld.sock` | 무결성·기밀성: 데몬만 구조화 직렬화로 쓰고 `0600`/`0700` 권한을 지킨다 |
| 비밀값·개인정보·타 도구 인증 | 타임라인·노트·에이전트 맥락·알림·클립보드·저장소·스크린샷의 키·토큰·개인 정보, 다른 도구의 설정 폴더와 인증 파일(`auth.json`, `.credentials.json`, `oauth_creds.json` 등) | 기밀성·무결성: 저장·전송·표시 전 가림, 타 도구 설정 폴더 쓰기 및 인증 파일 읽기 금지 |
| 앱·데몬 실행 무결성과 메모리 안전 | `Kestrel.app`(hardened runtime ad-hoc 서명), `kestrel` 프로세스, `kestrel-sys` FFI 경계 | 무결성·가용성: 코드 주입·디버거 연결·메모리 손상·예외 전파·자원 고갈을 막는다 |
| 저장소·빌드·CI 공급망 | `Cargo.toml`, `Cargo.lock`, `.cargo/config.toml`, 소스·설정 파일, `docs/security/unsafe.md`, `.github/workflows/ci.yml` | 무결성: 외부 의존성 0, 빌드 시 임의 코드 실행·주석·비밀값·비sys `unsafe` 차단 |

## 2. 신뢰 경계

| 경계 | 신뢰하는 쪽 | 비신뢰·제한 쪽 | 경계에서 확인하는 것 |
|---|---|---|---|
| 앱 창 사용자 입력 ↔ 데몬 IPC (`~/.kestrel/run/kestreld.sock`) | hardened runtime 번들(`Kestrel.app`)의 앱 모드, 창의 실제 사용자 입력(구분 불가 시 macOS 사용자 인증) | 다른 로컬 사용자, 다른 바이너리, CLI 모드(단말 앱·제어 단말이 있을 때만 클라이언트 역할, 승인·정책·설정 명령 없음), 에이전트·이어 연 에이전트·공급자 CLI의 자손, launchd 아래로 계보가 끊긴 CLI·MCP 모드, 계보 조회에 실패한 연결(도구 역할만) | 소켓 폴더 `0700`, 상대 `uid`, 감사 토큰(`LOCAL_PEERTOKEN`)의 `cdhash` 비교(경로 재해시 금지), PID 계보, 연결 모드, 프로토콜 버전, 메시지 크기 한도(SEC-7) |
| 데몬·앱 ↔ 자식 프로세스(공급자 CLI·에이전트·스크립트·Ghostty) | 데몬·앱의 `kestrel-guard` 정책과 고정 실행 틀 | 공급자 CLI 출력·권한 요청, 저장소 `kestrel.json` 스크립트, Ghostty AppleScript 전달 값 | 셸 조립 없이 인자 배열 실행, 빈 환경 + 허용 변수, 불필요 핸들 닫기, 절대 경로 실행, 프로세스 그룹 정리, 작업 공간 신뢰 해시, AppleScript 고정 스크립트·값 검증·argv 전달, 이어 열기 시 `kestrel resume` 선등록 후 exec(SEC-3·5·9) |
| 에이전트·MCP ↔ 지식 볼트·작업 공간·원본 자료 | 데몬의 루트 디렉터리 핸들, 세션별 허용 목록, 데몬 기록(`~/.kestrel/`) | MCP 도구 인자, 노트·위키링크·외부에서 바뀐 파일, 원본 자료 본문 | 루트 핸들 기준 구성 요소별 `openat`·`O_NOFOLLOW`, 배타적 생성(`O_CREAT`·`O_EXCL`), 세션별 볼트·경로·도구 허용 목록, 정리 에이전트의 빈 작업 폴더·자체 읽기 제한 공급자 지원표, 신뢰 필드의 데몬 직렬화와 본문 SHA-256 대조(SEC-4·9·13) |
| 외부 데이터 ↔ 파서·렌더러·외부 전달 | 파서(`kestrel-json`·`kestrel-md`·`kestrel-diagram`), UI·렌더러·표시 계층 | 마크다운·프론트매터·위키링크·첨부 이미지·Mermaid 블록·JSON/JSONL 스트림·파일 이름·에이전트 출력 | 크기·깊이·노드·간선·반복·픽셀 상한, ImageIO 형식 제한(PNG·JPEG), 제어·양방향 재배치 문자 무해화, 링크 스킴 허용 목록(`http`·`https`·`mailto`)과 확인, 다이어그램 `click`·설정·스타일·HTML 무시, SVG XML 이스케이프, 외부 입력 경로 패닉 금지(SEC-5·6·10) |
| 안전한 Rust 코드 ↔ OS C ABI·Objective-C 런타임 | macOS 14.2 이상 플랫폼 프레임워크(Foundation·AppKit·Core Foundation·Core Graphics·Core Text·ImageIO·UserNotifications·Security·LocalAuthentication), `libc`·`libobjc`·`libdispatch` | `kestrel-sys`만 `unsafe` 허용, 나머지 모든 crate는 `unsafe_code = "forbid"` | 호출 시그니처별 감싸개, macOS SDK 헤더 대조, 반환값·`errno`·`nil`·범위 사전 검사, retain/release 소유권, 메인 스레드 전용 API 제한, `extern "C-unwind"`와 콜백 경계 종료(SEC-2·10) |
| 개발 도구 `xtask` ↔ 개발자 환경·저장소 작업 트리 | 개발자 셸·CI가 실행하는 `xtask`, `CARGO` 환경 변수의 절대 경로, 개발자 툴체인(상위 폴더·`CARGO_HOME` 설정, rustup 기본 툴체인) | 저장소 안 모든 소스·매니페스트·잠금 파일·설정·워크플로·심볼릭 링크(파일 내용은 실행 인자·환경으로 전달하지 않음) | `CARGO` 절대 경로 검증(PATH 탐색 금지), 고정 인자 배열 실행, `O_NOFOLLOW_ANY`·`O_NONBLOCK`·일반 파일 확인·1 MiB 읽기 상한, `cargo xtask ci` 관문(SEC-1·2·3·8). PLAN SEC-3의 빈 환경·허용 변수 규칙은 Kestrel이 띄우는 프로세스에 적용하고 `xtask`는 개발자 환경을 물려준다(`docs/spec/repo.md` 1장) |

신뢰 경계 밖의 전제는 다음과 같다.

- macOS 커널·시스템 프레임워크·Rust 툴체인(`cargo`·`rustc`·링커)·Ghostty 실행 파일 자체의 무결성은 플랫폼과 개발자 환경에 둔다.
- 같은 macOS 사용자 권한으로 이미 자유롭게 도는 악성 프로세스의 전면 격리는 계보·승인 대기열만으로 보장하지 않는다(PLAN 3.1).
- `xtask` 실행 중에 작업 트리를 동시에 바꾸는 공격자는 신뢰 경계 밖이다(`docs/spec/repo.md` 1장: 이미 `xtask` 자체를 고칠 수 있다).

## 3. 공격자

- **간접 프롬프트 주입을 받은 에이전트(일반·정리 에이전트)**: 노트·웹·저장소·도구 결과·정리 원본에 숨은 지시를 따르거나 실수로 위험 명령 실행, 허용 밖 파일 읽기·쓰기, 소켓 접속을 통한 자가 승인, 정리 결과 오염·상태 위조, 비밀값 외부 전송을 시도한다.
- **악성 노트·저장소·외부 입력 작성자**: 볼트에 들어온 노트(상위 경로 위키링크, 심볼릭 링크, 양방향 재배치 문자, 위험 스킴 링크, 악성 이미지, 거대·악성 Mermaid 블록, 프론트매터 흉내), 복제·체크아웃한 저장소의 `kestrel.json` 스크립트, 저장소 파일의 숨은 주석·외부 의존성·빌드 스크립트·`unsafe`를 통해 공격한다.
- **같은 사용자의 다른 프로세스(에이전트 자손 포함)**: 같은 macOS 사용자 권한으로 `kestreld.sock` 접속, 번들 실행 파일 코드 주입·디버거 연결, 합성 입력 이벤트·접근성 API로 승인·설정 조작, 검사와 사용 사이의 경로 교체(TOCTOU), 확정 뒤 정리 노트 본문 바꿔치기를 시도한다.
- **같은 기기의 다른 로컬 사용자**: 다른 macOS 계정으로 `~/.kestrel/run/kestreld.sock`이나 `~/.kestrel/` 상태·설정·감사 파일에 접근을 시도한다.
- **변경된 공급자 CLI 또는 공급망(외부 crate·CI)**: 공급자 버전 변경으로 승인 프로토콜이 달라지거나 승인 없는 모드로 우회되며, 외부 crate·`build.rs`·`proc-macro`·악성 CI 액션·과도한 워크플로 권한으로 빌드·CI 단계에서 임의 코드 실행을 시도한다.
- **우발적 유출을 일으키는 사용자·개발자**: 실제 비밀값·개인 키·토큰·이메일·실제 홈 경로·macOS 임시 경로·실제 에이전트 기록과 사용량 수치를 노트·맥락·알림·클립보드·커밋·스크린샷에 실수로 노출한다.

## 4. 구성 요소별 위협과 대응

| 위협 | 구성 요소 | 대응 | SEC ID | 확인 수단 |
|---|---|---|---|---|
| T-01 에이전트의 위험 명령(간접 프롬프트 주입·실수) | `kestrel-guard`, `kestrel-agent`, `app`(데몬) | `kestrel-guard` 기본 정책(워크스페이스 밖 쓰기·네트워크·`git push`·강제 옵션·`sudo`·비밀 파일 읽기·`~/.kestrel` 쓰기 묻기/거부), 권한 대기열(승인 전 미실행), 비신뢰 자료 출처 표시와 권한 확대 금지, 외부 전송 대상·내용 확인, git worktree 격리, 토큰 상한, 자식 프로세스 빈 환경 + 허용 변수·불필요 핸들 닫기·절대 경로·인자 배열 실행·프로세스 그룹 정리 | SEC-3, SEC-9 | `kestrel-guard` 규칙 시험, 가짜 공급자 권한 대기열·토큰 상한 시험, 비신뢰 자료 권한 확대·자식 프로세스 환경 시험(M6·M7) |
| T-02 공급자 변경·일반 명령 모드에 따른 권한 우회 | `kestrel-agent`, `kestrel-guard` | 공급자별 어댑터 격리, 버전·승인 기능 미확인 시 실행 거부, 계약 시험 불일치 시 실행 거부, 알 수 없는 요청·시간 초과 거부, 승인 없는 일반 명령 모드는 사용자 직접 선택 시만 허용하고 화면에 "승인 없음" 표시 | SEC-9 | 합성 기록 계약 시험, 알 수 없는 요청·시간 초과 거부 시험, 공급자 진단 시험(M6) |
| T-03 악성 저장소 설정(`kestrel.json` 스크립트·바뀐 실행 파일) | `app`(스크립트 감독), `kestrel-guard`, `kestrel-agent` | 작업 공간 신뢰 표시 전 실행 금지, 설정·실행 파일 해시 기록 후 변경 시 재확인, 빈 환경 + 허용 변수·불필요 핸들 닫기·절대 경로·인자 배열 실행·프로세스 그룹 정리 | SEC-3, SEC-9 | 작업 공간 신뢰·해시 변경 재확인 시험, 스크립트 감독·프로세스 정리 시험(M8) |
| T-04 에이전트의 사용자 사칭(자가 승인·코드 주입·합성 입력·접근성 조작) | `app`(데몬·창), `kestrel-proto`, `kestrel-sys`, `kestrel-macos` | 감사 토큰(`LOCAL_PEERTOKEN`)의 `cdhash` 비교(경로 재해시 금지)와 PID 계보로 역할 구분(기본 거부), 연결 시 프로토콜 버전 확인, hardened runtime 서명 번들(`Kestrel.app`)의 앱 모드만 앱 역할 부여, 단말 앱·제어 단말이 있는 CLI만 클라이언트 역할(CLI에 승인·정책·설정 명령 미제공), 에이전트·이어 연 에이전트(`kestrel resume` 선등록 후 exec)·공급자 CLI 자손·launchd 아래로 계보가 끊긴 CLI·MCP 모드·계보 조회에 실패한 연결은 도구 역할만, 승인(정리 노트 상태 확정 포함)·정책·설정 변경은 창의 실제 사용자 입력만 허용(합성 이벤트·접근성 구분 불가 시 macOS 사용자 인증) | SEC-7 | 기동 경로별 역할 판정 시험(M5·M8), 합성 입력·접근성 구분 및 사용자 인증 실측(M6), 보안 점검 |
| T-05 같은 기기의 다른 사용자의 IPC·상태 접근 | `kestrel-proto`, `app`(데몬) | 소켓 폴더(`~/.kestrel/run/`) 권한 `0700`, 상태·설정·감사 파일 권한 `0600`/`0700`, 연결마다 상대 `uid` 확인 후 불일치 차단 | SEC-4, SEC-7 | `kestrel-proto` `uid` 확인 시험, 폴더·파일 권한 검증 시험(M5) |
| T-06 Ghostty 명령 주입(터미널 열기·이어 열기) | `app`(Ghostty 연동), `kestrel-guard` | AppleScript 고정 스크립트·허용 동작만 사용(`input text`·`send key` 미사용), 값은 argv로 전달, 고정 명령 틀과 값 검증(세션 ID는 영숫자·`-`, 작업 폴더는 등록 워크스페이스 경로만), 비신뢰 글 전달 금지, 이어 열기는 `kestrel resume <세션 ID>` 실행 후 데몬에 에이전트 등록 뒤 인자 배열 exec | SEC-3, SEC-5 | Ghostty 명령 셸 해석 여부 실측 및 공백·따옴표 경로 시험(M5), 이어 열기 인자·역할 시험(M8) |
| T-07 볼트·워크스페이스 밖 파일 접근(`..`·심볼릭 링크·경로 교체·MCP 인자) | `kestrel-vault`, `kestrel-mcp`, `kestrel-sys`, `app`(데몬) | 신뢰한 루트 디렉터리 핸들에서 구성 요소마다 `openat`·`O_NOFOLLOW`로 열기, 볼트·워크스페이스 밖 경로(`..`·심볼릭 링크) 차단, MCP 읽기·검색·목록·쓰기 모두 세션별 허용 목록(볼트·경로·도구) 적용 및 감사 기록 | SEC-4, SEC-9 | 합성 볼트 경로 탈출·심볼릭 링크 시험(M3), 경로 교체 경쟁 시험(M1·M3), MCP 허용 밖 호출 거부·감사 시험(M7) |
| T-08 표시 위장·위험 링크(제어·양방향 재배치 문자, 위험 스킴) | `kestrel-ui`, `kestrel-macos`, `kestrel-md`, `app` | 에이전트 출력·노트·파일 이름의 제어 문자와 양방향 재배치 문자를 보이는 기호로 바꿔 표시, 링크는 `http`·`https`·`mailto`만 대상 주소를 보여 주고 확인받은 뒤 열기(`file:`·사용자 정의 스킴 차단) | SEC-5 | 표시 무해화·링크 스킴 차단 단위 시험, 디스플레이 리스트 스냅숏(M2·M3·M6) |
| T-09 기록 위조(프론트매터·감사·원장 노트 필드 주입) | `app`(데몬), `kestrel-guard`, `kestrel-md` | 감사 기록(`~/.kestrel/audit/`)·세션 노트·원장 노트(`type: ledger`)·정리 노트의 신뢰 필드는 데몬만 구조화 직렬화, 외부 글은 본문에만 이스케이프해 필드로 해석되지 않게 격리, 원장 노트의 에이전트 판정은 제안으로만 기록(자가 확정 금지) | SEC-13 | 세션 노트 프론트매터 흉내 거부 시험, 감사 기록 이스케이프 시험, 원장 노트 자가 확정 거부 시험(M6·M7) |
| T-10 정리 결과 오염(원본 숨은 지시·덮어쓰기·확정 사칭·확정 뒤 변조) | `app`(AI 정리·데몬), `kestrel-mcp`, `kestrel-guard`, `kestrel-vault` | 원본을 비신뢰 자료로 표시하고 전송 전 비밀값 검사, 정리 에이전트는 빈 작업 폴더·명령/파일 수정 거부·자체 읽기 범위를 좁힐 수 있는 지원표 공급자만 사용, 정리 폴더 핸들에서 `openat`(`O_CREAT`·`O_EXCL`·`O_NOFOLLOW`)으로 배타적 새 파일만 생성(덮어쓰기 불가), 형태별 검사 규칙 적용, 원본 링크는 데몬이 채움(작업 중 저장은 연결 신원·계보 판정, 도구 인자 지정 거부), 상태 확정(`kept`)은 승인으로 다뤄 사용자만(SEC-7), 데몬 기록(`~/.kestrel/`)의 기준 값과 확정 당시 본문 SHA-256 대조 후 불일치 시 "파일에서 바뀜"/"확정 뒤 바뀜" 표시 및 재확정, 초안 표시 | SEC-4, SEC-7, SEC-9, SEC-13 | 지원표 공급자 읽기 제한·숨은 지시 시험, 형태별 정상/거부 시험, 동시 저장·이름 충돌·경로 교체 시험, 상태 확정·본문 변조 감지 시험(M7) |
| T-11 런타임 비밀값 유출 및 타 도구 인증 파일 접근 | `kestrel-guard`, `app`(데몬·알림), `kestrel-macos` | 타임라인·세션 노트·정리 노트·에이전트 맥락·알림·클립보드에 들어가기 전 토큰·키 모양 비밀값 가림(전송 전 검사·차단), 다른 도구의 설정 폴더 쓰기 및 인증 파일(`auth.json`, `.credentials.json`, `oauth_creds.json` 등) 읽기 금지 | SEC-5, SEC-8 | 가짜 비밀값 가림·알림·맥락 전송 차단 시험(M6·M7), 보안 점검 |
| T-12 자원 고갈(큰 출력·깊은 파싱·연결·대기열·기록 누적) | `kestrel-json`, `kestrel-md`, `kestrel-proto`, `kestrel-agent`, `kestrel-guard`, `app`(데몬) | JSON·마크다운·YAML·IPC 프로토콜 크기·깊이 한도, 이벤트 크기·버퍼·동시 에이전트 수·연결 수·대기열·세션별 출력량·디스크·처리 시간 상한, 초과 시 역압·취소 및 기록 순환 | SEC-6, SEC-7 | 경계값·역압·취소·기록 순환 시험, `cargo xtask fuzz` 퍼즈(M1·M3·M5·M6·M9) |
| T-13 악성 이미지·조판 공격(코덱 공격·압축 폭탄·악성 유니코드) | `kestrel-macos`, `kestrel-text`, `kestrel-ui` | 이미지 파일 머리 바이트 선확인 + ImageIO 형식 제한으로 PNG·JPEG만 허용(제한 불가 시 디코딩 거부), 파일 20MB·가로세로 각 10,000px 이하만 화면 크기 축소 디코딩, 조판 유한 옵션 및 실패 시 대체 표시 | SEC-6 | 형식 밖·경계값 초과·손상 이미지 대체 표시 시험(M9), 유니코드 조판·퍼즈 시험(M2·M9) |
| T-14 악성 다이어그램(링크·설정·스타일 숨김·배치 멈춤·PNG 메모리 고갈·SVG 주입) | `kestrel-diagram`, `kestrel-macos`, `kestrel-ui` | `click`·링크·`%%{init}%%` 설정 지시·스타일·HTML 무시(테마 색·글자만 그림), 원문 64KB·노드 500개·간선 1,000개·묶음 깊이 8 이하만 그리고 배치 반복 횟수 고정(초과·오류 시 원문 표시), PNG 내보내기 할당 전 가로세로 각 10,000px 이하 검사(초과 시 배율 축소, 여전히 초과 시 거부), SVG XML 이스케이프 | SEC-5, SEC-6 | 합성 다이어그램 배치 스냅숏·성능 시험, 한도 초과·문법 오류 퍼즈, PNG 배율 축소·거부 및 SVG 이스케이프 시험(M7) |
| T-15 FFI 메모리 안전 위반(libc·Objective-C 런타임·Apple 프레임워크) | `kestrel-sys`, `kestrel-macos` | `unsafe`를 `kestrel-sys`에만 격리, 호출 시그니처별 안전한 감싸개(아키텍처별 `BOOL`·구조체 반환 포함), macOS SDK 헤더 대조, 반환값·`errno` 확인, retain/release 소유권·autorelease 범위 관리, 메인 스레드 전용 API 제한, `docs/security/unsafe.md` 대장 관리 | SEC-2 | macOS SDK 헤더 대조 시험, 실제 프로세스·화면 밖 렌더 시험, `cargo xtask check-unsafe`, 보안 점검(M1·M2) |
| T-16 외부 입력 패닉·Objective-C 예외 전파·오류 은폐 | `app`, `kestrel-sys`, `kestrel-macos`, 모든 crate | 외부 입력 경로 `unwrap`·`expect`·`panic`·인덱싱 clippy deny, 오류를 숨기는 기본값 금지, AppKit 콜백 경계에서 Rust 패닉 전파 차단 후 기록·종료, Objective-C 예외 유발 값(`nil`·범위 밖 `NSRange`·색 공간) 사전 검사 및 `extern "C-unwind"` 선언 후 콜백 경계에서 앱 종료(잡고 계속 진행 금지) | SEC-10 | `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo xtask ci`, 콜백 경계·잘못된 입력 시험(M0·M2) |
| T-17 동시성 교착·파일/소켓 경합(이중 데몬·상태 손상) | `app`(데몬), `kestrel-proto`, `kestrel-base`, `kestrel-vault` | 데몬 단일 메시지 루프 소유권 모델(채널 순환 대기·교착 방지), `flock` 파일 잠금·PID/소켓 재사용 경합 방지, 상태 파일 임시 파일 + rename 원자적 쓰기 | SEC-4, SEC-11 | 데몬 이중 기동·소켓 재사용 경합 시험, 원자적 쓰기·교착 시험(M1·M5) |
| T-18 주석에 숨긴 지시(저장소 코드·설정·워크플로) | 저장소 소스·설정·워크플로, `xtask`(`check-comments`) | Rust(셔뱅 줄(`rust-shebang`)·`//`·`/* */`·`///`·`//!`·`#[doc]`·`cfg_attr` 안 `doc`), 셸(셔뱅 외 단어 처음 `#`), TOML, YAML 및 워크플로 `run` 셸의 주석 금지, 비UTF-8·셸 치환 중첩 64단 초과·모호한 셸/워크플로 형태 거부 | — (PLAN 6.3 관문) | `cargo xtask check-comments`, `cargo xtask ci`, 언어별 주석·비주석·형태 제한 단위 시험(M0 ②) |
| T-19 외부 crate 유입과 빌드 시 임의 코드 실행 | 저장소 `Cargo.toml`·`Cargo.lock`·`.cargo/config*`·툴체인 파일, `xtask`(`check-deps`) | `Cargo.lock` 출처 0, `--locked` 빌드, `build.rs`·`package.build`·`proc-macro`·`build-dependencies`·`patch`·`replace`·멤버 glob·저장소 밖/제외 폴더 경로·`[alias]` 밖 cargo 설정·`xtask` 외 별칭·`rust-toolchain`·`rust-toolchain.toml` 파일·검사 대상 트리의 심볼릭 링크·TOML 비허용 형태 차단(대소문자·유니코드 접기 비교) | SEC-1 | `cargo xtask check-deps`, `cargo xtask ci`, 합성 매니페스트·잠금·설정 단위 시험 및 차등 퍼즈(M0 ③) |
| T-20 저장소 파일·시험 자료·스크린샷의 비밀값·개인정보 유출 | 저장소 전체 파일·`tests/data/`, `xtask`(`scan-secrets`) | 비UTF-8 포함 모든 대상 파일에서 개인 키 머리·GitHub 토큰·AWS 키·API 키·JWT·이메일·실제 홈 경로·macOS 임시 경로 탐지, 시험 자료 합성 데이터 원칙, 공개 저장소·커밋·PR·스크린샷은 `--demo` 화면만 사용하고 실제 사용량 수치는 저장소 밖 보관 | SEC-8 | `cargo xtask scan-secrets`, `cargo xtask ci`, 종류별 탐지·허용 단위 시험 및 차등 시험(M0 ④), 보안 점검 |
| T-21 `kestrel-sys` 밖의 `unsafe` 사용 및 대장 누락 | 저장소 Rust 코드·`Cargo.toml`·`docs/security/unsafe.md`, `xtask`(`check-unsafe`) | 공통 `unsafe_code = "forbid"`를 적용한다. sys 외 모든 매니페스트는 lint를 상속한다. `unsafe`·`global_asm`과 `unsafe(` 바로 뒤가 아닌 `no_mangle`·`export_name`·`link_section`을 센다. 원시 식별자도 같다. `crates/kestrel-sys/` 밖에서는 막고 안에서는 대장(파일·함수·순번·불변식)과 맞춘다. 모든 Rust 파일에서 `include`, 속성 안의 `path =`·`$`, 속성을 열지 않는 `#`을 막는다. 대상 표의 `path`는 대소문자 접기 후 `.rs`로 끝나는 문자열만 허용한다. | SEC-2 | `cargo xtask check-unsafe`, `cargo xtask ci`, rustc `unsafe_code` 린트, 대장·합성 파일 단위 시험 및 차등 시험(M0 ⑤) |
| T-22 CI 워크플로 공급망 침해 | `.github/workflows/ci.yml` | 외부 액션 미사용(`uses:` 0개), `run` 안 `${{ }}` 식 미사용, `git`으로 받아 `GITHUB_SHA` 대조, `permissions: contents: read`, 비밀값·캐시·자동 커밋 봇 미사용, `check-comments`로 워크플로 YAML·`run` 셸 검사, 저장소 설정으로 외부 액션 차단(`local_only`)과 main 보호(`ci` 필수, force push·삭제 금지, 관리자 포함) | SEC-12 | `.github/workflows/ci.yml` 검사(`uses:`·`secrets.` 0개, read-only 권한, `check-comments` 통과), 보안 점검(M0 ⑥), 저장소 설정 조회(M0 끝 감사, #26) |
| T-23 반입한 외부 시험 자료·유니코드 자료의 변조 | `tests/data/`(유니코드 18.0.0, JSONTestSuite), `crates/kestrel-text/src/tables.rs`, `xtask`(`gen-unicode`) | 공식 출처에서 HTTPS로 받아 반입할 때 대조한다(유니코드 원본 SHA-256, JSONTestSuite git blob 해시). 폴더마다 `SHA256SUMS`를 두고 시험이 파일 목록과 해시를 확인한다. 생성 표는 `gen-unicode --check`가 자료와 같은지 확인하고, 손으로 고친 표는 관문에서 멈춘다. 라이선스 파일을 자료와 함께 둔다 | SEC-1, SEC-6 | `kestrel-text`·`kestrel-json` 자료 시험, `cargo xtask gen-unicode --check`(`ci`), 반입 PR의 보안 점검 |
| T-24 FFI 선언·구조체 배치가 SDK와 달라 생기는 메모리 오류, 신호 처리기·자식 프로세스로 새는 자원 | `crates/kestrel-sys` | `unsafe` 블록 하나에 호출 하나, 가변 인자는 `...`로 선언, 출력 구조체는 정렬한 바이트 버퍼로 받아 대조한 위치에서 읽는다. C 탐침으로 크기·필드 위치·상수를 대조한다. 신호 처리기는 `write`·`__error`만 부른다. 자식은 `POSIX_SPAWN_CLOEXEC_DEFAULT`로 명시한 fd만 받고, 빈 환경·새 프로세스 그룹·기본 신호 동작으로 시작한다 | SEC-2, SEC-3 | sys ABI 대조 시험(`xcrun clang` 탐침), 대장(`docs/security/unsafe.md`)과 `check-unsafe`, ⑪·⑫ 완료 조건의 fd·신호 시험 |

## 5. 남는 위험

- **같은 사용자 권한 에이전트의 OS 격리 한계(T-01·T-04·T-09·T-10)**: 계보 확인과 승인 대기열은 실수와 가벼운 주입을 막는 장치이며 같은 macOS 사용자로 도는 에이전트를 완전히 가두지 못한다. 에이전트가 앱을 새로 띄우면(launchd 아래 끊긴 계보) 앱 역할이 부여되지만 승인은 실제 사용자 입력·인증이 필요하다. `~/.kestrel/` 데몬·감사 기록과 볼트 노트도 파일 권한(`0600`/`0700`)에 의존하고 별도 앱 수준 암호화가 없어, 같은 사용자 권한 프로세스의 직접 파일 읽기·수정을 막지 못한다. 강한 격리(공급자 샌드박스·OS 샌드박스 프로필)는 M5 설계에서 보안 점검과 함께 정한다(PLAN 3.1).
- **ad-hoc 서명과 로컬 교체 한계(T-04)**: 로컬 직접 빌드와 hardened runtime ad-hoc 서명만 쓰고 공증·App Store 배포는 하지 않는다(PLAN 1.3). 같은 사용자가 번들을 바꿔치기해 다시 ad-hoc 서명하는 공격은 서명 검증만으로 막지 못한다. 개발 중 번들 없이 실행할 때는 승인 기능과 알림 센터가 꺼진다.
- **사용자 오승인·승인 없는 모드·의미적 왜곡(T-01·T-02·T-08·T-10)**: 사용자가 승인 없는 일반 명령 모드를 직접 고르거나 권한 요청·외부 링크·`kestrel.json` 신뢰·정리 노트 확정을 부주의하게 허용하면 위험 동작이 실행된다. 정리 에이전트가 형식 검사 규칙을 지키면서 사실과 다른 요약·다이어그램을 쓰는 의미적 왜곡은 자동 검사로 막지 못하며, 원본 링크·초안 표시와 사용자 검토에 의존한다.
- **M0 관문 구현·범위의 한계(T-18~T-21)**:
  - `check-comments`: 문자열·heredoc 본문에 담아 다른 해석기에 넘기는 코드(`bash -c`·`eval`·`trap`·`sh <<EOF`), `alias`, 마크다운·일반 텍스트 안의 숨은 지시는 검사 범위 밖이다(`docs/spec/repo.md` ②, 코드 검토로 보완).
  - `check-deps`: 저장소 밖 cargo 설정(상위 폴더·`CARGO_HOME`)과 rustup 기본 툴체인은 1장 신뢰 경계에 따라 검사하지 않는다.
  - `scan-secrets`: 정해진 패턴만 탐지하므로 임의 형식의 비밀번호, 미등록 서비스 키, 인코딩·분할된 비밀값, 실제 대화·사용량 문장은 자동으로 잡지 못한다(보안 점검으로 보완). ②~⑤ 공통으로 모든 깊이의 `.git` 폴더(접기 비교), 루트 직속 `target`·`.runs`·`.shots` 폴더와 모든 깊이의 `.DS_Store` 파일(정확한 이름)은 제외한다. 링크를 따라가지 않으며 ③은 발견한 링크 자체를 거부한다.
  - `check-unsafe`는 T-21의 낱말과 대장 행을 맞추고 검사 밖 파일의 소스 포함을 막는다. 불변식 내용의 타당성과 FFI 시그니처가 SDK 헤더와 일치하는지는 확인하지 못한다. 매크로 본문이나 이름을 바꾼 `global_asm`은 여러 번 펼쳐도 원래 자리만 한 번 센다.
- **M1 기반 라이브러리의 한계(T-23·T-24)**
  - ABI 대조는 sys가 쓰는 구조체·필드·상수만 본다. 시험은 빌드한 기기의 macOS(CI는 macOS 15)에서 돌므로, 최소 대상 macOS 14.2에서의 동작은 실기로 확인하지 않았다.
  - 유니코드 자료에는 공식 해시 파일이 없어 반입할 때 `unicode.org`의 HTTPS를 믿는다. 반입 뒤의 변조는 `SHA256SUMS` 시험과 `gen-unicode --check`가 막는다.
- **후속 마일스톤 실측(T-01~T-17)** M0 관문(①~⑥)은 구현했고, M1~M9의 런타임 장치는 아직이다. 다음 다섯 가지는 실측해 확정한다.
  - M5: 강한 OS·공급자 샌드박스 격리 설계, Ghostty AppleScript `command`의 셸 해석 여부 실측
  - M6: 합성 입력 이벤트·접근성 동작과 실제 사용자 입력의 구분 가능 여부 실측(불가 시 모든 승인·정책·설정 변경을 macOS 사용자 인증으로 확정), 공급자 실제 실행 메시지 구조 실측 및 계약 시험
  - M7: 정리 에이전트용 공급자의 자체 읽기 도구 제한 가능 여부 확인과 지원표 확정

## 6. 6.4 대조

| # | PLAN 6.4 위협 | 이 문서의 행 | SEC ID |
|---|---|---|---|
| 1 | 에이전트의 위험 명령 | T-01 | SEC-3, SEC-9 |
| 2 | 에이전트의 사용자 사칭 | T-04 | SEC-7 |
| 3 | 공급자 변경에 따른 권한 우회 | T-02 | SEC-9 |
| 4 | 표시 위장·위험 링크 | T-08 | SEC-5 |
| 5 | Ghostty 명령 주입 | T-06 | SEC-3, SEC-5 |
| 6 | 볼트 밖 파일 접근 | T-07 | SEC-4, SEC-9 |
| 7 | 기록 위조 | T-09 | SEC-13 |
| 8 | 같은 기기의 다른 사용자 | T-05 | SEC-4, SEC-7 |
| 9 | 비밀값 유출 | T-11, T-20 | SEC-5, SEC-8 |
| 10 | 악성 저장소 설정 | T-03 | SEC-3, SEC-9 |
| 11 | 메모리 안전 | T-15, T-21 | SEC-2 |
| 12 | 자원 고갈 | T-12 | SEC-6, SEC-7 |
| 13 | 악성 이미지·글 | T-13 | SEC-6 |
| 14 | 악성 다이어그램 | T-14 | SEC-5, SEC-6 |
| 15 | 정리 결과 오염 | T-10 | SEC-4, SEC-7, SEC-9, SEC-13 |
| 16 | 공급망 | T-19, T-22 | SEC-1, SEC-12 |

- PLAN 6.4 16개 항목을 모두 이 문서의 행과 SEC ID에 이었다.
- T-16(SEC-10), T-17(SEC-11), T-18(M0 ② `check-comments`, PLAN 6.3)은 PLAN 6.2·6.3과 `docs/spec/repo.md` ②에서 더한 행이다.
