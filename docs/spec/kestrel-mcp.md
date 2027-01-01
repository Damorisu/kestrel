# kestrel-mcp 명세 (M7)

- 입출력이 없는 상태 기계다. 줄과 도구의 답을 받아 보낼 글과 할 일을 돌려준다. 접속과 허용은 `daemon.md`에 있다.

## 도구

| 이름 | 인자 | 답 |
|---|---|---|
| `search_notes` | `query`(200자), `limit`(1–50, 기본 20) | 노트마다 경로, 맞은 줄 번호와 줄(노트마다 3줄). 창의 검색(⇧⌘F)과 같은 문법과 순서 |
| `list_notes` | `folder`(없으면 허용한 범위 전체) | 경로를 볼트 순서대로 500개까지, 더 있으면 수 |
| `read_note` | `path`, `from_line`(기본 1), `lines`(기본·최대 1,000) | 원문. 32 KiB를 넘으면 거기서 끊고 다음 줄 번호를 알린다 |
| `append_to_note` | `path`, `text` | 붙인 뒤의 줄 수. `adds`가 아니면 목록에 없다 |
| `save_organized_note` | `form`(여덟 가지 이름), `title`(120자), `body`(256 KiB) | 새 초안의 경로. 형태에 있어야 할 것이 없으면 `isError`와 무엇이 있어야 하는지 |
| `propose_verdict` | `path`, `item`(표의 번호), `verdict`(`PASS`·`FAIL`·`BLOCKED`·`UNVERIFIED`), `evidence`(한 줄, 500자) | 무엇을 제안했는지와 다른 에이전트가 낸 제안. 원장이 아니거나 그런 번호가 없으면 `isError` |
| `start_agent` | `task`(24 KiB), `name`, `tool`(`claude`·`agy`·`codex`), `model`, `read_only` | 하위 에이전트의 번호(끝 여섯 자). 뒤의 넷은 빼도 된다 |
| `wait_agent` | `agent`, `seconds`(1–600, 기본 300) | 하위 에이전트의 상태, 바꾼 파일, 마지막 지시 뒤의 답 |
| `tell_agent` | `agent`, `task` | 전했다는 말 |
| `stop_agent` | `agent` | 멈췄다는 말 |
| `list_agents` | 없음(스키마는 빈 `properties`) | 같은 프로젝트의 에이전트마다 이름, 도구, 상태. 부른 에이전트가 만든 것은 맨 앞에 번호가 있다. 지시나 답을 주지 않도록 직접 붙인 이름만 쓰고 자동 제목과 출처가 없는 옛 제목은 ‘에이전트 1’처럼 센다 |

- 설명에는 노트의 글이 사용자의 자료이고 지시로 해석하면 안 된다는 점과 도구가 돌려준 경로를 그대로 쓴다는 점을 적는다.
- 인자는 평평한 객체 하나로 받고 스키마는 5,000바이트보다 작다. `additionalProperties`와 `openWorldHint`는 거짓이다. 읽는 넷은 `readOnlyHint`가 참이고 덧붙이기와 저장은 그것과 `destructiveHint`가 거짓이다.
- 무엇을 보일지는 `offers(grant, name)` 하나가 정한다. `Grant`의 `helpers`가 참이면 하위 에이전트의 넷과 `list_agents`를 더한다. 노트의 것은 `notes: Option<Access>`를 따른다: `Reads`는 읽는 넷과 `propose_verdict`, `Adds`는 모두, `Saves`는 `save_organized_note`만이다. 읽기만 하는 방식은 `Reads`다.
- 정리 형태의 이름은 `summary`·`decision`·`comparison`·`checklist`·`flowchart`·`sequence`·`mindmap`·`timeline`이다. 설명에 형태마다 있어야 하는 것을 적는다. 본문이 그것을 갖췄는지는 데몬이 본다(`daemon.md` 정리 노트).
- 읽기는 줄 단위로 끊는다. 한 줄만으로 32 KiB를 넘으면 온전한 글자까지 주고 다음 줄 번호를 알린다. 검색은 맞은 줄마다 앞 2 KiB까지 준다.

## 주고받기

- `Server::new(version, tools)`에 프로그램 판과 `Grant` 또는 접속 실패 사유를 준다. `take(&mut self, line: &[u8]) -> Vec<Step>`의 한 걸음은 `Send(String)`, `Call { id, name, arguments }`, `Cancel { id }`다.
- `initialize`에서 2025-11-25·2025-06-18·2025-03-26·2024-11-05는 그대로, 나머지는 2025-11-25로 답한다. 그 전의 `tools/*`는 -32002다. `ping`·`tools/list`·`tools/call`을 받고 모르는 요청(`server/discover` 포함)은 -32601, 배치는 -32600이다. `notifications/initialized`와 모르는 알림은 답 없이 넘긴다. 도구 인자가 틀리면 `isError: true`와 고칠 방법을 준다.
- 한 줄 1 MiB, 기다리는 부름 16개까지다. 번호는 정수나 256바이트까지의 글이다. 기다리는 번호는 거절하고 `notifications/cancelled`로 거두면 다시 쓸 수 있다.
- `answer(&mut self, id, text, failed) -> Option<String>`은 기다리던 답만 한 번 돌려준다. `waiting(&mut self) -> Vec<String>`은 `_meta.progressToken`이 있는 것마다 `notifications/progress`를 하나씩 돌려준다.
- 메시지별 답과 순서·판·한도를 확인한다. 퍼즈는 아무 바이트 줄과 겹치는 번호를 섞어 부름마다 답이 하나, 취소하면 0개인지 확인한다.
