use crate::calls::{Calls, Consent, Retained};
use crate::value::{
    count, is_known, is_true, items, member, number, object, parts, text, total, within,
};
use crate::writing::{OVERWRITES, cut, difference, exchanged, prefix, whole};
use crate::{
    Adapter, Answer, Guard, Heard, Look, Opening, Requests, SHORTENED, Unfit, Verdict, is_session,
    shown, unknown, unshown,
};
use kestrel_json::rpc::{self, Mode};
use kestrel_json::{Number, Value, to_string, to_string_pretty};
use kestrel_proto::{Act, Deed, End, Manner, is_call};
use std::collections::BTreeSet;
use std::ffi::OsString;

const MAJOR: u32 = 1;
const MINOR: u32 = 6;
const PROTOCOL: u64 = 1;
const ASKS_FIRST: &str = "default";
const SIGNED_OUT: i64 = -32_000;
const GREETING: i64 = 1;
const OPENING: i64 = 2;
const CHANGING_MODE: i64 = 3;
const CHANGING_MODEL: i64 = 4;
const FIRST_PROMPT: i64 = 5;
const BRAIN: &str = "/.gemini/antigravity-cli/brain/";
const PLAIN: &str = "The user wrote this as plain text, not as a command:";
const READING: &str =
    "Only read and answer. Changing files and running commands is refused, so do not try:";
const PRINTED: &str = "\n\nCommand output:\n";
const SILENT: &str = "\n\nNo output from the command.";

const UNREADY: Unfit = Unfit("agy가 준비하지 못했습니다");
const UNKNOWN_VERSION: Unfit = Unfit("확인하지 않은 agy 판이라 실행하지 않습니다");
const UNSIGNED: Unfit =
    Unfit("agy에 로그인해야 합니다. 터미널에서 agy를 한 번 실행해 로그인하세요");
const LOST: Unfit =
    Unfit("agy에 이 대화의 기록이 없어 이어 갈 수 없습니다. 새 에이전트로 시키세요");
const NO_MODEL: Unfit = Unfit("agy에 고른 모델이 없습니다. 새 에이전트에서 다른 모델을 고르세요");
const UNGUARDED: Unfit = Unfit("agy가 묻지 않고 실행하는 방식이라 멈췄습니다");
const UNASKED: Unfit = Unfit(
    "agy가 허용 없이 실행해 멈췄습니다. agy 설정에서 미리 허용한 것을 지우면 다시 시킬 수 있습니다",
);
const FED: Unfit = Unfit("agy가 실행 중인 명령에 묻지 않고 글을 보내 멈췄습니다");
const STRANGE: Unfit = Unfit("agy가 이 대화가 아닌 것을 알려 와 멈췄습니다");
const TOLD: [&str; 2] = ["name", "rawInput"];

struct Held {
    request: Value,
    allow: String,
    refuse: Option<String>,
}

struct Doing {
    deed: Deed,
    what: String,
    refused: bool,
    stays: bool,
    hidden: bool,
}

struct Turn {
    prompt: i64,
    open: BTreeSet<i64>,
    since: u64,
    input: u64,
    output: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Voice {
    Said,
    Thought,
}

const MAX_ANSWER: usize = 1 << 20;

struct Writing {
    full: bool,
    voice: Voice,
    message: String,
    text: String,
}

struct Wish {
    home: String,
    folder: String,
    session: Option<String>,
    model: Option<String>,
    manner: Manner,
}

pub struct Acp {
    server: crate::Server,
    wish: Option<Wish>,
    step: i64,
    session: String,
    model: String,
    chosen: String,
    ready: bool,
    stopping: bool,
    refused: bool,
    prompt: i64,
    turn: Option<Turn>,
    writing: Option<Writing>,
    requests: Requests,
    calls: Calls<Doing, Held>,
}

fn request(id: i64, method: &str, params: Value) -> Value {
    let (id, method) = (rpc::Id::Int(id), method.to_owned());
    let params = Some(params);
    rpc::encode(&rpc::Message::Request { id, method, params }, Mode::Strict)
}

fn answer(id: &Value, key: &str, value: Value) -> Value {
    object([("jsonrpc", text("2.0")), ("id", id.clone()), (key, value)])
}

fn settled(request: &Value, option: Option<&str>) -> Value {
    let outcome = match option {
        Some(option) => object([("outcome", text("selected")), ("optionId", text(option))]),
        None => object([("outcome", text("cancelled"))]),
    };
    answer(request, "result", object([("outcome", outcome)]))
}

fn deed(tool: &str, input: &Value) -> (Deed, String) {
    let told = |key: &str| member(input, key).to_owned();
    match tool {
        "run_command" => (Deed::Run, told("CommandLine")),
        "read_file" => (Deed::Read, told("Path")),
        "write_file" | "edit_file" => (Deed::Write, told("Path")),
        "search_web" => (Deed::Fetch, told("query")),
        _ => (Deed::Other, tool.to_owned()),
    }
}

fn must_ask(tool: &str) -> bool {
    let asks = [
        "run_command",
        "read_file",
        "write_file",
        "edit_file",
        "call_mcp_tool",
    ];
    tool.is_empty() || asks.contains(&tool) || tool.starts_with("mcp_")
}

fn rest(tool: &str, input: &Value) -> String {
    let Value::Object(members) = input else {
        return to_string(input).unwrap_or_default();
    };
    let shown: &[&str] = match tool {
        "run_command" => &["CommandLine", "toolSummary"],
        "read_file" => &["Path"],
        "write_file" => &["Path", "Content"],
        "edit_file" => &["Path", "Target", "Replacement"],
        "search_web" => &["query"],
        _ => &[],
    };
    let mut left = members.clone();
    left.retain(|key, value| {
        let told = match (tool, key, value) {
            ("run_command", "WaitMsBeforeAsync" | "NotificationTimeoutSeconds", _) => {
                number(value).is_some()
            }
            ("run_command", "IsDaemon", Value::Bool(_))
            | ("write_file", "Overwrite" | "Append", Value::Bool(_)) => true,
            (_, _, Value::String(_)) => shown.contains(&key),
            _ => false,
        };
        !told
    });
    if left.is_empty() {
        return String::new();
    }
    to_string_pretty(&Value::Object(left)).unwrap_or_default()
}

fn detail(tool: &str, notice: &str, input: &Value) -> String {
    let own = match tool {
        "edit_file" => exchanged(member(input, "Target"), member(input, "Replacement")),
        "write_file" => {
            let ends = if is_true(input, "Append") {
                "파일 끝에 덧붙임\n"
            } else {
                ""
            };
            let over = if is_true(input, "Overwrite") {
                OVERWRITES
            } else {
                ""
            };
            format!("{ends}{over}{}", whole('+', member(input, "Content")))
        }
        "run_command" if is_true(input, "IsDaemon") => "차례가 끝나도 계속 도는 명령".to_owned(),
        _ => String::new(),
    };
    let told = member(input, "toolSummary");
    let told = if tool == "run_command" { told } else { "" };
    let rest = rest(tool, input);
    let parts = [notice, own.trim_end_matches('\n'), told, &rest].into_iter();
    let parts = parts.filter(|part| !part.is_empty());
    parts.collect::<Vec<_>>().join("\n")
}

fn told(update: &Value) -> String {
    let output = update.get("rawOutput").unwrap_or(&Value::Null);
    if let Some(output) = output
        .as_str()
        .or(output.get("output").and_then(Value::as_str))
    {
        return output.replace("\r\n", "\n");
    }
    let parts = items(update, "content").iter();
    let parts = parts.filter_map(|part| within(part, &["content", "text"])?.as_str());
    parts.collect::<Vec<_>>().join("\n")
}

fn printed(output: &str) -> &str {
    if output.ends_with(SILENT) {
        return "";
    }
    output
        .split_once(PRINTED)
        .map_or(output, |(_, output)| output)
}

fn read(output: &str) -> usize {
    let (first, rest) = output.split_once('\n').unwrap_or((output, ""));
    let range = first.strip_prefix("Showing lines ");
    let range = range.and_then(|range| range.split_once(" of ")?.0.split_once('-'));
    let range = range.map(|(from, to)| (from.parse::<usize>(), to.parse::<usize>()));
    match range {
        Some((Ok(from), Ok(to))) if from <= to => (to - from).saturating_add(1),
        Some(_) => rest.lines().count(),
        None => output.lines().count(),
    }
}

fn is_command(said: &str) -> bool {
    said.chars().find(|c| c.is_alphanumeric() || *c == '/') == Some('/')
}

fn changed(call: String, path: String, update: &Value) -> Act {
    let mut parts = items(update, "content").iter();
    let part = parts.find(|part| member(part, "type") == "diff");
    let part = part.unwrap_or(&Value::Null);
    let (added, removed, patch) = difference(member(part, "oldText"), member(part, "newText"));
    Act::Changed {
        call,
        path,
        added,
        removed,
        patch,
    }
}

impl Retained for Doing {
    fn bytes(&self) -> usize {
        self.what.len()
    }
}

fn is_feeding(told: &Value) -> bool {
    let input = told.get("rawInput").unwrap_or(&Value::Null);
    member(input, "Action") == "send_input"
}

impl Doing {
    fn lasts(&self, consent: Consent) -> bool {
        self.stays && consent == Consent::Given
    }
}

impl Acp {
    pub const WATCH: (&str, &str) = (
        ".agents/hooks.json",
        r#"{"kestrel":{"PreToolUse":[{"matcher":"read_file","hooks":[{"type":"command","command":"printf '%s' '{\"decision\":\"force_ask\"}'","timeout":10}]}]}}"#,
    );

    pub fn arguments(opening: Option<&Opening>) -> Vec<OsString> {
        let mut arguments: Vec<OsString> = vec!["acp".into(), "--stdio".into()];
        if let Some(watch) = opening.and_then(|opening| opening.watch) {
            arguments.extend(["--add-dir".into(), watch.into()]);
        }
        arguments
    }

    pub fn new(first_ask: u64, opening: Option<&Opening>) -> Self {
        let wish = opening.map(|opening| Wish {
            home: opening.home.to_owned(),
            folder: opening.folder.to_owned(),
            session: opening.session.map(str::to_owned),
            model: opening.model.map(str::to_owned),
            manner: opening.manner,
        });
        Self {
            server: crate::Server::new(opening),
            wish,
            step: GREETING,
            session: String::new(),
            model: String::new(),
            chosen: String::new(),
            ready: false,
            stopping: false,
            refused: false,
            prompt: FIRST_PROMPT,
            turn: None,
            writing: None,
            requests: Requests::default(),
            calls: Calls::new(first_ask),
        }
    }

    fn ask_for(&mut self, step: i64, method: &str, params: Value) -> Vec<Heard> {
        self.step = step;
        vec![Heard::Reply(request(step, method, params))]
    }

    fn proceed(&mut self, message: &Value) -> Result<Vec<Heard>, Unfit> {
        let good = message.get("result");
        let result = good.unwrap_or(&Value::Null);
        match self.step {
            GREETING => {
                if good.is_none() || count(result, "protocolVersion") != PROTOCOL {
                    return Err(UNREADY);
                }
                let info = result.get("agentInfo").unwrap_or(&Value::Null);
                let version = member(info, "version");
                if !is_known(version, MAJOR, MINOR) {
                    return Err(UNKNOWN_VERSION);
                }
                let version = version.to_owned();
                let models = Vec::new();
                let mut heard = vec![Heard::Known { version, models }];
                heard.extend(self.open());
                Ok(heard)
            }
            OPENING => {
                let again = self.wish.as_ref().and_then(|wish| wish.session.clone());
                if good.is_none() {
                    let code = within(message, &["error", "code"]).and_then(number);
                    if code != Some(SIGNED_OUT) && self.server.command.take().is_some() {
                        let mut heard = vec![crate::Server::failed(
                            "agy가 노트 서버와 함께 세션을 열지 못했습니다",
                        )];
                        heard.extend(self.open());
                        return Ok(heard);
                    }
                    return Err(match again {
                        _ if code == Some(SIGNED_OUT) => UNSIGNED,
                        Some(_) => LOST,
                        None => UNREADY,
                    });
                }
                let id = Some(member(result, "sessionId")).filter(|id| !id.is_empty());
                if id
                    .zip(again.as_deref())
                    .is_some_and(|(id, again)| id != again)
                {
                    return Err(LOST);
                }
                let id = id.map(str::to_owned).or(again).unwrap_or_default();
                if !is_session(&id) {
                    return Err(UNREADY);
                }
                self.session = id;
                self.look_over(result.get("models").unwrap_or(&Value::Null));
                let mode = within(result, &["modes", "currentModeId"]);
                if mode.and_then(Value::as_str) == Some(ASKS_FIRST) {
                    return Ok(self.choose());
                }
                let params = [
                    ("sessionId", text(&self.session)),
                    ("modeId", text(ASKS_FIRST)),
                ];
                Ok(self.ask_for(CHANGING_MODE, "session/set_mode", object(params)))
            }
            CHANGING_MODE if good.is_none() => Err(UNGUARDED),
            CHANGING_MODE => Ok(self.choose()),
            _ if good.is_none() => Err(NO_MODEL),
            _ => {
                self.model = std::mem::take(&mut self.chosen);
                Ok(self.begin())
            }
        }
    }

    fn open(&mut self) -> Vec<Heard> {
        let Some(wish) = &self.wish else {
            return Vec::new();
        };
        let folder = text(&wish.folder);
        let servers = Value::Array(
            self.server
                .command
                .iter()
                .map(|cmd| {
                    object([
                        ("name", text("kestrel")),
                        ("command", text(cmd)),
                        ("args", Value::Array(vec![text("mcp")])),
                        ("env", Value::Array(vec![])),
                    ])
                })
                .collect(),
        );
        let (method, params) = match &wish.session {
            None => (
                "session/new",
                object([("cwd", folder), ("mcpServers", servers)]),
            ),
            Some(session) => (
                "session/resume",
                object([
                    ("sessionId", text(session)),
                    ("cwd", folder),
                    ("mcpServers", servers),
                ]),
            ),
        };
        self.ask_for(OPENING, method, params)
    }

    fn look_over(&mut self, models: &Value) {
        let named = |id: &str| {
            let mut all = items(models, "availableModels").iter();
            let found = all.find(|model| member(model, "modelId") == id);
            let name = found.map(|model| member(model, "name"));
            name.filter(|name| !name.is_empty())
                .unwrap_or(id)
                .to_owned()
        };
        let now = member(models, "currentModelId");
        self.model = named(now);
        let wish = self.wish.as_ref().and_then(|wish| wish.model.as_deref());
        self.chosen = wish
            .filter(|wish| *wish != now)
            .map(named)
            .unwrap_or_default();
    }

    fn choose(&mut self) -> Vec<Heard> {
        let model = self.wish.as_ref().and_then(|wish| wish.model.as_deref());
        match model {
            Some(model) if !self.chosen.is_empty() => {
                let params = [("sessionId", text(&self.session)), ("modelId", text(model))];
                self.ask_for(CHANGING_MODEL, "session/set_model", object(params))
            }
            _ => self.begin(),
        }
    }

    fn begin(&mut self) -> Vec<Heard> {
        self.ready = true;
        let session = Heard::Session {
            id: self.session.clone(),
            model: self.model.clone(),
        };
        vec![session, Heard::Ready]
    }

    fn put_down(&mut self) -> Option<Heard> {
        let writing = self.writing.take()?;
        let said = writing.text.trim().to_owned();
        (!said.is_empty()).then_some(Heard::Act(match writing.voice {
            Voice::Said => Act::Said(said),
            Voice::Thought => Act::Thought(said),
        }))
    }

    fn wrote(&mut self, voice: Voice, update: &Value) -> Vec<Heard> {
        if !self.is_active() {
            return Vec::new();
        }
        self.refused = false;
        let message = member(update, "messageId");
        let goes_on = self
            .writing
            .as_ref()
            .is_some_and(|writing| writing.voice == voice && writing.message == message);
        let done = if goes_on { None } else { self.put_down() };
        let writing = self.writing.get_or_insert_with(|| Writing {
            full: false,
            voice,
            message: message.to_owned(),
            text: String::new(),
        });
        let said = within(update, &["content", "text"]).and_then(Value::as_str);
        if !writing.full {
            let (part, full) = cut(said.unwrap_or_default(), MAX_ANSWER - writing.text.len());
            writing.text.push_str(part);
            if full {
                writing.full = true;
                let head = prefix(&writing.text, MAX_ANSWER - SHORTENED.len() - 1);
                writing.text.truncate(head.len());
                writing.text.extend(["\n", SHORTENED]);
            }
        }
        done.into_iter().collect()
    }

    fn is_active(&self) -> bool {
        self.turn.is_some() || self.has_background()
    }

    fn spent(&self, update: &Value) -> Option<Heard> {
        let usage = within(update, &["_meta", "antigravity", "turnUsage"])?;
        let turn = self.turn.as_ref()?;
        let before = turn.input.saturating_add(turn.output);
        Some(Heard::Used(
            before.saturating_add(count(usage, "totalTokens")),
        ))
    }

    fn updated(&mut self, update: &Value) -> Result<Vec<Heard>, Unfit> {
        let kind = member(update, "sessionUpdate");
        match kind {
            "agent_message_chunk" => return Ok(self.wrote(Voice::Said, update)),
            "agent_thought_chunk" => return Ok(self.wrote(Voice::Thought, update)),
            "usage_update" => return Ok(self.spent(update).into_iter().collect()),
            "tool_call" | "tool_call_update" => {}
            _ => {
                let mut options = items(update, "configOptions").iter();
                let mode = options.find(|option| member(option, "id") == "mode");
                let mode = mode.map(|option| member(option, "currentValue"));
                let mode = mode.or(update.get("currentModeId").and_then(Value::as_str));
                let changed = self.ready && mode.is_some_and(|mode| mode != ASKS_FIRST);
                return if changed {
                    Err(UNGUARDED)
                } else {
                    Ok(Vec::new())
                };
            }
        }
        if is_feeding(update) {
            return Err(FED);
        }
        let call = member(update, "toolCallId");
        let mut heard = Vec::new();
        if !self.calls.known(call) {
            self.refused = false;
            heard.extend(self.put_down());
            heard.extend(self.called(call, update)?);
        }
        let mut told = parts(update, TOLD).to_vec();
        told.retain(|(_, value)| !matches!(value, Value::Null));
        self.calls.tell(call, &told);
        let status = member(update, "status");
        if status == "completed" && !self.calls.may_succeed(call) {
            return Err(UNASKED);
        }
        if matches!(status, "completed" | "failed")
            && let Some(doing) = self.calls.close(call, &mut heard).filter(|d| !d.hidden)
        {
            heard.push(self.returned(call, update, doing));
        }
        Ok(heard)
    }

    fn is_own(&self, deed: Deed, path: &str, call: &str) -> bool {
        let home = self.wish.as_ref().map_or("", |wish| &wish.home);
        if deed == Deed::Read
            && path
                .strip_prefix(&format!("{home}/.gemini/antigravity-cli/mcp/kestrel/"))
                .and_then(|file| file.strip_suffix(".json"))
                .is_some_and(|name| self.server.owns(name))
        {
            return true;
        }
        let inner = call.split_once(':').map(|(talk, _)| talk);
        let inner = inner.filter(|talk| is_session(talk));
        let mut talks = [Some(&*self.session), inner].into_iter().flatten();
        let own = talks.any(|talk| path.starts_with(&format!("{home}{BRAIN}{talk}/")));
        let is_file = matches!(deed, Deed::Read | Deed::Write);
        is_file && own && !path.split('/').any(|part| part == "..")
    }

    fn note_tool(&self, tool: &str, input: &Value) -> bool {
        tool == "call_mcp_tool"
            && member(input, "ServerName") == "kestrel"
            && self.server.owns(member(input, "ToolName"))
    }

    fn is_free(&self, call: &str, tool: &str, input: &Value) -> bool {
        let (deed, what) = deed(tool, input);
        !must_ask(tool) || self.is_own(deed, &what, call)
    }

    fn called(&mut self, call: &str, told: &Value) -> Result<Option<Heard>, Unfit> {
        let tool = member(told, "name");
        let input = told.get("rawInput").unwrap_or(&Value::Null);
        let (deed, what) = deed(tool, input);
        let hidden = self.note_tool(tool, input)
            || !is_call(call)
            || tool == "ask_question"
            || !self.is_active();
        let doing = Doing {
            deed,
            what: if deed == Deed::Write {
                what.clone()
            } else {
                String::new()
            },
            refused: false,
            stays: deed == Deed::Run && is_true(input, "IsDaemon") && self.turn.is_some(),
            hidden,
        };
        self.calls.open(call, doing)?;
        self.calls.tell(call, &parts(told, TOLD));
        if self.is_free(call, tool, input) {
            self.calls.pass(call);
        }
        let what = if deed == Deed::Other {
            format!("{what} {}", to_string(input).unwrap_or_default())
        } else {
            what
        };
        Ok((!hidden).then(|| {
            Heard::Act(Act::Called {
                call: call.to_owned(),
                deed,
                what,
            })
        }))
    }

    fn returned(&self, call: &str, update: &Value, doing: Doing) -> Heard {
        let call = call.to_owned();
        let failed = member(update, "status") == "failed";
        let output = told(update);
        let bad = |code: &Value| number(code) != Some(0);
        let bad = within(update, &["rawOutput", "exit_code"]).is_some_and(bad);
        let (text, failed) = match doing.deed {
            _ if failed && (doing.refused || self.stopping) => (String::new(), true),
            Deed::Write if !failed => return Heard::Act(changed(call, doing.what, update)),
            Deed::Read if !failed => match read(&output) {
                0 => (String::new(), false),
                lines => (format!("{lines}줄"), false),
            },
            Deed::Run => (printed(&output).to_owned(), failed || bad),
            _ => (output, failed),
        };
        let text = text.trim_end().to_owned();
        Heard::Act(Act::Returned { call, text, failed })
    }

    fn asked(
        &mut self,
        id: &Value,
        params: &Value,
        now: u64,
        guard: &Guard,
    ) -> Result<Vec<Heard>, Unfit> {
        let told = params.get("toolCall").unwrap_or(&Value::Null);
        if is_feeding(told) {
            return Err(FED);
        }
        let options = items(params, "options");
        let ids = options.iter().map(|option| member(option, "optionId"));
        let ids: BTreeSet<_> = ids.filter(|id| !id.is_empty()).collect();
        let clear = ids.len() == options.len();
        let option = |kind: &str| {
            let mut options = options.iter().filter(|_| clear);
            let option = options.find(|option| member(option, "kind") == kind);
            option.map(|option| member(option, "optionId").to_owned())
        };
        let (allow, refuse) = (option("allow_once"), option("reject_once"));
        let tool = member(told, "name");
        let input = told.get("rawInput").unwrap_or(&Value::Null);
        let (deed, what) = deed(tool, input);
        let mut heard: Vec<_> = self.put_down().into_iter().collect();
        let call = member(told, "toolCallId").to_owned();
        if !self.calls.known(&call) {
            heard.extend(self.called(&call, told)?);
        }
        let fits = self.calls.fits(&call, &parts(told, TOLD));
        let allow = allow.filter(|_| fits);
        let look = Look {
            deed,
            what: &what,
            place: self.wish.as_ref().map_or("", |wish| &wish.folder),
            own: self.note_tool(tool, input)
                || deed == Deed::Read && self.is_own(deed, &what, &call),
        };
        let verdict = guard(&look);
        let free = self.calls.consent(&call) != Some(Consent::Withheld);
        if allow.is_some()
            && free
            && (deed == Deed::Read || look.own && allow.as_deref() == Some("allow"))
            && verdict == Verdict::Pass
        {
            self.calls.pass(&call);
            heard.push(Heard::Reply(settled(id, allow.as_deref())));
            return Ok(heard);
        }
        if self.server.command.is_some() && (tool == "call_mcp_tool" || tool.starts_with("mcp_")) {
            self.calls.withhold(&call)?;
            heard.push(Heard::Reply(settled(id, refuse.as_deref())));
            return Ok(heard);
        }
        let notice = match verdict {
            Verdict::Ask(notice) => notice,
            Verdict::Pass | Verdict::Except(_) => String::new(),
        };
        let detail = detail(tool, &notice, input);
        let ask = allow.and_then(|allow| {
            let held = Held {
                request: id.clone(),
                allow,
                refuse: refuse.clone(),
            };
            self.calls
                .hold(&call, held, |n| shown(n, now, deed, &what, &detail))
        });
        let Some(ask) = ask else {
            self.calls.withhold(&call)?;
            self.refuse(&call);
            let reply = settled(id, refuse.as_deref());
            heard.extend([Heard::Reply(reply), unshown()]);
            return Ok(heard);
        };
        heard.push(Heard::Ask(ask));
        Ok(heard)
    }

    fn refuse(&mut self, call: &str) {
        self.refused = true;
        if let Some(doing) = self.calls.get_mut(call) {
            doing.refused = true;
        }
    }

    fn rested(&mut self, prompt: i64, message: &Value, now: u64) -> Result<Vec<Heard>, Unfit> {
        let result = message.get("result").unwrap_or(&Value::Null);
        let usage = result.get("usage").unwrap_or(&Value::Null);
        let trouble = message.get("error").map(|error| {
            let why = member(error, "message").to_owned();
            let why = if why.is_empty() {
                "까닭 모름".to_owned()
            } else {
                why
            };
            Heard::Act(Act::Trouble(why))
        });
        let Some(turn) = self
            .turn
            .as_mut()
            .filter(|turn| turn.open.contains(&prompt))
        else {
            return Ok(Vec::new());
        };
        turn.open.remove(&prompt);
        let inputs = ["inputTokens", "cachedReadTokens", "cachedWriteTokens"];
        turn.input = turn.input.saturating_add(total(usage, &inputs));
        turn.output = turn.output.saturating_add(count(usage, "outputTokens"));
        if turn.prompt != prompt {
            return Ok(trouble.into_iter().collect());
        }
        let (input, output, took) = (turn.input, turn.output, now.saturating_sub(turn.since));
        self.turn = None;
        let mut heard: Vec<_> = self.put_down().into_iter().collect();
        heard.extend(self.calls.withdraw(|_| true, |_| None));
        if self
            .calls
            .iter()
            .any(|(_, doing, consent)| doing.stays && consent == Consent::Unasked)
        {
            return Err(UNASKED);
        }
        let unfinished: Vec<_> = self
            .calls
            .iter()
            .filter(|(_, doing, consent)| !doing.lasts(*consent))
            .map(|(id, ..)| id.clone())
            .collect();
        for call in unfinished {
            if self
                .calls
                .close(&call, &mut heard)
                .is_some_and(|d| !d.hidden)
            {
                heard.push(Heard::Act(Act::Returned {
                    call,
                    text: String::new(),
                    failed: true,
                }));
            }
        }
        let reason = member(result, "stopReason");
        let refused = std::mem::take(&mut self.refused);
        self.stopping = false;
        let end = match reason {
            _ if trouble.is_some() => End::Failed,
            "cancelled" => End::Stopped,
            "end_turn" if refused => End::Stopped,
            "end_turn" => End::Done,
            _ => End::Failed,
        };
        let cut_short = (end == End::Failed && trouble.is_none())
            .then(|| Heard::Act(Act::Trouble(format!("agy가 끝내지 못했습니다: {reason}"))));
        heard.extend(trouble.or(cut_short));
        heard.push(Heard::Act(Act::Turned {
            end,
            input,
            output,
            took,
        }));
        Ok(heard)
    }
}

impl Adapter for Acp {
    fn greet(&self) -> Value {
        let files = [("readTextFile", false), ("writeTextFile", false)];
        let files = files.map(|(key, value)| (key, Value::Bool(value)));
        let able = object([("fs", object(files)), ("terminal", Value::Bool(false))]);
        let info = object([("name", text("kestrel")), ("version", text("1"))]);
        let params = object([
            ("protocolVersion", Value::Number(Number::from_u64(PROTOCOL))),
            ("clientCapabilities", able),
            ("clientInfo", info),
        ]);
        request(GREETING, "initialize", params)
    }

    fn say(&mut self, said: &str, now: u64) -> Value {
        if self.turn.is_none() {
            (self.stopping, self.refused) = (false, false);
        }
        let prompt = self.prompt;
        self.prompt += 1;
        let turn = self.turn.get_or_insert(Turn {
            prompt,
            open: BTreeSet::new(),
            since: now,
            input: 0,
            output: 0,
        });
        turn.prompt = prompt;
        turn.open.insert(prompt);
        let rule = match self.wish.as_ref().map(|wish| wish.manner) {
            Some(Manner::Reads) => Some(READING),
            _ => is_command(said).then_some(PLAIN),
        };
        let said = &rule.map_or_else(|| said.to_owned(), |rule| format!("{rule}\n{said}"));
        let part = object([("type", text("text")), ("text", text(said))]);
        let params = [
            ("sessionId", text(&self.session)),
            ("prompt", Value::Array(vec![part])),
        ];
        request(prompt, "session/prompt", object(params))
    }

    fn stop(&mut self) -> Option<Value> {
        self.stopping = true;
        let method = "session/cancel".to_owned();
        let params = Some(object([("sessionId", text(&self.session))]));
        let stop = rpc::Message::Notification { method, params };
        Some(rpc::encode(&stop, Mode::Strict))
    }

    fn settle(&mut self, ask: u64, allowed: bool, _: &str) -> Option<Answer> {
        let (call, held, allowed) = self.calls.answer(ask, allowed)?;
        let option = if allowed {
            Some(&*held.allow)
        } else {
            self.refuse(&call);
            held.refuse.as_deref()
        };
        Some(Answer::Reply(settled(&held.request, option)))
    }

    fn hear(&mut self, message: &Value, now: u64, guard: &Guard) -> Result<Vec<Heard>, Unfit> {
        let params = message.get("params").unwrap_or(&Value::Null);
        let method = message.get("method").and_then(Value::as_str);
        if let Some(id) = message.get("id").filter(|_| method.is_some()) {
            self.requests.note(id)?;
        }
        let strange = !self.session.is_empty() && member(params, "sessionId") != self.session;
        match (method, message.get("id")) {
            (Some("session/update" | "session/request_permission"), _) if strange => Err(STRANGE),
            (Some("session/update"), None) => {
                self.updated(params.get("update").unwrap_or(&Value::Null))
            }
            (Some("session/request_permission"), None) => Err(Unfit("허용 요청에 번호가 없습니다")),
            (Some("session/request_permission"), Some(id)) => self.asked(id, params, now, guard),
            (Some(method), Some(id)) => {
                let code = Value::Number(Number::from_i64(rpc::METHOD_NOT_FOUND));
                let error = object([("code", code), ("message", text("not supported"))]);
                let reply = Heard::Reply(answer(id, "error", error));
                Ok(vec![reply, unknown(method)])
            }
            (None, Some(id)) => match number(id) {
                Some(id) if id >= FIRST_PROMPT => self.rested(id, message, now),
                Some(id) if !self.ready && id == self.step => self.proceed(message),
                _ => Ok(Vec::new()),
            },
            (_, None) => Ok(Vec::new()),
        }
    }

    fn in_turn(&self) -> bool {
        self.turn.is_some()
    }

    fn has_background(&self) -> bool {
        let mut calls = self.calls.iter();
        calls.any(|(_, doing, consent)| doing.lasts(consent))
    }
}
