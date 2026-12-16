# Ghostty 1.4.0 TUI 기능 조사

> 이 조사는 처음 계획(터미널 앱) 때 했다. 계획을 macOS 앱으로 바꾼 뒤에는 4장 AppleScript 부분만 쓴다(`docs/PLAN.md` 3.5).

- 확인 날짜: 2026-12-16
- 대상 환경: Ghostty 1.4.0 (`<도구> --version (2026-12-16)`), macOS 기준, Rust 외부 crate 없이 이스케이프 시퀀스 직접 처리.
- 표기: `ESC = 0x1B`, `CSI = ESC [`, `OSC = ESC ]`, `DCS = ESC P`, `APC = ESC _`, `ST = ESC \` (OSC는 `BEL` `0x07`도 허용), `SP = 0x20`.

## 1. 기능 표

| 기능 | Ghostty 1.4 지원 | 켜고 끄는 시퀀스 | 지원 감지 방법(질의와 응답) | 대체 방법 | 출처 |
|---|---|---|---|---|---|
| kitty 키보드 프로토콜(단계 플래그) | 지원(플래그 `1` disambiguate, `2` report_events, `4` report_alternates, `8` report_all, `16` report_associated + 스택) | 푸시 `CSI > flags u`, 설정 `CSI = flags ; mode u`, 팝 `CSI < number u` (종료 시 `CSI < u`) | `CSI ? u` + `CSI c` → 지원 시 `CSI ? flags u` 후 DA1, 미지원 시 DA1만 수신 | xterm `modifyOtherKeys`(`CSI > 4 ; 2 m`/`CSI > 4 ; 0 m`) 및 레거시 CSI/SS3 파싱 | `https://sw.kovidgoyal.net/kitty/keyboard-protocol/`, `https://ghostty.org/docs/vt` |
| kitty 그래픽 프로토콜(전송 방식, 형식, z-index, 유니코드 자리표시자) | 100% 완전 지원(전송 `t=d` 직접·`t=f` 파일·`t=t` 임시파일·`t=s` 공유메모리, 형식 `f=24` RGB·`f=32` RGBA·`f=100` PNG + `o=z` zlib, `z<0` 텍스트 아래·`z>=0` 위·`z<INT32_MIN/2` 배경 아래, 자리표시자 `a=p,U=1`+`U+10EEEE`, 애니메이션·상대 배치; `image-storage-limit=0`이면 비활성) | 전송·표시 `APC G <k=v,...>;<base64> ST`, 자리표시자 `APC G a=p,i=N,U=1 ST` 후 `U+10EEEE` 출력, 삭제 `APC G a=d ST` | `APC G i=31,s=1,v=1,a=q,t=d,f=24;AAAA ST` + `CSI c` → `APC G i=31;OK ST`; 자리표시자 `APC G i=31,a=q,e=T,U=1 ST` → `APC G i=31,e=T,U=1;OK ST` | 하프블록(`▀`/`▄`)·브라유 유니코드 렌더 또는 외부 뷰어(Sixel·OSC 1337 미지원) | `https://ghostty.org/docs/install/release-notes/1-4-0`, `https://sw.kovidgoyal.net/kitty/graphics-protocol/`, `ghostty +show-config --default --docs:2752-2759` |
| 동기화 출력 2026 | 지원 | 시작 `CSI ? 2026 h`, 종료(플러시) `CSI ? 2026 l` | DECRQM `CSI ? 2026 $ p` → `CSI ? 2026 ; Pm $ y` (`Pm`∈`1,2`이면 지원, `0`이면 미지원) | 프레임 전체를 단일 버퍼에 모아 `write_all` 1회 출력(차분 렌더) | `https://gist.github.com/christianparpart/d8a62cc1ab659194337d73e399004036`, `https://ghostty.org/docs/vt` |
| 크기 변경 알림 2048 | 지원(활성 시 즉시 1회 + 변경마다 알림) | 켜기 `CSI ? 2048 h`, 끄기 `CSI ? 2048 l`; 알림 수신 `CSI 48 ; rows ; cols ; height_px ; width_px t` | DECRQM `CSI ? 2048 $ p` → `CSI ? 2048 ; Pm $ y` (`Pm`∈`1,2`이면 지원) | `SIGWINCH` + `ioctl(TIOCGWINSZ)` 및 `CSI 18 t`/`CSI 14 t` | `https://gist.github.com/rockorager/e695fb2924d36b2bcf1fff4a3704bd83`, `https://ghostty.org/docs/vt` |
| 문자소 2027 | 지원(활성 시 `grapheme-width-method`와 무관하게 `unicode` 강제) | 켜기 `CSI ? 2027 h`, 끄기 `CSI ? 2027 l` | DECRQM `CSI ? 2027 $ p` → `CSI ? 2027 ; Pm $ y` (`Pm`∈`1,2`이면 지원) | 자체 UAX #29 폭 테이블 + 필요 시 테스트 출력 후 `CSI 6 n`(CPR) 실측 | `ghostty +show-config --default --docs:384-409`, `https://mitchellh.com/writing/grapheme-clusters-in-terminals` |
| 색 테마 알림 2031과 OSC 10/11 질의 | 둘 다 지원(단 `osc-color-report-format=none`이면 OSC 10/11 무응답) | 테마 알림 `CSI ? 2031 h`/`CSI ? 2031 l`, 수신 `CSI ? 997 ; 1 n`(다크) / `CSI ? 997 ; 2 n`(라이트); 전경·배경 질의 `OSC 10 ; ? ST` / `OSC 11 ; ? ST` | 테마: DECRQM `CSI ? 2031 $ p` + `CSI ? 996 n` → `CSI ? 997 ; 1\|2 n`; 색: `OSC 10 ; ? ST`, `OSC 11 ; ? ST` + `CSI c` → `OSC 10\|11 ; rgb:rrrr/gggg/bbbb ST` (`8-bit` 시 `rr/gg/bb`) | 앱 내 다크/라이트 수동 토글 및 기본 ANSI 16색 사용 | `https://contour-terminal.org/vt-extensions/color-palette-update-notifications/`, `ghostty +show-config --default --docs:3349-3366`, `https://ghostty.org/docs/vt/reference` |
| OSC 8 링크 | 지원(`link-osc8=true` 기본, 1.4.0부터 설정으로 비활성 가능) | 열기 `OSC 8 ; id=<id> ; <URI> ST`, 닫기 `OSC 8 ; ; ST` | 전용 질의 없음 → `XTVERSION`(`ghostty`) 또는 `TERM_PROGRAM=ghostty` 판별 | 평문 URL 표시(`link-url=true`로 Cmd+클릭) 또는 앱 단축키로 열기 | `ghostty +show-config --default --docs:1613-1637`, `https://ghostty.org/docs/vt/reference` |
| OSC 52 클립보드(읽기·쓰기 권한 설정) | 지원(`clipboard-read=ask`, `clipboard-write=allow` 기본; `ask`/`allow`/`deny`; 1.4.0은 `OSC 5522`도 지원) | 쓰기 `OSC 52 ; c ; <base64> ST`, 비우기 `OSC 52 ; c ; ST`, 읽기 `OSC 52 ; c ; ? ST` | DA1의 `;52` 유무(`CSI ? 62 ; 22 ; 52 c`), `XTGETTCAP` `DCS + q 4d73 ST`(`Ms`), 읽기 시 `OSC 52 ; c ; <base64> ST`(`deny`/거절 시 무응답) | macOS 로컬 `pbcopy`/`pbpaste`, 대용량·MIME은 `OSC 5522`(기본 64 MiB) | `ghostty +show-config --default --docs:2685-2722`, `https://ghostty.org/docs/vt/reference` |
| OSC 9·OSC 777 알림 | 둘 다 지원(`desktop-notifications=true` 기본; `OSC 9 ; 4`는 진행률 막대, `progress-style` 제어) | `OSC 9 ; <body> ST`, `OSC 777 ; notify ; <title> ; <body> ST` | 전용 질의 없음 → `XTVERSION` 판별(권한·설정 차단 여부는 감지 불가) | 인앱 배너 + `BEL`(`0x07`, `bell-features` 의존) 또는 `osascript` 알림 | `ghostty +show-config --default --docs:4211-4218`, `https://ghostty.org/docs/vt/reference` |
| OSC 22 포인터 모양 | 지원(W3C CSS 이름: `default`, `pointer`, `text`, `ew-resize` 등; 빈 값으로 복원) | 설정 `OSC 22 ; <css-name> ST`, 복원 `OSC 22 ; ST` 또는 `OSC 22 ; default ST` | Kitty `?` 질의 지원 미확인(추정: 미지원) → `XTVERSION` 판별(미지원 단말은 무시) | 호버 시 셀 배경·밑줄 하이라이트로 상호작용 가능 표시 | `https://ghostty.org/docs/vt/reference`, `https://ghostty.org/docs/install/release-notes/1-4-0`, `https://github.com/ghostty-org/ghostty` (`src/terminal/osc.zig`) |
| OSC 133 | 지원(셸 통합·`jump_to_prompt`·`cursor-click-to-move`·`notify-on-command-finish` 연동) | 프롬프트 `OSC 133 ; A ST`, 입력 `OSC 133 ; B ST`, 출력 `OSC 133 ; C ST`, 종료 `OSC 133 ; D ; <exit> ST` | 전용 질의 없음 → `XTVERSION` 또는 `TERM_PROGRAM=ghostty` 판별 | 전체 화면 대체 화면 TUI에서는 앱 자체 탐색·상태 관리 사용 | `ghostty +show-config --default --docs:1061-1073, 1355-1363, 3150-3170`, `https://ghostty.org/docs/vt` |
| 밑줄 스타일과 색 | 지원(`4:0`~`4:5`: 없음·실선·이중·물결·점선·파선 + `58` 색 + `59` 복원) | 스타일 `CSI 4 : 0\|1\|2\|3\|4\|5 m`, 색 `CSI 58 : 2 : : r : g : b m` / `CSI 58 : 5 : n m`, 복원 `CSI 59 m` | `XTGETTCAP` `DCS + q 536d756c78 ST`(`Smulx`), `536574756c63`(`Setulc`) 또는 `DECRQSS` `DCS $ q m ST` (1.4.0에서 밑줄 스타일 응답 반영) | 일반 밑줄 `CSI 4 m` + 전경색 구분 | `https://ghostty.org/docs/vt/reference`, `https://ghostty.org/docs/install/release-notes/1-4-0` |
| 트루컬러 | 지원(콜론·세미콜론 구문 모두 지원) | 전경 `CSI 38 : 2 : : r : g : b m`(`;2;r;g;b`), 배경 `CSI 48 : 2 : : r : g : b m`, 복원 `CSI 39 m`/`CSI 49 m` | `XTGETTCAP` `DCS + q 524742 ST`(`RGB`) 또는 `5463`(`Tc`) → `DCS 1 + r ... ST`, `COLORTERM=truecolor` | 256색 `CSI 38 ; 5 ; n m` 또는 ANSI 16색 양자화 | `https://ghostty.org/docs/vt/reference`, `ghostty +show-config --default --docs:3192` |
| 괄호 붙여넣기 | 지원(`clipboard-paste-bracketed-safe=true` 기본이라 괄호 붙여넣기 시 안전 경고 생략) | 켜기 `CSI ? 2004 h`, 끄기 `CSI ? 2004 l`; 수신 `CSI 200 ~ <텍스트> CSI 201 ~` | DECRQM `CSI ? 2004 $ p` → `CSI ? 2004 ; Pm $ y` (`Pm`∈`1,2`이면 지원) | 짧은 시간 창 내 대량 입력을 붙여넣기로 묶어 개행 실행 방지 | `ghostty +show-config --default --docs:2730-2739`, `https://ghostty.org/docs/vt` |
| 마우스(1000/1002/1003/1006/1016) | 5개 모드 모두 지원(`mouse-reporting=true` 기본; `false`·토글 시 차단, `Shift`는 `mouse-shift-capture` 영향) | `CSI ? 1000\|1002\|1003\|1006\|1016 h/l`; SGR 수신 `CSI < Cb ; Cx ; Cy M\|m` (`1006` 셀, `1016` 픽셀) | DECRQM `CSI ? <mode> $ p` → `CSI ? <mode> ; Pm $ y` (런타임 `mouse-reporting=false` 차단은 감지 불가) | `1016` 미지원 시 `1006`(셀), 마우스 차단 시 키보드 단축키 제공 | `ghostty +show-config --default --docs:1097-1134`, `https://ghostty.org/docs/vt` |
| 포커스 1004 | 지원 | 켜기 `CSI ? 1004 h`, 끄기 `CSI ? 1004 l`; 수신 획득 `CSI I`, 상실 `CSI O` | DECRQM `CSI ? 1004 $ p` → `CSI ? 1004 ; Pm $ y` | 항상 포커스 활성 상태로 간주 | `https://ghostty.org/docs/vt` |
| XTVERSION(`CSI > q`) | 지원 | 질의 전용 `CSI > q` (`CSI > 0 q`) | `CSI > q` + `CSI c` → `DCS > \| ghostty 1.4.0 ST` 후 DA1 (미지원 시 DA1만 수신) | `TERM_PROGRAM=ghostty`, `TERM_PROGRAM_VERSION` 및 DA1/DA2 참고 | `https://ghostty.org/docs/vt`, `<도구> --version (2026-12-16)` |
| DA1/DA2 | 지원(비동기 질의의 동기화 배리어 용도로 필수) | 질의 전용 DA1 `CSI c`(`CSI 0 c`), DA2 `CSI > c`(`CSI > 0 c`) | DA1 → `CSI ? 62 ; 22 c`(OSC 52 쓰기 허용 시 `; 52` 포함), DA2 → `CSI > 1 ; 10 ; 0 c` | 타임아웃(100~200ms) 후 보수적 기본 기능으로 동작 | `https://ghostty.org/docs/vt`, `https://github.com/ghostty-org/ghostty` (`src/termio/stream_handler.zig`) |
| 대체 화면 1049 | 지원(커서 저장/복원 + 주·대체 화면별 이미지 저장 한도 별도 적용) | 진입 `CSI ? 1049 h`, 복귀 `CSI ? 1049 l` (종료·패닉 시 반드시 복귀) | DECRQM `CSI ? 1049 $ p` → `CSI ? 1049 ; Pm $ y` | 인라인 뷰포트 모드(현재 화면 아래 영역만 렌더) | `https://ghostty.org/docs/vt`, `ghostty +show-config --default --docs:2757-2758` |
| 커서 모양 | 지원(DECSCUSR `0`~`6`; 기본 모양은 `cursor-style` 설정) | `CSI Ps SP q` (`0` 기본, `1` 깜빡임 블록, `2` 고정 블록, `3` 깜빡임 밑줄, `4` 고정 밑줄, `5` 깜빡임 바, `6` 고정 바), 표시/숨김 `CSI ? 25 h/l` | DECRQSS `DCS $ q SP q ST` → `DCS 1 $ r <Ps> SP q ST` | 모양 생략 + 셀 반전(`CSI 7 m`) 보조(단 IME용 실제 커서 좌표는 유지) | `https://ghostty.org/docs/vt/reference`, `ghostty +show-config --default --docs:1017-1051` |

- 감지 공통 패턴: 응답이 없을 수 있는 질의(`CSI ? u`, `APC G ...a=q...`, `OSC 10/11`, `CSI > q`, `DECRQM`, `DECRQSS`, `XTGETTCAP`)는 **항상 끝에 DA1(`CSI c`)을 붙여 1회 전송**하고 DA1 응답이 도착하면 질의 종료로 판정한다(DECRQM `Pm`: `0` 미인식, `1` 켜짐, `2` 꺼짐, `3` 영구 켜짐, `4` 영구 꺼짐; `https://ghostty.org/docs/vt`).

## 2. 한글 입력(IME)

- **조합 중 글자 위치**: macOS Ghostty(`SurfaceView_AppKit.swift`의 `NSTextInputClient` `setMarkedText`/`firstRectForCharacterRange`)는 조합 중 글자(preedit/marked text)를 **현재 터미널 하드웨어 커서 셀 위치**에 밑줄이 있는 인라인 오버레이로 직접 그린다. OS 후보창·한자 변환창도 같은 커서 셀 사각형 기준으로 배치된다(`https://github.com/ghostty-org/ghostty`, `https://ghostty.org/docs/install/release-notes/1-4-0`). `selection-clear-on-typing = true`(기본값)일 때 조합이 시작되면 기존 선택 영역은 해제된다(`ghostty +show-config --default --docs:619-627`).
- **PTY 전달 시점**: 조합 중 자모는 앱으로 오지 않고 확정된 완성 UTF-8만 PTY 입력으로 들어온다(`https://github.com/ghostty-org/ghostty`).
- **앱 커서 배치 규칙**: 텍스트 입력 포커스가 있을 때 Kestrel은 **매 프레임 렌더 직후** 반드시 실제 터미널 커서를 `CSI row ; col H`로 **다음 글자가 입력될 편집 지점**에 옮겨 두어야 한다. 가짜 반전 커서만 그리고 하드웨어 커서를 화면 구석에 두면 조합 중인 한글과 후보창이 엉뚱한 곳에 뜬다.
- **커서 표시와 주의점**: 입력란 활성 시 `CSI ? 25 h`로 커서를 보이게 두는 것이 안전하다(커서를 숨긴 `CSI ? 25 l` 상태에서도 프리에딧 위치가 커서 좌표를 정확히 따르는지는 실기 미확인 — 추정상 커서 좌표를 쓰나 검증 필요). Ghostty 1.4.0에서 전각 문자 사이 한글 조합 시 범위 초과 버그(`#13659`)가 수정되었으나(`https://ghostty.org/docs/install/release-notes/1-4-0`), Kitty 키보드 플래그 `8`/`16`과 한글 IME 조합·방향키 커밋의 경계 동작은 실기 확인이 필요하다.

## 3. 문자 폭

- **동아시아 폭(EAW)**: 한글 완성형·한자 등 `W`(Wide)·`F`(Fullwidth)는 **2칸**, 영문·반각 등 `Na`/`H`/`N`은 **1칸**이다. 동아시아 모호 폭 `A`(Ambiguous, 예: `①`, 일부 기호·괘선)는 **1칸**으로 계산되며, `ghostty +show-config --default --docs`에 모호 폭을 2칸으로 강제하는 설정 키는 없다(`ghostty +show-config --default --docs`, `https://github.com/ghostty-org/ghostty`).
- **이모지**: `Emoji_Presentation=Yes` 이모지, `Base + VS16(U+FE0F)`, 국기 지역 지시자 쌍(`🇰🇷`), 피부톤 수식자, ZWJ 결합 이모지(`🧑‍🌾`)는 그래핌 클러스터 단위 **2칸**이다. 반대로 `Base + VS15(U+FE0E)` 텍스트 표현 시퀀스는 **1칸**으로 처리한다(`https://mitchellh.com/writing/grapheme-clusters-in-terminals`, `https://ghostty.org/docs/vt`).
- **결합 문자**: 결합 발음 기호(`Mn`/`Me`), 변이 선택자, ZWJ 등 결합 문자는 앞선 기저 셀에 합쳐져 **추가 폭 0칸**을 차지한다(단 `legacy` 방식에서는 `wcswidth`류 코드포인트별 계산으로 피부톤 이모지·비영문 폭이 어긋날 수 있다; `ghostty +show-config --default --docs:392-395`).
- **모드 2027과의 관계**: Ghostty 기본값은 `grapheme-width-method = unicode`이지만 사용자가 `legacy`로 바꿀 수 있다(`ghostty +show-config --default --docs:384-409`). Kestrel이 `CSI ? 2027 h`를 켜면 사용자 설정과 무관하게 **`unicode` 클러스터 폭 계산이 강제**되며, `CSI ? 2027 l`로 끄면 원래 설정으로 돌아간다(`ghostty +show-config --default --docs:403-405`). Kestrel은 자체 Rust UAX #29 + EAW + VS15/VS16 폭 계산기를 구현하고 시작 시 모드 2027을 켜면 Ghostty와 커서 위치를 맞출 수 있다.

## 4. AppleScript로 할 수 있는 것

- 출처: `sdef /Applications/Ghostty.app` (`Ghostty Suite`, `macos-applescript = true` 기본 `ghostty +show-config --default --docs:3904-3912`), `ghostty +list-actions`.
- **클래스 계층**: `application` (`front window`, `frontmost`, `version`, `windows`, `terminals`) → `window` (`id`, `name`, `selected tab`, `tabs`, `terminals`) → `tab` (`id`, `name`, `name override`, `index`, `selected`, `focused terminal`, `terminals`) → `terminal` (`id`, `name`, `name override`, `working directory`, `pid`, `tty`).
- **표면 설정 레코드(`surface configuration`)**: `new surface configuration` (`from` 선택)으로 생성. 속성: `font size`, `initial working directory`, `command`, `initial input`, `wait after command`, `environment variables`(`KEY=VALUE` 목록).
- **창·탭·분할 만들기 및 닫기**:
  - 창: `new window` (`with configuration` 선택) → `window`, `close window`.
  - 탭: `new tab` (`in` `window` 선택, `with configuration` 선택) → `tab`, `close tab`.
  - 분할: `split` (대상 `terminal`, `direction` 열거형 `split direction`: `right`|`left`|`down`|`up`, `with configuration` 선택) → `terminal`, `close`.
- **명령 실행**:
  - 새 표면 기동 시 `surface configuration`의 `command`(셸 대신 실행)·`initial working directory`·`environment variables`·`initial input`·`wait after command` 지정.
  - 기존 `terminal`에 Ghostty 액션 문자열 실행: `perform action` (`<text>` `on` `terminal` → `boolean`; 88종 액션은 `ghostty +list-actions`, 예: `new_split`, `goto_split`, `resize_split`, `toggle_split_zoom`, `set_surface_title`, `write_screen_file`, `reload_config`).
- **글자·키·마우스 입력**:
  - 붙여넣기식 텍스트 입력: `input text` (`<text>` `to` `terminal`).
  - 키 이벤트 전송: `send key` (`<key name>`, `action` `press`|`release`, `modifiers` `shift,control,option,command`, `to` `terminal`; 데드키 합성 미지원).
  - 마우스 이벤트 전송: `send mouse button` (`left button`|`right button`|`middle button`), `send mouse position` (`x`, `y` 픽셀), `send mouse scroll` (`x`, `y`, `precision`, `momentum`).
- **포커스·전환**: `focus` (`terminal`, 창을 앞으로 가져옴), `activate window` (`window`), `select tab` (`tab`). 표준 스위트로 `count`, `exists`, `quit` 제공.

## 5. TUI에 영향을 주는 설정 키

- `clipboard-read` (기본 `ask`): OSC 52/5522 클립보드 읽기 권한(`ask`/`allow`/`deny`); `deny`·거절 시 무응답(`ghostty +show-config --default --docs:2685-2695`).
- `clipboard-write` (기본 `allow`): OSC 52/5522 쓰기 권한(`ask`/`allow`/`deny`); `clipboard-write-limit-bytes`(기본 `67108864`, 64 MiB)는 OSC 5522 상한(`ghostty +show-config --default --docs:2697-2722`).
- `desktop-notifications` (기본 `true`): `false`이면 OSC 9·OSC 777 알림이 무시된다(`ghostty +show-config --default --docs:4211-4213`).
- `macos-option-as-alt` (기본 미지정; US 레이아웃 `true`, 그 외 `false`): `false`이면 Option+키가 Alt 시퀀스 대신 macOS 유니코드 문자를 입력한다(`ghostty +show-config --default --docs:3815-3847`).
- `term` (기본 `xterm-ghostty`): `$TERM` 값; SSH/sudo 시 terminfo 누락을 막으려면 `shell-integration-features`의 `ssh-env`/`ssh-terminfo` 연동 확인 필요(`ghostty +show-config --default --docs:3190-3214, 4246-4252`).
- `grapheme-width-method` (기본 `unicode`): `legacy` 설정 시 폭이 달라지나 모드 2027 활성 시 `unicode` 강제(`ghostty +show-config --default --docs:384-409`).
- `osc-color-report-format` (기본 `16-bit`): OSC 4/10/11 응답 형식(`16-bit`/`8-bit`/`none`); `none`이면 색 질의 무응답(`ghostty +show-config --default --docs:3349-3366`).
- `image-storage-limit` (기본 `320000000`, 320 MB): 화면당(주·대체 별도) Kitty 그래픽 메모리 상한; `0`이면 이미지 비활성(`ghostty +show-config --default --docs:2752-2759`).
- `mouse-reporting` (기본 `true`) / `mouse-shift-capture` (기본 `false`): 마우스 보고 전체 차단 여부와 Shift+클릭 전달 여부 결정(`ghostty +show-config --default --docs:1097-1134`).
- `clipboard-paste-protection` / `clipboard-paste-bracketed-safe` (기본 둘 다 `true`): 모드 2004를 켜지 않으면 개행 포함 붙여넣기에 확인 창이 뜬다(`ghostty +show-config --default --docs:2730-2739`).
- `link-osc8` (기본 `true`, 1.4.0+) / `link-url` (기본 `true`): `link-osc8=false`이면 OSC 8 링크 강조·미리보기·열기가 꺼진다(`ghostty +show-config --default --docs:1613-1637`).
- `macos-applescript` (기본 `true`): `false`이면 AppleScript 사전과 모든 창·탭·분할 제어 명령이 차단된다(`ghostty +show-config --default --docs:3904-3912`).
- `vt-window-resize-allowed` / `title-report` (기본 둘 다 `false`): `CSI 8 ; r ; c t` 창 크기 변경과 `CSI 21 t` 제목 질의를 기본 차단한다(`ghostty +show-config --default --docs:2741-2750, 3376-3391`).
- `macos-auto-secure-input` (기본 `true`): 비밀번호 프롬프트 추정 시 macOS Secure Input을 켜 외부 키 후킹·자동화를 막는다(`ghostty +show-config --default --docs:3876-3892`).

## 6. 지원하지 않거나 확인 못 한 것

- **미지원(확인됨) — Sixel·iTerm2 이미지(`OSC 1337`)**: Ghostty는 Kitty 그래픽 프로토콜만 지원하며 Sixel과 OSC 1337은 미지원(`https://ghostty.org/docs/install/release-notes/1-4-0`).
- **미지원(확인됨) — Kitty 알림(`OSC 99`)**: 1.4.0에서 파싱만 추가되었고 데스크톱 알림 실행은 미구현(`OSC 9`/`OSC 777` 사용; `https://ghostty.org/docs/install/release-notes/1-4-0`).
- **미지원(확인됨) — 동아시아 모호 폭 2칸 설정**: `ghostty +show-config --default --docs`에 Ambiguous Width 변경 키 없음.
- **미지원(확인됨) — AppleScript 화면/스크롤백 읽기**: `sdef /Applications/Ghostty.app`에 출력 텍스트 조회 명령 없음(파일 덤프 액션 `write_screen_file`/`write_scrollback_file`은 `ghostty +list-actions:34-36`에 별도 존재).
- **기본 비활성 VT 기능**: `CSI 8 ; r ; c t` 창 크기 변경(`vt-window-resize-allowed=false`), `CSI 21 t` 제목 보고(`title-report=false`), `DECRQCRA` 체크섬(`vt-xt-checksum-report=false`), `KAM`(`vt-kam-allowed=false`)(`ghostty +show-config --default --docs:2741-2750, 3368-3406`).
- **미확인(로컬 PTY 실측 필요) — OSC 22 스택(`>`, `<`)·질의(`?__current__`)**: `src/terminal/osc.zig`의 단순 문자열 설정·빈 값 리셋은 확인했으나 Kitty 스택/질의 응답 여부는 미확인(추정: 미지원 가능성).
- **미확인(로컬 실기 필요) — 커서 숨김(`CSI ? 25 l`) 중 한글 IME 프리에딧 위치 및 Kitty 키보드 플래그 `8`/`16`과 두벌식 IME 조합·방향키 커밋 동작**: 문서·이슈만으로 단정 불가, Ghostty 1.4.0 실기 확인 필요.
- **미확인(로컬 PTY 실측 필요) — Ghostty 1.4.0 실제 PTY에서의 `DA1` `;52` 조건, `DECRQSS` `SP q` 응답, `XTGETTCAP` 지원 키 전체 목록, `OSC 52` 하드코딩 최대 바이트 한도**: 웹 문서·설정 주석(`ghostty +show-config --default --docs:2700-2701`)만 확인했고 실측 미수행.
