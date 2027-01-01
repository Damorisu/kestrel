# kestrel-proto 명세 (M5~M7)

- 데몬과 창·명령줄이 주고받는 말의 형이다. json의 `rpc`(Strict)와 `jsonl`을 쓰고, 소켓과 파일은 모른다. 모든 값은 받는 쪽에서 형으로 바꾼 뒤에만 쓴다.

## 틀

- 한 줄이 메시지 하나다. 요청은 64 KiB(`MAX_REQUEST`), `tool.call`은 정리한 글 256 KiB가 이스케이프되어도 들어가게 640 KiB(`MAX_TOOL_REQUEST`), 노트를 붙인 `agent.run`과 `agent.say`는 384 KiB(`MAX_LONG_REQUEST`), 데몬이 보내는 줄은 20 MiB(`MAX_REPLY`)까지이고 깊이는 16이다. 넘거나 틀린 줄을 보낸 연결은 끊는다.
- 첫 메시지는 `hello`다. 판 번호는 주고받지 않는다. 데몬이 같은 판의 프로그램인지를 코드 해시로 확인하기 때문이다(`daemon.md` 역할 판정).
- 데몬이 먼저 보내는 것은 알림뿐이다. `overview`는 목록이 바뀔 때마다 전체를 보내고, `moments`는 따라가는 에이전트의 새 기록을 보내고, `stopping`은 데몬이 스스로 끝나기 직전에 한 번 보낸다.

## 형

- `Mode`: `Window`·`Command`·`Tools`. 접속한 쪽이 자기를 무엇으로 띄웠는지다.
- `Role`: `App`·`Client`·`Tool`. `name(&self)`은 각각 `app`·`client`·`tool`을 돌려준다. 데몬이 정한다. 판정은 `daemon.md`에 있다.
- `Call`: 요청이다. `method(&self)`가 이름을, `allows(&self, Role) -> bool`이 역할마다의 허용을 정한다.

| 요청 | 이름 | 인자 | 결과 | 허용 |
|---|---|---|---|---|
| `Hello` | `hello` | mode | `Welcome(Role)`, `Tools`이면 `{ adds }` | 모두 |
| `Status` | `status` | – | `Status { pid, started, windows, projects, schedules }` | 모두 |
| `Stop` | `stop` | – | 없음 | App·Client |
| `Watch` | `watch` | – | `Overview { projects, terminals, agents, checkups, profiles, schedules }`, 그 뒤로 알림 | App·Client |
| `Look` | `look` | – | 없음. 폴더와 브랜치를 다시 읽고 달라졌으면 알린다 | App·Client |
| `Add` | `project.add` | path | `Added(Id)` | App·Client |
| `Rename` | `project.rename` | id, name | 없음 | App·Client |
| `Remove` | `project.remove` | id | 없음 | App·Client |
| `Clone` | `project.clone` | repository, path | `Added(Id)` | App·Client |
| `Branches` | `space.branches` | project | `Branches(Vec<String>)` | App·Client |
| `Make` | `space.make` | project와, new·branch·pull 가운데 하나 | `Added(Id)` | App·Client |
| `Archive` | `space.archive` | id, archived | 없음 | App·Client |
| `Open` | `terminal.open` | space, command(선택) | `Added(Id)` | App·Client |
| `Show` | `terminal.show` | id | 없음 | App·Client |
| `Begin` | `terminal.begin` | id | path, command(있을 때만 원문), program(이어 열거나 스크립트일 때만 프로그램과 인자), watch(스크립트일 때만 `Watch`) | App·Client |
| `Finish` | `terminal.finish` | id, code(0~255) | 없음 | App·Client |
| `Check` | `agent.check` | – | 없음. 도구를 살펴보고 결과를 `overview`로 알린다 | App·Client |
| `Run` | `agent.run` | space, `Setup`의 멤버, text, 있으면 attached | `Added(Id)` | App·Client. 승인 없는 명령, 노트를 지정한 실행, 붙인 노트가 있는 것은 **App만** |
| `Say` | `agent.say` | id, text, 있으면 attached | 없음 | App·Client. 붙인 노트가 있으면 **App만** |
| `Halt` | `agent.stop` | id | 없음 | App·Client |
| `Shelve` | `agent.archive` | id, archived | 없음 | App·Client |
| `Follow` | `agent.follow` | id | `Timeline { first, moments }`, 그 뒤로 `moments` 알림 | App·Client |
| `SignIn` | `agent.sign_in` | provider | 없음. 로그인을 시작하고 결과를 `overview`로 알린다 | **App만** |
| `Settle` | `agent.settle` | id, ask, allowed | 없음 | **App만** |
| `Cap` | `agent.cap` | id, cap? | 없음. 없으면 상한을 없앤다 | **App만** |
| `Manner` | `agent.manner` | id, manner? | 없음. 없으면 묻고 한다 | **App만** |
| `Notes` | `agent.notes` | agent, notes? | 없음. 없으면 노트를 쓰지 않는다 | **App만** |
| `Tool` | `tool.call` | name, arguments | `{ text, failed }` | **Tools 접속만** |
| `Describe` | `agent.describe` | id, title, labels? | 없음. 없으면 라벨을 모두 뗀다 | App·Client |
| `Erase` | `agent.delete` | id | 없음 | **App만** |
| `ScheduleAdd` | `schedule.add` | name?, target, cadence, text, max_runs?, expires_at? | `Added(id)` | **App만** |
| `ScheduleSet` | `schedule.set` | id, active | 없음 | 켜기는 **App만**, 멈추기는 App·Client |
| `ScheduleDelete` | `schedule.delete` | id | 없음 | **App만** |
| `Keep` | `profile.keep` | name, note?, `Setup`의 멤버 | 없음. 같은 이름이 있으면 바꾼다 | **App만** |
| `Forget` | `profile.forget` | name | 없음 | **App만** |
| `Journal` | `journal.set` | 있으면 vault(절대 경로) | 없음 | **App만** |
| `Helpers` | `agent.helpers` | id, allowed | 없음 | **App만** |
| `Recipe` | `agent.recipe` | of, bond, `Setup`의 멤버, text | 새 에이전트의 번호 | **App만** |
| `Answer` | `agent.answer` | id | `{ text }` | App·Client |
| `Reopen` | `agent.reopen` | id | 터미널의 번호 | **App만** |
| `Sessions` | `session.list` | space | `{ sessions }` | **App만** |
| `Adopt` | `session.adopt` | space, session | 새 에이전트의 번호 | **App만** |
| `Organized` | `organized.list` | vault | `Shelf`: 정리 폴더와 그 볼트의 `Organized` 목록 | **App만** |
| `Shelf` | `organized.place` | vault, folder | 없음 | **App만** |
| `Confirm` | `organized.keep` | id, path, digest | 없음 | **App만** |
| `Ledger` | `ledger.list` | vault | 그 볼트의 `Ledger` | **App만** |
| `Judge` | `ledger.judge` | vault, path, item, digest | 없음 | **App만** |
| `Dismiss` | `ledger.dismiss` | ids | 없음 | **App만** |
| `Scripts` | `script.list` | space | `Scripts`(없으면 빈 객체) | **App만** |
| `Trust` | `script.trust` | space, digest | 없음 | **App만** |
| `Launch` | `script.run` | space, name, digest | 터미널의 번호 | **App만** |
| `Again` | `terminal.again` | id | 없음 | App·Client |
| `Pulse` | `terminal.pulse` | id, healthy | 없음 | App·Client |
| `End` | `terminal.end` | id | 없음 | App·Client |

- 역할이 할 수 없는 요청은 먼저 `Denied`로 답한다.

- `watch`의 답과 `overview`의 `terminals`는 터미널 목록이다. 각 항목은 id·space·number·opened와, 있으면 command(가린 글)·agent(이어 연 에이전트)·service(스크립트)·began·ended·code를 담는다. 닫혔으면 closed가 참이다. 시각은 유닉스 밀리초다. id가 겹치면 목록을 받지 않는다.
- `Project { id, name, spaces: Vec<Space> }`, `Space { id, name, path, branch: Option<String>, missing: bool, archived: bool }`. 번호는 base의 `Id`다. `branch`가 없거나 `missing`·`archived`가 거짓이면 그 멤버를 쓰지 않는다. 번호가 겹치거나 작업 공간이 없는 프로젝트가 있으면 목록 전체를 받지 않는다.
- `Source`: `New(String)`·`Branch(String)`·`Pull(u32)`. 작업 공간을 무엇에서 만드는지다. PR 번호는 1부터다.
- `clean_branch(&str) -> Option<&str>`는 앞뒤 공백을 빼고 git이 받는 브랜치 이름만 돌려준다. `-`로 시작하는 이름과 `HEAD`는 받지 않는다. `clean_repository(&str) -> Option<String>`은 `owner/repo`, `https://github.com/…`, `git@github.com:…`만 받아 `.git`으로 끝나는 주소 하나로 맞춘다. 읽을 때는 이미 맞춰진 이름과 주소만 받는다. `repository_name`은 주소의 저장소 이름이다.
- `Checkup { provider, path, version, models, trouble, signed_out }`: 도구 하나를 살펴본 결과다. `path`는 찾은 프로그램, `version`은 확인한 판, `models`는 고를 수 있는 `Model { id, name }`, `trouble`은 쓸 수 없는 까닭, `signed_out`은 창에서 로그인할 수 있는 도구에 로그인해야 하는지다. 도구마다 하나까지다.
- `Status.schedules`는 켜 둔 수다. `Overview.schedules`는 일정과 하트비트를 합쳐 50개까지다. 에이전트마다 하나만 켤 수 있다.
- `Target`은 작업 공간 번호(`space`)와 `Setup`의 멤버, 또는 에이전트 번호(`agent`)다. 승인 없는 명령은 받지 않고 토큰 상한이 있어야 한다. `Cadence`는 `cron`(다섯 칸, 256바이트까지)이나 하트비트에만 쓰는 `every`(1분~30일, 밀리초)다.
- `Schedule`에는 등록할 때의 값과 id, state(`active`·`paused`·`ended`), runs, failures, created, next_at?, last_at?, last_agent?, last_error?(8 KiB까지)를 싣는다. 이름은 100자, 지시는 24 KiB까지다. 최대 횟수는 1~10,000회, 만료는 첫 차례 이상, 등록 뒤 1,830일 이내다. 시각은 유닉스 밀리초다.
- `Setup { provider, model, manner, cap, command, notes, organizing }`: 에이전트를 어떻게 돌리는지다. `Provider`는 `Claude`·`Agy`·`Codex`·`Plain`(승인 없는 명령, 이름은 `command`), `model`은 고른 모델의 번호(없으면 도구의 기본), `Manner`는 `Asks`(`ask`, 묻고 하기)·`Reads`(`read`, 읽기만), `cap`은 토큰 상한(1 이상, 없으면 상한 없음)이다. `command`는 `Plain`에만 있고, `Plain`에는 다른 것을 정할 수 없다. 어긋나면 `Invalid`다. `Asks`는 쓰지 않는다. `Setup::usual(provider)`은 모두 기본값이다.
- `notes: Option<Notes>`는 없으면 쓰지 않는다. 옛 에이전트와 프로필도 그대로 읽는다. `Notes { vault, folder, adds }`는 볼트의 절대 경로, 맨 위 폴더 이름(빈 글이면 전체), 덧붙이기 여부다. 경로는 1,024바이트, 폴더 이름은 1,023바이트까지다. 둘에 제어 글자나 방향 제어 문자, 이름에 `/`나 첫 글자 `.`이 있으면 거절한다.
- `organizing: Option<Organizing>`은 정리 에이전트에만 있다. `Organizing { from, forms }`의 `Material`은 `Notes`(`notes`, 볼트 안의 경로나 `이름#제목` 1~16개, 모두 4 KiB)·`Folder`(`folder`)·`Days`(`days`, 1~366)·`Agent`(`agent`) 가운데 하나이고, `forms`는 서로 다른 형태의 이름 8개까지다(비면 에이전트가 정한다). 숨은 경로와 `..`는 받지 않는다. 있으면 `notes`가 볼트 전체이고 덧붙이지 않으며 방식이 `Reads`이고 공급자가 `Provider::organizes`여야 한다. `grant()`의 노트는 `Saves`다. 프로필에는 쓸 수 없다.
- `Tools`의 인사는 무엇을 할 수 있는지(`Grant { notes: Option<Access>, helpers }`, `Access`는 `Reads`·`Adds`·`Saves`)를 알려 준다. `Setup::grant()`의 노트는 범위가 없으면 None, 방식이 읽기만이면 `Reads`다.
- `helpers`는 하위 에이전트를 만들 수 있는지다. 거짓이면 쓰지 않는다. 승인 없는 명령과 정리 에이전트에는 쓸 수 없고, 참이면 `agent.run`은 `App`만 할 수 있다. 그 뒤에는 `tool.call`만 받는다. 인자에 신원을 받지 않는다. 인사와 부름, 설정과 프로필을 주고받아 원래 값이 나오고 잘못된 범위는 거절되는지 확인한다.
- `Profile { name, note, setup }`: 이름을 붙여 둔 `Setup`이다. `note`는 언제 쓰는지 적은 한 줄로 200자까지이고 비면 쓰지 않는다. 목록은 50개까지이고 이름이 겹치면 받지 않는다. `overview`의 `profiles`로 알린다.
- `Agent { id, space, setup, title, labels, condition, opened, changed, model, tokens, asks, trail, past, archived }`: 목록에 싣는 에이전트다. `setup`의 멤버는 풀어서 쓰고, 고른 모델은 `choice`로 적는다. `model`은 도구가 알려 준 모델 이름, `Condition`은 `Waiting`(자리나 메모리를 기다림)·`Starting`·`Working`·`Resting`(다음 지시를 기다림)·`Stopped`(사용자가 멈춤)·`Failed`다. `asks`가 비어 있지 않으면 허용을 기다리는 중이다. `labels`는 5개까지이고 하나에 20자까지다. 공백·`#`·제어 문자가 없고 서로 달라야 하며, 비었으면 쓰지 않는다.
- `split_title(&str) -> Option<(String, Vec<String>)>`은 한 줄로 적은 글을 제목과 라벨로 나눈다. 끝에 이어진 `#낱말`들이 라벨이고 겹친 것은 하나로 친다. `#`만 있는 낱말과 가운데의 `#낱말`은 제목이다. 제목이 비거나 한도를 넘으면 None이다. `join_title(&str, &[String]) -> String`은 그 반대다.
- `trail`은 에이전트가 가장 최근에 주고받은 `Moment`들이고 `past: Past { told, turned, asked, settled, called, returned }`는 거기서 빠진 것의 수다. 둘을 더하면 지금까지 주고받은 수다. `Told`·`Turned`·`Asked`·`Settled`·`Called`·`Returned`만 싣는다. 글은 64자(`MAX_BRIEF`)까지이고 `Asked`의 `detail`은 비운다. `trace`는 대화(앞의 네 가지)와 명령(뒤의 두 가지)을 따로 30개씩 남기고 오래된 것부터 `past`로 센다. `fold`는 모두 `past`로 옮긴다. 60개(`MAX_TRAIL`)를 넘거나 다른 기록이나 긴 글이 섞이면 목록을 받지 않는다. 비었거나 모두 0이면 쓰지 않는다.
- `Ask { id, at, deed, what, detail, cut }`: 답을 기다리는 허용 요청이다. `Deed`는 `Run`·`Read`·`Search`·`Write`·`Fetch`·`Other`, `what`은 명령·파일·주소, `detail`은 바꿀 내용이나 설명, `cut`은 `detail`이 잘렸는지다. 번호는 에이전트 안에서 겹치지 않고, 겹친 목록은 `Invalid`다. `asks`의 글은 `App`에게는 가리지 않은 원문이고 다른 접속에게는 가린 것이다. 기록에 남는 `Asked`의 글도 가린 것이다. `cut`인 요청은 허용할 수 없다(`Denied`).
- `Moment { at, act }`: 기록 하나다. `Act`는 `Told`(지시)·`Said`(글)·`Thought`(생각)·`Called`(도구를 부름)·`Returned`(도구의 결과)·`Changed`(파일 변경)·`Asked`·`Settled`(허용·거부와 `Judge`: 사람 `Person`, 시간이 지남 `Time`, 묻지 않고 거부 `Rule`, 멈춤 `End`)·`Turned`(차례가 끝남: `End`와 토큰·걸린 시간)·`Trouble`(문제)이다. `Called`와 그 결과는 같은 `call`로 잇는다. 실패한 `Returned`의 글이 비었으면 거부하거나 멈춰서 끝까지 하지 않은 것이다.
- `Excerpt { name, text }`: 지시에 붙인 노트다(`attached`). `Excerpt::new(name, text)`는 `text`의 앞뒤 공백과 줄바꿈·탭이 아닌 숨은 글자를 빼고 `name`의 숨은 글자를 빈칸으로 바꾼다. 이름은 1,024바이트, 글은 1바이트부터 64 KiB, 모두 합해 128 KiB, 16개까지다. 넘거나 숨은 글자가 있으면 `Invalid`다. 하나도 없으면 멤버를 쓰지 않는다.
- `Noted { vault, path }`: 에이전트의 세션 노트가 있는 볼트의 절대 경로와 볼트 안의 경로다. `Agent`의 `note`이고 없으면 쓰지 않는다. `overview`의 `journal`은 세션 노트를 남기는 볼트의 절대 경로이고 남기지 않으면 없다.
- `Pull { at, repository, number }`: 에이전트가 만든 PR이다. `gh pr create`가 든 명령이 성공하면 그 출력의 뒤에서부터 `https://github.com/<소유자>/<저장소>/pull/<번호>`를 찾아 `Agent`의 `pulls`에 더한다. 같은 PR은 한 번만 적고 8개(`MAX_PULLS`)까지 둔다. 없으면 쓰지 않는다. 보낼 때는 때와 주소를 적는다.
- `Kin { of, bond }`: 다른 에이전트에 딸린 에이전트의 `kin`이다. `of`는 그 에이전트의 번호, `Bond`는 `Helper`(하위)·`Advisor`(조언)·`Member`(위원)·`Heir`(인계)다. 없으면 쓰지 않는다. 받는 쪽은 그 에이전트가 목록에 없으면 홀로인 것으로 본다. `agent.recipe`의 `bond`에 `Helper`는 쓸 수 없고, 조언과 위원은 방식이 `Reads`이고 `helpers`가 거짓이어야 한다.
- `Session { id, title, changed }`: claude CLI로 나눈 세션이다. `id`는 영숫자와 `-_`이고 `-`로 시작하지 않는다(`is_session`). 목록은 50개까지다. `Agent`의 `away`는 그 세션이 Ghostty에서 이어 열려 있는지이고 거짓이면 쓰지 않는다.
- `Organized { id, vault, path, form, agent, sources, created, kept }`: 데몬이 기억하는 정리 노트다. `path`는 저장할 때의 경로, `sources`는 원본 노트의 이름, `kept`는 확정한 본문의 SHA-256(소문자 16진 64자)이고 확정하지 않았으면 없다. `overview`의 `organized`는 이 목록이나 원장의 기록이 바뀔 때마다 느는 수이고 0이면 쓰지 않는다. 창은 이것이 바뀌면 둘을 다시 받는다. 목록은 5,000개, 원본은 200개까지다.
- `Scripts { space, digest, trusted, all }`의 `Script { part, name, program, command, watch }`는 `kestrel.json`의 명령 하나다. `Part`는 `Setup`·`Archive`·`Server`, `Watch { variable, port, health, restart }`는 서버를 돌보는 규칙이다. 터미널의 `Service { part, name, port, healthy, restarts }`는 그 지금 상태다.
- `Ledger { proposals, judged }`: 요구 원장의 기록이다. `Proposal { id, vault, path, item, verdict, evidence, agent, title, at }`는 에이전트의 제안, `Judged { vault, path, item, digest }`는 사람이 확정한 줄과 그 SHA-256이다. `Verdict`는 `Pass`·`Fail`·`Blocked`·`Unverified`다. 번호는 40자(`clean_item`), 증거는 한 줄 500자(`clean_evidence`), 제안은 500개, 확정은 10,000개까지다.
- `Timeline { first, moments }`: `first`는 첫 기록의 번호다. 번호는 에이전트마다 0부터 하나씩 는다. 기록을 보내는 쪽은 한 줄이 `MAX_REPLY` 안에 들도록 나눠 보낸다.
- `Refusal`: `Denied`(1)·`Missing`(2)·`Taken(Id)`(3)·`Unusable`(4)·`Full`(5)·`Unsaved`(6)·`Stranger`(7)·`Absent`(8, Ghostty 없음)·`Barred`(9, 자동화 거절)·`Disabled`(10, 제어 꺼짐)·`Unopened`(11, 열기 실패)·`Exists`(12, 같은 이름의 브랜치나 폴더)·`Unversioned`(13, git 저장소의 맨 위가 아님)·`Unsafe`(14, 위험한 저장소 설정)·`Offline`(15)·`Unseen`(16, 없거나 권한 없음)·`Gitless`(17, git 없음)·`Failed`(18, 그 밖의 git 실패)·`Uninstalled`(19, 에이전트 프로그램 없음)·`Busy`(20, 다른 판의 데몬이 에이전트를 돌리는 중)·`Unstarted`(21, 띄우지 못함)·`Armed`(22, 작업 폴더에 도구가 묻지 않고 실행하는 파일이 있음)·`Unguarded`(23, 도구가 묻지 않게 설정됨)·`Spent`(24, 토큰 상한에 닿음)·`Working`(25, 에이전트가 일하는 중)·`Away`(26, Ghostty에서 이어 열려 있음)·`Untrusted`(27, 신뢰하지 않았거나 바뀐 스크립트)·`Unknown`(−32601)·`Invalid`(−32602). 괄호 안은 JSON-RPC 오류 번호이고, 글은 고정된 영어 문장이다. `Taken`만 `data`에 이미 있는 번호를 담는다. 모르는 번호는 `Invalid`로 읽는다.
- `request`·`answer`·`notice`가 줄을 만들고 `read_request`·`read_incoming`이 읽는다. 만든 것을 읽으면 같다. 모르는 멤버는 무시하고, 빠졌거나 형이 다르거나 한도를 넘는 멤버는 `Invalid`다.
- 한도: 이름은 앞뒤 공백을 뺀 1~100자다. 경로는 1~1,024바이트의 절대 경로다. 브랜치 이름은 1~255바이트이고 목록은 500개까지다. 명령은 앞뒤 공백을 뺀 1~1,000바이트다. 넷 모두 제어 문자·줄 구분자·방향 제어 문자가 없어야 한다. 프로젝트는 200개, 작업 공간은 프로젝트마다 1~200개, 모두 합쳐 1,000개다. 터미널은 모두 200개다. 모델 번호는 1~100바이트의 영숫자와 `-_.:/[]`이고 `-`로 시작하지 않으며, 목록은 도구마다 64개다. 에이전트는 200개, 답을 기다리는 요청은 모두 합쳐 12개다. 지시는 앞뒤 공백을 뺀 1~24 KiB이고 줄바꿈과 탭을 쓸 수 있다. 기록의 글은 64 KiB, `Called`의 `what`과 `Changed`의 `path`는 8 KiB까지다. `Ask`의 `what`과 `detail`은 합쳐 32 KiB(`MAX_ASKED`)까지다. 한 번에 보내는 기록은 400개까지다.

## 완료 조건

1. 모든 요청·결과·알림·거절의 왕복이 같다. 요청 이름은 겹치지 않는다.
2. 멤버가 빠짐, 형이 다름, 한도 초과, 모르는 이름과 번호를 거부하고 모르는 멤버는 무시한다.
3. `Tools` 접속을 빼면 `Tool`은 `hello`와 `status`만 할 수 있다. `agent.sign_in`·`agent.settle`·`agent.cap`·`agent.manner`·`agent.notes`·`agent.delete`·`profile.keep`·`profile.forget`·`journal.set`·`agent.helpers`·`agent.recipe`·`agent.reopen`·`session.list`·`session.adopt`·`organized.list`·`organized.keep`·`organized.place`·`ledger.list`·`ledger.judge`·`ledger.dismiss`·`script.list`·`script.trust`·`script.run`과 승인 없는 명령이나 노트를 지정하거나 붙인 `agent.run`·`agent.say`는 `App`만 할 수 있다.
4. 퍼즈 대상: 임의의 줄을 요청과 결과로 풀어도 패닉이 없고, 풀린 것은 다시 만들었다 풀어도 같다.
