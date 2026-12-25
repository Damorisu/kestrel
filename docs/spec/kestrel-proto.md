# kestrel-proto 명세 (M5)

- 데몬과 창·명령줄이 주고받는 말의 형이다. json의 `rpc`(Strict)와 `jsonl`을 쓰고, 소켓과 파일은 모른다. 모든 값은 받는 쪽에서 형으로 바꾼 뒤에만 쓴다.

## 틀

- 한 줄이 메시지 하나다. 요청은 64 KiB(`MAX_REQUEST`), 데몬이 보내는 줄은 4 MiB(`MAX_REPLY`)까지이고 깊이는 16이다. 넘거나 틀린 줄을 보낸 연결은 끊는다.
- 첫 메시지는 `hello`다. 판 번호는 주고받지 않는다. 데몬이 같은 판의 프로그램인지를 코드 해시로 확인하기 때문이다(`daemon.md` 역할 판정).
- 데몬이 먼저 보내는 것은 알림뿐이다. `overview`는 목록이 바뀔 때마다 전체를 보내고, `stopping`은 데몬이 스스로 끝나기 직전에 한 번 보낸다.

## 형

- `Mode`: `Window`·`Command`. 접속한 쪽이 자기를 무엇으로 띄웠는지다.
- `Role`: `App`·`Client`·`Tool`. `name(&self)`은 각각 `app`·`client`·`tool`을 돌려준다. 데몬이 정한다. 판정은 `daemon.md`에 있다.
- `Call`: 요청이다. `method(&self)`가 이름을, `allows(&self, Role) -> bool`이 역할마다의 허용을 정한다.

| 요청 | 이름 | 인자 | 결과 | 허용 |
|---|---|---|---|---|
| `Hello` | `hello` | mode | `Welcome(Role)` | 모두 |
| `Status` | `status` | – | `Status { pid, started, windows, projects }` | 모두 |
| `Stop` | `stop` | – | 없음 | App·Client |
| `Watch` | `watch` | – | `Overview { projects, terminals }`, 그 뒤로 알림 | App·Client |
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
| `Begin` | `terminal.begin` | id | path, command(있을 때만 원문) | App·Client |
| `Finish` | `terminal.finish` | id, code(0~255) | 없음 | App·Client |

- `watch`의 답과 `overview`의 `terminals`는 터미널 목록이다. 각 항목은 id·space·number·opened와, 있으면 command(가린 글)·began·ended·code를 담는다. 닫혔으면 closed가 참이다. 시각은 유닉스 밀리초다. id가 겹치면 목록을 받지 않는다.
- `Project { id, name, spaces: Vec<Space> }`, `Space { id, name, path, branch: Option<String>, missing: bool, archived: bool }`. 번호는 base의 `Id`다. `branch`가 없거나 `missing`·`archived`가 거짓이면 그 멤버를 쓰지 않는다. 번호가 겹치거나 작업 공간이 없는 프로젝트가 있으면 목록 전체를 받지 않는다.
- `Source`: `New(String)`·`Branch(String)`·`Pull(u32)`. 작업 공간을 무엇에서 만드는지다. PR 번호는 1부터다.
- `clean_branch(&str) -> Option<&str>`는 앞뒤 공백을 빼고 git이 받는 브랜치 이름만 돌려준다. `-`로 시작하는 이름과 `HEAD`는 받지 않는다. `clean_repository(&str) -> Option<String>`은 `owner/repo`, `https://github.com/…`, `git@github.com:…`만 받아 `.git`으로 끝나는 주소 하나로 맞춘다. 읽을 때는 이미 맞춰진 이름과 주소만 받는다. `repository_name`은 주소의 저장소 이름이다.
- `Refusal`: `Denied`(1)·`Missing`(2)·`Taken(Id)`(3)·`Unusable`(4)·`Full`(5)·`Unsaved`(6)·`Stranger`(7)·`Absent`(8, Ghostty 없음)·`Barred`(9, 자동화 거절)·`Disabled`(10, 제어 꺼짐)·`Unopened`(11, 열기 실패)·`Exists`(12, 같은 이름의 브랜치나 폴더)·`Unversioned`(13, git 저장소의 맨 위가 아님)·`Unsafe`(14, 위험한 저장소 설정)·`Offline`(15)·`Unseen`(16, 없거나 권한 없음)·`Gitless`(17, git 없음)·`Failed`(18, 그 밖의 git 실패)·`Unknown`(−32601)·`Invalid`(−32602). 괄호 안은 JSON-RPC 오류 번호이고, 글은 고정된 영어 문장이다. `Taken`만 `data`에 이미 있는 번호를 담는다. 모르는 번호는 `Invalid`로 읽는다.
- `request`·`answer`·`notice`가 줄을 만들고 `read_request`·`read_incoming`이 읽는다. 만든 것을 읽으면 같다. 모르는 멤버는 무시하고, 빠졌거나 형이 다르거나 한도를 넘는 멤버는 `Invalid`다.
- 한도: 이름은 앞뒤 공백을 뺀 1~100자다. 경로는 1~1,024바이트의 절대 경로다. 브랜치 이름은 1~255바이트이고 목록은 500개까지다. 명령은 앞뒤 공백을 뺀 1~1,000바이트다. 넷 모두 제어 문자·줄 구분자·방향 제어 문자가 없어야 한다. 프로젝트는 200개, 작업 공간은 프로젝트마다 1~200개, 모두 합쳐 1,000개다. 터미널은 모두 200개다.

## 완료 조건

1. 모든 요청·결과·알림·거절의 왕복이 같다. 요청 이름은 겹치지 않는다.
2. 멤버가 빠짐, 형이 다름, 한도 초과, 모르는 이름과 번호를 거부하고 모르는 멤버는 무시한다.
3. `Tool`은 `hello`와 `status`만 할 수 있다.
4. 퍼즈 대상: 임의의 줄을 요청과 결과로 풀어도 패닉이 없고, 풀린 것은 다시 만들었다 풀어도 같다.
