# Kestrel 에이전트 공급자 연동 명세

- 확인 날짜: 2026-12-16 · 기준 버전(`<도구> --version (2026-12-16)`): `claude 2.1.348`, `codex 0.177.4`, `agy 1.5.32`
- 공통 구현 전제: 세 공급자 모두 stdio UTF-8 줄 단위 JSON(NDJSON)으로 제어 가능하며, Kestrel 노트 검색용 MCP 서버도 stdio NDJSON JSON-RPC 2.0으로 구현 가능해 Rust 표준 라이브러리(`std::process`, `std::io`, `std::thread`) + 내부 JSON/JSON-RPC crate만으로 외부 crate 없이 연동 가능하다.

## 1. Claude Code (`2.1.348`)

1. **실행 명령·플래그**: 멀티턴 권장 `claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages --permission-prompt-tool stdio` ([claude-help], [c-headless], [c-cli], [c-sdk-stream]). `--verbose`는 `--print` + `--output-format stream-json`에서 필요([c-headless]). 단발성은 `claude -p "<prompt>" --output-format stream-json --verbose`, 보조 옵션으로 `--replay-user-messages`, `--forward-subagent-text`, `--include-hook-events` 지원([claude-help]).
2. **메시지 틀·핸드셰이크**: 헤더 없는 줄 단위 JSON(NDJSON, 자체 `type` 판별자; JSON-RPC 2.0 아님)([c-sdk-stream]). 제어 프로토콜 사용 시 클라이언트가 첫 줄에 `{"type":"control_request","request_id":"...","request":{"subtype":"initialize",...}}`를 보내고 `control_response`를 받으며(첫 줄이 아니면 `initialize_not_first` 오류 가능; [c-sdk-stream]), 이어 stdout으로 `{"type":"system","subtype":"init",...}`가 발행된다([c-headless]).
3. **타임라인 이벤트·필드** ([c-headless], [c-sdk-ts], [claude-help]):
   - **세션 ID**: `system/init`의 `session_id`(`model`, `tools`, `mcp_servers`, `permissionMode`, `cwd`).
   - **응답 글**: `--include-partial-messages` 시 `type:"stream_event"`의 `event.type:"content_block_delta"`, `event.delta.type:"text_delta"`→`event.delta.text`; 확정 블록은 `type:"assistant"`의 `message.content[]`(`type:"text"`→`text`).
   - **추론 요약**: `stream_event`의 `event.delta.type:"thinking_delta"`→`event.delta.thinking` 및 `assistant.message.content[]`(`type:"thinking"`→`thinking`).
   - **도구 호출 시작·끝**: 시작 `assistant.message.content[]`(`type:"tool_use"`→`id`,`name`,`input`; 부분 스트림은 `input_json_delta.partial_json`), 끝 `type:"user"`의 `message.content[]`(`type:"tool_result"`→`tool_use_id`,`content`,`is_error`). 서브에이전트 중첩은 `parent_tool_use_id`([claude-help]).
   - **명령 실행 출력**: `type:"user"`의 `tool_result.content` 및 `tool_use_result`(`stdout`,`stderr` 등; `Bash` 실시간 부분 출력 스트리밍 여부는 확인 불가·실행 금지).
   - **파일 변경(diff)**: `Edit`/`Write` 결과 `user.tool_use_result.structuredPatch`(추정: 내부 패치 객체 구조는 비공개 계약; `tool_use.input`의 `old_string`/`new_string`과 `tool_result.content`로 보강).
   - **오류**: 도구 실패 `tool_result.is_error:true`, 턴 실패 `type:"result"`의 `is_error:true`·`subtype`(`error_during_execution`, `error_max_turns` 등).
   - **턴 끝·토큰 사용량**: `type:"result"`의 `subtype:"success"|...`, `result`, `duration_ms`, `num_turns`, `total_cost_usd`, `usage`(`input_tokens`, `output_tokens`, `cache_creation_input_tokens`, `cache_read_input_tokens`); 호출별 사용량은 `assistant.message.usage`.
4. **이어서 보내기·중단**: 후속 프롬프트는 stdin에 `{"type":"user","message":{"role":"user","content":"..."}}` 전송([c-sdk-stream]). 중단은 `{"type":"control_request","request_id":"...","request":{"subtype":"interrupt"}}` 전송 후 `control_response` 확인(미응답 시 SIGINT/kill, [c-sdk-stream]).
5. **권한·승인 요청·응답**: `--permission-prompt-tool stdio` + `--permission-prompts host`(기본; `none`이면 자동 거부, [claude-help]) 조합 시 CLI가 stdout으로 `type:"control_request"`, `request_id`, `request:{subtype:"can_use_tool", tool_name, input}`를 보낸다([c-sdk-perm]). 호스트는 stdin으로 `type:"control_response"`, `response:{subtype:"success", request_id, response:{behavior:"allow", updatedInput:{...}}}` 또는 `{behavior:"deny", message:"..."}` 회신([c-sdk-perm]). 대안으로 `--permission-prompt-tool mcp__<server>__<tool>`에 위임 가능([c-headless]).
6. **세션 재개**: `-r, --resume <session_id|name>`(분기는 `--fork-session`), 직전 세션 `-c, --continue`, ID 지정 `--session-id <uuid>`, 비저장 `--no-session-persistence`([claude-help]).
7. **모델·모드·샌드박스**: `--model <alias|id>`, `--fallback-model`, `--effort <low|medium|high|xhigh|max>`, `--permission-mode <acceptEdits|auto|bypassPermissions|manual|dontAsk|plan>`, `--allowedTools`, `--disallowedTools`, `--tools`, `--dangerously-skip-permissions`, `--restricted`(코드 실행·WebFetch 제거, 파일 접근을 작업 디렉터리/`--add-dir`로 제한), `--bare`(OAuth/keychain 미읽음·API 키 전용), `--safe-mode`, `--settings <file-or-json>`([claude-help]). 별도 OS 샌드박스 CLI 플래그는 `--help`에 없음(settings 기반, 확인 불가).
8. **MCP 서버 추가**: `--mcp-config <json-file-or-string>`으로 `{"mcpServers":{"kestrel":{"command":"kestrel","args":["mcp"]}}}`를 세션마다 동적 주입; 기존 사용자 MCP를 배제하려면 `--strict-mcp-config` 병용([claude-help], [c-mcp]).
9. **합성 예시 교환**:
```json
-> {"type":"control_request","request_id":"c1","request":{"subtype":"initialize"}}
<- {"type":"control_response","response":{"subtype":"success","request_id":"c1","response":{}}}
-> {"type":"user","message":{"role":"user","content":"노트 요약"}}
<- {"type":"control_request","request_id":"p1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls"}}}
-> {"type":"control_response","response":{"subtype":"success","request_id":"p1","response":{"behavior":"allow","updatedInput":{"command":"ls"}}}}
<- {"type":"result","subtype":"success","is_error":false,"session_id":"s1","result":"완료","usage":{"input_tokens":120,"output_tokens":30},"total_cost_usd":0.002}
```
10. **실험적 기능·위험·미확인**: `--permission-prompt-tool stdio`와 `control_request` 와이어 포맷은 `claude --help`에 미노출(SDK 내부 프로토콜; `--permission-prompts` 설명에만 간접 언급, [claude-help])이라 버전 변경 위험. `bypassPermissions`와 `--allowedTools` 병용 시 미나열 도구가 허용되는 주의점([c-sdk-perm]). 미확인(실행 금지): `2.1.348`의 `initialize` 생략 허용 여부, `structuredPatch` 세부 키, `Bash` 부분 출력 스트리밍.

## 2. Codex CLI (`0.177.4`)

1. **실행 명령·플래그**: 멀티턴 권장 `codex app-server --stdio`(또는 `--listen stdio://`, 기본값; `unix://PATH`, `ws://IP:PORT`도 지원, [codex-as-help], [o-as]). 단발성 대안 `codex exec --json -C <DIR> --skip-git-repo-check "<prompt>"`(멀티턴·대화형 승인 불가, [codex-exec-help], [o-exec]).
2. **메시지 틀·핸드셰이크**: 헤더 없는 줄 단위 JSON(JSONL/NDJSON) over stdio. JSON-RPC 2.0 구조이나 **와이어에서 `"jsonrpc":"2.0"` 필드를 생략**([codex-rpc], [o-as]). 요청(`id`,`method`,`params`), 응답(`id`,`result`|`error`), 알림(`method`,`params`). 필수 3단계 핸드셰이크: 클라이언트 `initialize`(`clientInfo:{name,version}`, `capabilities`) → 서버 응답(`codexHome`,`userAgent`,`platformOs`) → 클라이언트 `initialized` 알림([codex-creq], [codex-cnot]). 이후 `thread/start` → `turn/start`.
3. **타임라인 이벤트·필드** (전부 `codex app-server generate-json-schema → ServerNotification.json` 정적 검증):
   - **스레드·턴 ID**: `thread/started`(`thread.id`), `turn/started`(`threadId`,`turn.id`), 관련 알림의 `threadId`/`turnId`.
   - **응답 글**: `item/agentMessage/delta`(`delta`,`itemId`), 완료 `item/completed`(`item.type:"agentMessage"`, `item.text`).
   - **추론 요약**: `item/reasoning/summaryTextDelta`(`delta`,`summaryIndex`), `item/reasoning/textDelta`(`delta`,`contentIndex`), 완료 `item/completed`(`item.type:"reasoning"`, `item.summary`, `item.content`).
   - **도구 호출 시작·끝**: `item/started`, `item/completed`(`item.type`: `commandExecution`, `fileChange`, `mcpToolCall`[`server`,`tool`,`arguments`,`result`,`error`,`status`], `dynamicToolCall`, `webSearch`, `collabAgentToolCall`), MCP 진행 `item/mcpToolCall/progress`.
   - **명령 실행 출력**: `item/commandExecution/outputDelta`(`delta`,`itemId`), 완료 `commandExecution`(`command`,`cwd`,`exitCode`,`aggregatedOutput`,`durationMs`,`status`).
   - **파일 변경(diff)**: `item/fileChange/outputDelta`(`delta`), `item/fileChange/patchUpdated`(`changes:[{path,kind,diff}]`), `turn/diff/updated`(`diff`), 완료 `fileChange`(`changes`,`status`).
   - **오류**: `error`(`error:{message,codexErrorInfo,additionalDetails}`, `willRetry`) 및 `turn/completed`(`turn.status:"failed"`, `turn.error`).
   - **턴 끝·토큰 사용량**: `turn/completed`(`turn:{id,status:"completed"|"interrupted"|"failed",durationMs,error}`), `thread/tokenUsage/updated`(`tokenUsage:{total,last:{inputTokens,cachedInputTokens,cacheWriteInputTokens,outputTokens,reasoningOutputTokens,totalTokens},modelContextWindow}`). (`exec --json`은 `thread.started`, `item.completed`, `turn.completed.usage`, [o-exec].)
4. **이어서 보내기·중단**: 후속 턴은 같은 `threadId`로 `turn/start`(`threadId`, `input:[{type:"text",text:"..."}]`); 진행 중 개입은 `turn/steer`(`threadId`, `expectedTurnId`, `input`). 중단은 `turn/interrupt`(`threadId`, `turnId`)([codex-creq]).
5. **권한·승인 요청·응답** ([codex-sreq], `codex app-server generate-json-schema 출력*Approval*.json`): 서버→클라이언트 요청 `item/commandExecution/requestApproval`(`command`,`cwd`,`reason`,`itemId`), `item/fileChange/requestApproval`(`grantRoot`,`reason`,`itemId`), `item/permissions/requestApproval`(`permissions`,`cwd`), `item/tool/requestUserInput`(`questions`), `mcpServer/elicitation/request`(구형 v1: `execCommandApproval`, `applyPatchApproval`). 클라이언트는 동일 `id`로 `result:{decision:"accept"|"acceptForSession"|"decline"|"cancel"}`(명령 승인은 `acceptWithExecpolicyAmendment`/`applyNetworkPolicyAmendment` 가능; `permissions`는 `result:{permissions,scope:"turn"|"session"}`) 회신.
6. **세션 재개**: `app-server`는 `thread/resume`(`threadId`, 선택 `cwd`,`model`,`sandbox`,`approvalPolicy`)·목록 `thread/list`·분기 `thread/fork`([codex-creq]). `exec`는 `codex exec resume [SESSION_ID|--last] --json`(`codex exec resume --help`).
7. **모델·모드·샌드박스**: `thread/start`의 `model`, `cwd`, `approvalPolicy`(`"untrusted"|"on-request"|"never"|{granular:{...}}`), `sandbox`(`"read-only"|"workspace-write"|"danger-full-access"`), `ephemeral`; `turn/start`의 `model`, `effort`, `approvalPolicy`, `sandboxPolicy`(`type:"readOnly"|"workspaceWrite"|"dangerFullAccess"|"externalSandbox"`)([codex-creq]). CLI 플래그는 `-m/--model`, `-s/--sandbox`, `-a/--ask-for-approval <on-request|never>`, `--approve-for-me`, `--dangerously-bypass-approvals-and-sandbox`, `-C/--cd`, `--add-dir`, `-p/--profile`([codex-help], [codex-exec-help]).
8. **MCP 서버 추가**: `~/.codex/config.toml` 또는 신뢰 프로젝트 `.codex/config.toml`의 `[mcp_servers.kestrel]`(`command`,`args`,`required=true`) 선언 또는 `codex mcp add`(`codex mcp --help`, [o-mcp]). 런타임은 기동 시 `-c mcp_servers.kestrel.command=...`(단 `-c`는 Deprecated, [codex-as-help]) 또는 `config/value/write` + `config/mcpServer/reload` RPC([codex-creq]). `thread/start.config` 전달은 스키마상 가능하나 행(hang) 이슈 보고([o-repo]).
9. **합성 예시 교환** (`thread/start`로 `thr_1` 확보 후 턴·승인 포함):
```json
-> {"id":1,"method":"initialize","params":{"clientInfo":{"name":"kestrel","version":"0.1.0"}}}
<- {"id":1,"result":{"userAgent":"codex","codexHome":"/u/.codex","platformFamily":"unix","platformOs":"macos"}}
-> {"method":"initialized"}
-> {"id":2,"method":"turn/start","params":{"threadId":"thr_1","input":[{"type":"text","text":"테스트 실행"}]}}
<- {"id":9,"method":"item/commandExecution/requestApproval","params":{"threadId":"thr_1","turnId":"t1","itemId":"i1","command":"cargo test","startedAtMs":1}}
-> {"id":9,"result":{"decision":"accept"}}
```
10. **실험적 기능·위험·미확인**: `codex app-server`는 `[experimental]` 표기이며 `-c, --config`는 Deprecated([codex-as-help]). `thread/start.config`로 `mcp_servers` 동적 주입 시 턴 정지 보고([o-repo]), `mcp_optional_startup_grace_ms`(기본 1초)로 느린 MCP 도구 누락 위험([o-mcp]). 미확인(실행 금지): `0.177.4`에서 `thread/start.config` MCP 주입 동작 여부, `dynamicToolCall`(`item/tool/call`) 등록 경로.

## 3. `agy` (Antigravity CLI `1.5.32`)

1. **실행 명령·플래그**: 멀티턴·권한 제어 권장 `agy acp --stdio`(기본 `--stdio`; 선택 `--sandbox`, `--agent <name>`, `--add-dir <dir>`, `--process-per-session`, `agy acp --help`, [agy-help], [a-cli]). 대안 `agy --print --input-format stream-json --output-format stream-json`(stdin 줄당 1 NDJSON 메시지로 턴 반복, [agy-help]; 대화형 권한 응답 미확인).
2. **메시지 틀·핸드셰이크**: `agy acp`는 헤더 없는 줄 단위 **JSON-RPC 2.0**(NDJSON, `"jsonrpc":"2.0"` 포함, id는 문자열·정수, 배치 미사용) over stdio([acp-over], `agy acp --help`). 핸드셰이크: 클라이언트 `initialize`(`protocolVersion:1`, `clientCapabilities`, `clientInfo:{name,version}`) → 에이전트 응답(`protocolVersion`, `agentCapabilities`, `authMethods`, `agentInfo`) → `session/new`(`cwd`, `mcpServers:[]`) → `{sessionId, modes?, configOptions?}`(`initialized` 알림 없음, [acp-init]). (`--print` `stream-json` 핸드셰이크는 문서 미공개·확인 불가.)
3. **타임라인 이벤트·필드** (`agy acp`는 ACP 표준 [acp-turn], [acp-tools] 기준; `agy 1.5.32` 실제 발행 세부 필드는 미실행으로 **추정** 병기):
   - **세션 ID**: `session/new` 응답 및 모든 `session/update`의 `sessionId`.
   - **응답 글**: `session/update` 알림의 `params.update.sessionUpdate:"agent_message_chunk"`→`content:{type:"text",text}`.
   - **추론 요약**: `sessionUpdate:"agent_thought_chunk"`→`content:{type:"text",text}`(추정: `agy 1.5.32` 발행 여부 실측 필요).
   - **도구 호출 시작·끝**: `sessionUpdate:"tool_call"`(`toolCallId`,`title`,`kind`,`status`,`rawInput`,`locations`) 및 `sessionUpdate:"tool_call_update"`(`toolCallId`,`status:"pending"|"in_progress"|"completed"|"failed"`,`content`,`rawOutput`).
   - **명령 실행 출력**: `tool_call_update.content[]`(`type:"content"` 텍스트 또는 `type:"terminal"`의 `terminalId`)·`rawOutput`; 클라이언트가 `terminal` capability 제공 시 `terminal/create`·`terminal/output` 역호출([acp-tools]).
   - **파일 변경(diff)**: `tool_call_update.content[]`의 `type:"diff"`(`path`,`oldText`,`newText`)([acp-tools]).
   - **오류**: JSON-RPC `error:{code,message,data}`(예: 세션 없음 `-32002`, [a-cli]) 및 `tool_call_update.status:"failed"`.
   - **턴 끝·토큰 사용량**: `session/prompt` 응답 `result.stopReason`(`"end_turn"|"max_tokens"|"refusal"|"cancelled"`) 및 `result.usage`(`inputTokens`,`outputTokens` 등, 추정), 누적 컨텍스트는 `sessionUpdate:"usage_update"`(`used`,`size`,`cost`, 추정). (`--print --output-format stream-json` 세부 필드 스키마는 공식 문서 확인 불가.)
4. **이어서 보내기·중단**: 후속 프롬프트는 같은 `sessionId`로 `session/prompt`(`sessionId`, `prompt:[{type:"text",text:"..."}]`) 반복([acp-turn]). 중단은 `session/cancel` 알림(`params:{sessionId}`, id 없음) 전송 → 진행 중 `session/prompt`가 `stopReason:"cancelled"` 반환([acp-turn]).
5. **권한·승인 요청·응답**: `agy acp`는 에이전트→클라이언트 요청 `session/request_permission`(`params:{sessionId, toolCall:{toolCallId,...}, options:[{optionId,name,kind:"allow_once"|"allow_always"|"reject_once"|"reject_always"}]}`) 발행([acp-tools], [a-perm]). 클라이언트는 동일 `id`로 `result:{outcome:{outcome:"selected", optionId:"..."}}` 또는 `{outcome:{outcome:"cancelled"}}` 회신. (`--print` 모드의 대화형 승인 프로토콜은 확인 불가; `--dangerously-skip-permissions`·`--settings`로 사전 설정, [agy-help].)
6. **세션 재개**: `agy acp`는 `agentCapabilities.loadSession:true` 시 `session/load`(`sessionId`,`cwd`,`mcpServers`) 호출([acp-sess], [a-cli]). `--print`는 `-r`/`--conversation`/`--resume <id>`, `-c`/`--continue`([agy-help]).
7. **모델·모드·샌드박스**: `agy acp` CLI 플래그는 `--sandbox`(macOS `sandbox-exec`/Linux `nsjail`/Windows `AppContainer`, [a-sand]), `--dangerously-skip-permissions`, `--agent`, `--add-dir`(`agy acp --help`). 런타임 전환은 ACP `session/set_mode`(`sessionId`,`modeId`)·`session/set_config_option`(`sessionId`,`configId`,`value`; 구형 `session/set_model` 대체, [acp-sess]; `agy 1.5.32` 지원 키는 미실행으로 확인 불가). `--print`는 `--model`, `--effort <none|low|medium|high|xhigh|max>`, `--mode <accept-edits|auto|plan>`, `--sandbox`, `--settings <json-or-file>`([agy-help]).
8. **MCP 서버 추가**: 세션별 동적 주입은 `agy acp`의 `session/new`·`session/load` `params.mcpServers` 배열(`[{name,command,args,env:[]}]`)([acp-sess]). 정적 설정은 `~/.gemini/config/mcp_config.json`·`<workspace>/.agents/mcp_config.json`의 `mcpServers` 객체 또는 `agy mcp add [-t stdio|http] <name> <cmd> [args...]`(`agy mcp add --help`, [a-mcp], [a-mcp-local]). (`agy acp --ide-mcp-port`는 `nc` 필요, `agy acp --help`.)
9. **합성 예시 교환**:
```json
-> {"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"clientCapabilities":{},"clientInfo":{"name":"kestrel","version":"0.1.0"}}}
<- {"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}}
-> {"jsonrpc":"2.0","id":2,"method":"session/new","params":{"cwd":"/work","mcpServers":[{"name":"kestrel","command":"kestrel","args":["mcp"],"env":[]}]}}
<- {"jsonrpc":"2.0","id":2,"result":{"sessionId":"sess_1"}}
-> {"jsonrpc":"2.0","id":3,"method":"session/prompt","params":{"sessionId":"sess_1","prompt":[{"type":"text","text":"노트 검색"}]}}
<- {"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"sess_1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"결과"}}}}
```
10. **실험적 기능·위험·미확인**: ACP의 `session/set_config_option`·`usage_update`·`PromptResponse.usage`는 사양 진화 중([acp-over]). `agy acp`에서 `mcpServers` 다수 등록 시 도구 예산 제약 보고, `settings.json` 규칙과 `session/request_permission` 상호작용 주의([a-perm]). 미확인(실행 금지): `agy 1.5.32` `initialize` 응답의 실제 `agentCapabilities`(`loadSession`,`configOptions`,`usage_update`,`agent_thought_chunk`), `--print` `stream-json` 세부 이벤트 스키마.

## 공급자 비교

| 항목 | claude | codex | agy |
|---|---|---|---|
| 권장 실행 명령 | `claude -p --input-format stream-json --output-format stream-json --verbose --permission-prompt-tool stdio` | `codex app-server --stdio` | `agy acp --stdio` |
| 메시지 틀 | NDJSON(자체 `type`, 헤더 없음) | NDJSON(JSON-RPC 2.0 유사, `"jsonrpc"` 생략) | NDJSON(JSON-RPC 2.0, `"jsonrpc":"2.0"`) |
| 시작 핸드셰이크 | `control_request(initialize)` → `system/init` | `initialize` → 응답 → `initialized` → `thread/start` | `initialize` → 응답 → `session/new` |
| 후속 입력 / 중단 | `type:"user"` / `control_request(interrupt)` | `turn/start`·`turn/steer` / `turn/interrupt` | `session/prompt` / `session/cancel` |
| 권한 요청 / 응답 | `control_request(can_use_tool)` / `control_response(allow\|deny)` | 명령·파일 변경 / `result:{decision}`, 권한 / `result:{permissions,scope}` | `session/request_permission` / `result:{outcome}` |
| 세션 재개 | `--resume <id>`, `--continue` | `thread/resume`(`threadId`) | `loadSession:true` 시 `session/load`(`sessionId`) / `--resume` |
| 모델·모드·샌드박스 | `--model`,`--effort`,`--permission-mode`,`--restricted` | RPC `model`,`effort`,`approvalPolicy`,`sandbox` | `--sandbox` + ACP `session/set_mode`·`set_config_option` |
| MCP 동적 추가 | `--mcp-config <json>` (+ `--strict-mcp-config`) | `config.toml` / `-c`(deprecated) / `config/value/write`+`reload` | `session/new` `mcpServers` / `mcp_config.json` |
| Rust std 구현성 | 가능(`Command`+NDJSON+자체 JSON 파서) | 가능(동일 JSON+JSON-RPC 엔진 공유) | 가능(동일 JSON+JSON-RPC 엔진 공유) |

- `[claude-help]` — `claude --help`
- `[codex-help]` — `codex --help`
- `[codex-exec-help]` — `codex exec --help`
- `[codex-as-help]` — `codex app-server --help`
- `[codex-rpc]` — `codex app-server generate-json-schema → JSONRPCMessage.json`
- `[codex-creq]` — `codex app-server generate-json-schema → ClientRequest.json`
- `[codex-cnot]` — `codex app-server generate-json-schema → ClientNotification.json`
- `[codex-sreq]` — `codex app-server generate-json-schema → ServerRequest.json`
- `[agy-help]` — `agy --help`
- `[a-mcp-local]` — `~/.gemini/antigravity-cli/builtin/skills/agy-customizations/docs/mcp_servers.md`

[c-headless]: https://code.claude.com/docs/en/headless
[c-cli]: https://code.claude.com/docs/en/cli-reference
[c-mcp]: https://code.claude.com/docs/en/mcp
[c-sdk-stream]: https://platform.claude.com/docs/en/agent-sdk/streaming-vs-single-mode
[c-sdk-ts]: https://platform.claude.com/docs/en/agent-sdk/typescript
[c-sdk-perm]: https://platform.claude.com/docs/en/agent-sdk/permissions
[o-as]: https://developers.openai.com/codex/app-server
[o-exec]: https://developers.openai.com/codex/noninteractive
[o-mcp]: https://developers.openai.com/codex/mcp
[o-repo]: https://github.com/openai/codex
[a-cli]: https://antigravity.google/docs/cli/reference.md
[a-mcp]: https://antigravity.google/docs/mcp.md
[a-perm]: https://antigravity.google/docs/permissions.md
[a-sand]: https://antigravity.google/docs/sandbox.md
[acp-over]: https://agentclientprotocol.com/protocol/overview
[acp-init]: https://agentclientprotocol.com/protocol/initialization
[acp-sess]: https://agentclientprotocol.com/protocol/session-setup
[acp-turn]: https://agentclientprotocol.com/protocol/prompt-turn
[acp-tools]: https://agentclientprotocol.com/protocol/tool-calls
