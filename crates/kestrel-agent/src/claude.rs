use crate::calls::{Calls, Retained};
use crate::value::{count, is_known, is_true, items, member, object, text, total, within};
use crate::writing::{OVERWRITES, exchanged, marked, whole};
use crate::{
    Adapter, Answer, Guard, Heard, Look, MAX_CALLS, Opening, Requests, Unfit, Verdict, is_session,
    shown, unknown, unshown,
};
use kestrel_json::{Value, to_string, to_string_pretty};
use kestrel_proto::{
    Access, Act, Deed, End, MAX_MODELS, Manner, Model, clean_name, is_call, is_model,
};
use std::collections::VecDeque;
use std::ffi::OsString;

const FIXED: [&str; 15] = [
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--permission-prompt-tool",
    "stdio",
    "--permission-mode",
    "manual",
    "--setting-sources",
    "",
    "--strict-mcp-config",
    "--no-chrome",
    "--disable-slash-commands",
];
const TOOLS: [&str; 11] = [
    "Bash",
    "Read",
    "Edit",
    "Write",
    "NotebookEdit",
    "Grep",
    "Glob",
    "WebFetch",
    "WebSearch",
    "Task",
    "TaskStop",
];
const READING: [&str; 5] = ["Read", "Grep", "Glob", "WebFetch", "WebSearch"];
const GREETING: &str = "greet";
const BEFORE: &str = "PreToolUse";
const HOOK: &str = "hook";
const ASKS_FIRST: &str = "default";
const MAJOR: u32 = 2;
const MINOR: u32 = 1;
const USUAL: &str = "default";

const UNREADY: Unfit = Unfit("claude가 준비하지 못했습니다");
const UNKNOWN_VERSION: Unfit = Unfit("확인하지 않은 claude 판이라 실행하지 않습니다");
const LOST: Unfit =
    Unfit("claude에 이 대화의 기록이 없어 이어 갈 수 없습니다. 새 에이전트로 시키세요");
const UNGUARDED: Unfit = Unfit("claude가 묻지 않고 실행하는 방식이라 멈췄습니다");
const ARMED: Unfit = Unfit("claude가 쓰는 도구를 확인하지 못해 멈췄습니다");
const REMEMBERING: Unfit = Unfit("claude가 묻지 않고 기억을 남기는 방식이라 멈췄습니다");
const UNCHECKED: Unfit = Unfit("claude가 데몬을 거치지 않고 도구를 써서 멈췄습니다");
const DIVIDED: Unfit = Unfit("claude가 한 호출을 서로 다른 도구로 알려 멈췄습니다");

const INPUTS: [&str; 3] = [
    "input_tokens",
    "cache_creation_input_tokens",
    "cache_read_input_tokens",
];
const SILENT: &str = "(Bash completed with no output)";

struct Held {
    request: String,
    input: Value,
}

struct Doing {
    deed: Deed,
    what: String,
    checked: Option<String>,
    refused: bool,
    told: bool,
}

impl Doing {
    fn new(deed: Deed, what: &str) -> Self {
        Self {
            deed,
            what: if deed == Deed::Write {
                what.to_owned()
            } else {
                String::new()
            },
            checked: None,
            refused: false,
            told: false,
        }
    }
}
impl Retained for Doing {
    fn bytes(&self) -> usize {
        self.what.len() + self.checked.as_ref().map_or(0, String::len)
    }
}
pub struct Claude {
    server: crate::Server,
    tools: &'static [&'static str],
    session: Option<String>,
    copied: bool,
    ready: bool,
    stopping: bool,
    active: bool,
    background: bool,
    requests: Requests,
    calls: Calls<Doing, Held>,
    except: String,
    used: u64,
    counted: VecDeque<String>,
}

fn control(id: &str, request: Value) -> Value {
    object([
        ("type", text("control_request")),
        ("request_id", text(id)),
        ("request", request),
    ])
}

fn respond(id: &str, answer: Value) -> Value {
    let response = object([
        ("subtype", text("success")),
        ("request_id", text(id)),
        ("response", answer),
    ]);
    object([("type", text("control_response")), ("response", response)])
}

fn deny(id: &str, why: &str) -> Value {
    let answer = object([("behavior", text("deny")), ("message", text(why))]);
    respond(id, answer)
}

fn deed(tool: &str, input: &Value) -> (Deed, String) {
    let told = |key: &str| member(input, key).to_owned();
    match tool {
        "Bash" => (Deed::Run, told("command")),
        "Read" => (Deed::Read, told("file_path")),
        "Edit" | "Write" => (Deed::Write, told("file_path")),
        "NotebookEdit" => (Deed::Write, told("notebook_path")),
        "Grep" | "Glob" => {
            let parts = [member(input, "pattern"), member(input, "path")];
            let parts = parts.into_iter().filter(|part| !part.is_empty());
            (Deed::Search, parts.collect::<Vec<_>>().join("  "))
        }
        "WebFetch" => (Deed::Fetch, told("url")),
        "WebSearch" => (Deed::Fetch, told("query")),
        _ => (Deed::Other, tool.to_owned()),
    }
}

fn replaced(edit: &Value) -> String {
    let every = match edit.get("replace_all") {
        None | Some(Value::Bool(false)) => "",
        Some(_) => "같은 곳을 모두 바꿈\n",
    };
    let lines = exchanged(member(edit, "old_string"), member(edit, "new_string"));
    format!("{every}{lines}")
}

fn rest(tool: &str, input: &Value) -> String {
    let Value::Object(members) = input else {
        return to_string(input).unwrap_or_default();
    };
    let shown: &[&str] = match tool {
        "Bash" => &["command", "description"],
        "Read" => &["file_path"],
        "Edit" => &["file_path", "old_string", "new_string"],
        "Write" => &["file_path", "content"],
        "NotebookEdit" => &["notebook_path", "new_source"],
        "WebFetch" => &["url"],
        "WebSearch" => &["query"],
        _ => &[],
    };
    let mut left = members.clone();
    left.retain(|key, value| {
        let told = match (tool, key, value) {
            ("Bash", "run_in_background", Value::Bool(false))
            | ("Edit", "replace_all", Value::Bool(_)) => true,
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

fn joined(own: &str, except: &str) -> String {
    let gap = if own.is_empty() { "" } else { " " };
    format!("{own}{gap}{except}")
}

fn with_glob(input: &Value, glob: &str) -> Value {
    let mut input = input.clone();
    if let Value::Object(members) = &mut input {
        members.remove("glob");
        if !glob.is_empty() {
            members.insert("glob".into(), text(glob));
        }
    }
    input
}

fn hooked(id: &str, key: &str, value: Value) -> Value {
    let told = object([("hookEventName", text(BEFORE)), (key, value)]);
    respond(id, object([("hookSpecificOutput", told)]))
}

fn detail(tool: &str, what: &str, notice: &str, request: &Value, input: &Value) -> String {
    let own = match tool {
        "Edit" => replaced(input),
        "Write" => format!("{OVERWRITES}{}", whole('+', member(input, "content"))),
        "NotebookEdit" => whole('+', member(input, "new_source")),
        _ => String::new(),
    };
    let rest = rest(tool, input);
    let told = member(input, "description");
    let told = if tool == "Bash" { told } else { "" };
    let own_reason = member(request, "decision_reason_type") == HOOK;
    let why = member(request, "decision_reason");
    let why = if own_reason { "" } else { why };
    let place = member(request, "blocked_path");
    let place = if why.contains(place) || what.contains(place) {
        String::new()
    } else {
        format!("경로 {place}")
    };
    let own = own.trim_end_matches('\n');
    let parts = [notice, own, told, why, &place, &rest];
    let parts = parts.into_iter().filter(|part| !part.is_empty());
    parts.collect::<Vec<_>>().join("\n")
}

fn said(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.to_owned();
    }
    let parts = content.as_array().unwrap_or_default().iter();
    let parts = parts.map(|part| member(part, "text"));
    let parts = parts.filter(|part| !part.is_empty());
    parts.collect::<Vec<_>>().join("\n")
}

fn patch(result: &Value) -> (u64, u64, String) {
    let mut patch = String::new();
    for hunk in items(result, "structuredPatch") {
        let [old, old_lines, new, new_lines] =
            ["oldStart", "oldLines", "newStart", "newLines"].map(|key| count(hunk, key));
        patch.push_str(&format!("@@ -{old},{old_lines} +{new},{new_lines} @@\n"));
        for line in items(hunk, "lines").iter().filter_map(Value::as_str) {
            patch.push_str(line);
            patch.push('\n');
        }
    }
    if patch.is_empty() && member(result, "type") == "create" {
        patch = marked('+', member(result, "content"));
    }
    let lines = |mark: char| patch.lines().filter(|line| line.starts_with(mark)).count() as u64;
    let (added, removed) = (lines('+'), lines('-'));
    patch.truncate(patch.trim_end_matches('\n').len());
    (added, removed, patch)
}

fn tools(opening: Option<&Opening>) -> &'static [&'static str] {
    match opening {
        Some(opening) if opening.grant.notes == Some(Access::Saves) => &[],
        Some(opening) if opening.manner == Manner::Reads => &READING,
        _ => &TOOLS,
    }
}

impl Claude {
    pub const ENVIRONMENT: [(&str, &str); 1] = [("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1")];

    pub fn new(first_ask: u64, opening: Option<&Opening>) -> Self {
        let session = opening.and_then(|opening| opening.session);
        Self {
            server: crate::Server::new(opening),
            tools: tools(opening),
            session: session.map(str::to_owned),
            copied: opening.is_some_and(|opening| opening.copied),
            ready: false,
            stopping: false,
            active: false,
            background: false,
            requests: Requests::default(),
            calls: Calls::new(first_ask),
            except: String::new(),
            used: 0,
            counted: VecDeque::new(),
        }
    }

    pub fn arguments(opening: Option<&Opening>) -> Vec<OsString> {
        let mut arguments: Vec<OsString> = FIXED.iter().map(OsString::from).collect();
        arguments.extend(["--tools".into(), tools(opening).join(",").into()]);
        let Some(opening) = opening else {
            return arguments;
        };
        if let Some(path) = opening.tools.and_then(|p| p.to_str()) {
            let config = object([
                ("command", text(path)),
                ("args", Value::Array(vec![text("mcp")])),
                ("alwaysLoad", Value::Bool(true)),
            ]);
            let config = object([("mcpServers", object([("kestrel", config)]))]);
            if let Ok(config) = to_string(&config) {
                arguments.extend(["--mcp-config".into(), config.into()]);
            }
        }
        if let Some(path) = opening.instructions {
            arguments.extend(["--append-system-prompt-file".into(), path.into()]);
        }
        if let Some(model) = opening.model {
            arguments.extend(["--model".into(), model.into()]);
        }
        if let Some(session) = opening.session {
            arguments.extend(["--resume".into(), session.into()]);
            arguments.extend(opening.copied.then(|| "--fork-session".into()));
        }
        arguments
    }

    fn refuse(&mut self, call: &str) {
        if let Some(doing) = self.calls.get_mut(call) {
            doing.refused = true;
        }
    }

    fn greeted(&mut self, message: &Value) -> Result<Vec<Heard>, Unfit> {
        let response = message.get("response").unwrap_or(&Value::Null);
        if self.ready || member(response, "request_id") != GREETING {
            return Ok(Vec::new());
        }
        let answer = response.get("response").unwrap_or(&Value::Null);
        if member(response, "subtype") != "success" {
            return Err(UNREADY);
        }
        if !is_known(member(answer, "claude_code_version"), MAJOR, MINOR) {
            return Err(UNKNOWN_VERSION);
        }
        if member(answer, "current_permission_mode") != ASKS_FIRST {
            return Err(UNGUARDED);
        }
        self.ready = true;
        let models = items(answer, "models").iter().filter_map(|model| {
            let id = Some(member(model, "value")).filter(|id| is_model(id) && *id != USUAL)?;
            let name = clean_name(member(model, "displayName")).unwrap_or(id);
            let (id, name) = (id.to_owned(), name.to_owned());
            Some(Model { id, name })
        });
        let known = Heard::Known {
            version: member(answer, "claude_code_version").to_owned(),
            models: models.take(MAX_MODELS).collect(),
        };
        Ok(vec![known, Heard::Ready])
    }

    fn note_tool(&self, tool: &str) -> bool {
        tool.strip_prefix("mcp__kestrel__")
            .is_some_and(|name| self.server.owns(name))
    }

    fn observe(&mut self, call: &str, tool: &str, deed: Deed, what: &str) -> Result<(), Unfit> {
        if !self.calls.known(call) {
            self.calls.open(call, Doing::new(deed, what))?;
        }
        let same = self.calls.tell(call, &[("name", &text(tool))]);
        same.then_some(()).ok_or(DIVIDED)
    }

    fn checked(&mut self, id: &str, request: &Value, guard: &Guard) -> Result<Vec<Heard>, Unfit> {
        let asked = request.get("input").unwrap_or(&Value::Null);
        let input = asked.get("tool_input").unwrap_or(&Value::Null);
        let tool = member(asked, "tool_name");
        let (deed, what) = match tool {
            "Glob" => (Deed::Other, String::new()),
            "Grep" => (Deed::Search, member(input, "path").to_owned()),
            tool => deed(tool, input),
        };
        let call = member(asked, "tool_use_id");
        self.observe(call, tool, deed, &what)?;
        if !self.calls.fits(call, &[("input", input)]) {
            self.calls.withhold(call)?;
            self.refuse(call);
            let reply = hooked(id, "permissionDecision", text("deny"));
            return Ok(vec![Heard::Reply(reply), unshown()]);
        }
        let look = Look {
            deed,
            what: &what,
            place: member(asked, "cwd"),
            own: self.note_tool(tool),
        };
        let mut notice = String::new();
        if self.server.command.is_none() || !tool.starts_with("mcp__") {
            self.calls.pass(call);
        }
        let answer = match guard(&look) {
            Verdict::Pass => respond(id, object([])),
            Verdict::Ask(why) => {
                notice = why;
                self.calls.withhold(call)?;
                hooked(id, "permissionDecision", text("ask"))
            }
            Verdict::Except(except) => {
                let glob = joined(member(input, "glob"), &except);
                self.except = except;
                let input = with_glob(input, &glob);
                self.calls.bind(call, ("input", &input));
                hooked(id, "updatedInput", input)
            }
        };
        let new = Doing::new(deed, &what);
        self.calls.edit(call, |doing| {
            (doing.what, doing.checked) = (new.what, Some(notice));
        })?;
        Ok(vec![Heard::Reply(answer)])
    }

    fn asked(&mut self, message: &Value, now: u64, guard: &Guard) -> Result<Vec<Heard>, Unfit> {
        let id = member(message, "request_id");
        self.requests.note(&text(id))?;
        let request = message.get("request").unwrap_or(&Value::Null);
        let subtype = member(request, "subtype");
        if subtype == "hook_callback" {
            return self.checked(id, request, guard);
        }
        if subtype != "can_use_tool" {
            let response = object([
                ("subtype", text("error")),
                ("request_id", text(id)),
                ("error", text("not supported")),
            ]);
            let reply = object([("type", text("control_response")), ("response", response)]);
            return Ok(vec![Heard::Reply(reply), unknown(subtype)]);
        }
        let (tool, call) = (member(request, "tool_name"), member(request, "tool_use_id"));
        let input = request.get("input").cloned().unwrap_or(object([]));
        let (deed, what) = deed(tool, &input);
        self.observe(call, tool, deed, &what)?;
        if self.server.command.is_some()
            && (tool.starts_with("mcp__")
                || request.get("mcp_server").is_some_and(|s| *s != Value::Null))
        {
            let own = self.note_tool(tool)
                && within(request, &["mcp_server", "name"]).and_then(Value::as_str)
                    == Some("kestrel");
            if own
                && self.calls.fits(call, &[("input", &input)])
                && self.calls.consent(call) == Some(crate::calls::Consent::Unasked)
                && guard(&Look {
                    deed,
                    what: &what,
                    place: member(request, "cwd"),
                    own,
                }) == Verdict::Pass
            {
                self.calls.pass(call);
                return Ok(vec![Heard::Reply(respond(
                    id,
                    object([("behavior", text("allow")), ("updatedInput", input)]),
                ))]);
            }
            self.calls.withhold(call)?;
            return Ok(vec![Heard::Reply(deny(
                id,
                "Unknown or inactive note tool.",
            ))]);
        }
        let notice = self.calls.get(call).and_then(|doing| doing.checked.clone());
        let fits = notice.is_some() && self.calls.fits(call, &[("input", &input)]);
        let own = member(&input, "glob").strip_suffix(&*self.except);
        let own = own.filter(|_| tool == "Grep" && !self.except.is_empty());
        let told = own.map(|own| with_glob(&input, own.trim_end()));
        let told = told.as_ref().unwrap_or(&input);
        let detail = detail(tool, &what, &notice.unwrap_or_default(), request, told);
        let held = Held {
            request: id.to_owned(),
            input,
        };
        let ask = fits.then(|| {
            self.calls
                .hold(call, held, |n| shown(n, now, deed, &what, &detail))
        });
        let Some(ask) = ask.flatten() else {
            self.calls.withhold(call)?;
            self.refuse(call);
            let why = if !fits {
                "The call has ended or is not what was checked."
            } else if what.is_empty() {
                "The request does not say what it would do."
            } else if self.calls.is_full() {
                "Too many requests are waiting for the user. Try again once they are answered."
            } else {
                "The request is too long to show to the user. Use the file tools for long content."
            };
            return Ok(vec![Heard::Reply(deny(id, why)), unshown()]);
        };
        Ok(vec![Heard::Ask(ask)])
    }

    fn spent(&mut self, told: &Value) -> Option<Heard> {
        let (id, usage) = (member(told, "id"), told.get("usage")?);
        if !is_call(id) || self.counted.iter().any(|counted| counted == id) {
            return None;
        }
        if self.counted.len() >= MAX_CALLS {
            self.counted.pop_front();
        }
        self.counted.push_back(id.to_owned());
        let used = total(usage, &INPUTS).saturating_add(count(usage, "output_tokens"));
        self.used = self.used.saturating_add(used);
        Some(Heard::Used(self.used))
    }

    fn spoke(&mut self, message: &Value, by: &str) -> Result<Vec<Heard>, Unfit> {
        let inner = !by.is_empty();
        let blocks = message.get("message").unwrap_or(&Value::Null);
        let mut heard: Vec<_> = self.spent(blocks).into_iter().collect();
        for block in items(blocks, "content") {
            let written = |key| {
                let written = member(block, key).trim();
                (!written.is_empty()).then(|| written.to_owned())
            };
            let act = match member(block, "type") {
                "text" => written("text").map(Act::Said),
                "thinking" => written("thinking").map(Act::Thought),
                "tool_use" => self.called(block, inner)?,
                _ => None,
            };
            heard.extend(act.filter(|_| !inner).map(Heard::Act));
        }
        Ok(heard)
    }

    fn called(&mut self, block: &Value, inner: bool) -> Result<Option<Act>, Unfit> {
        let (call, tool) = (member(block, "id"), member(block, "name"));
        let input = block.get("input");
        let (deed, what) = deed(tool, input.unwrap_or(&Value::Null));
        self.observe(call, tool, deed, &what)?;
        let Some(input) = input else {
            return Ok(None);
        };
        let fresh = self.calls.get(call).is_some_and(|doing| !doing.told);
        if self.note_tool(tool) {
            self.calls.tell(call, &[("input", input)]);
            return Ok(None);
        }
        if inner || !is_call(call) || !fresh {
            return Ok(None);
        }
        let new = Doing::new(deed, &what);
        self.calls.edit(call, |doing| {
            (doing.deed, doing.told) = (new.deed, true);
            if doing.checked.is_none() {
                doing.what = new.what;
            }
        })?;
        let what = if deed == Deed::Other {
            format!("{what} {}", to_string(input).unwrap_or_default())
        } else {
            what
        };
        Ok(Some(Act::Called {
            call: call.to_owned(),
            deed,
            what,
        }))
    }

    fn returned(&mut self, message: &Value) -> Result<Vec<Heard>, Unfit> {
        let blocks = message.get("message").unwrap_or(&Value::Null);
        let blocks = items(blocks, "content")
            .iter()
            .filter(|b| member(b, "type") == "tool_result");
        let single = blocks.clone().nth(1).is_none();
        let result = message
            .get("tool_use_result")
            .filter(|_| single)
            .unwrap_or(&Value::Null);
        let mut heard = Vec::new();
        for block in blocks {
            let call = member(block, "tool_use_id");
            let failed = is_true(block, "is_error");
            if !failed && !self.calls.may_succeed(call) {
                return Err(UNCHECKED);
            }
            let doing = self.calls.close(call, &mut heard);
            let Some(doing) = doing.filter(|doing| doing.told) else {
                continue;
            };
            let call = call.to_owned();
            let output = said(block.get("content").unwrap_or(&Value::Null));
            heard.push(Heard::Act(match doing.deed {
                _ if failed && (doing.refused || self.stopping) => Act::Returned {
                    call,
                    text: String::new(),
                    failed,
                },
                Deed::Write if !failed => {
                    let (added, removed, patch) = patch(result);
                    Act::Changed {
                        call,
                        path: doing.what,
                        added,
                        removed,
                        patch,
                    }
                }
                Deed::Read if !failed => {
                    let file = within(result, &["file", "content"]).and_then(Value::as_str);
                    let text = match file.unwrap_or(&output).lines().count() {
                        0 => String::new(),
                        lines => format!("{lines}줄"),
                    };
                    Act::Returned { call, text, failed }
                }
                _ if !failed && output == SILENT => Act::Returned {
                    call,
                    text: String::new(),
                    failed,
                },
                _ => Act::Returned {
                    call,
                    text: output.trim_end().to_owned(),
                    failed,
                },
            }));
        }
        Ok(heard)
    }

    fn rested(&mut self, message: &Value) -> Vec<Heard> {
        let usage = message.get("usage").unwrap_or(&Value::Null);
        self.used = 0;
        self.counted.clear();
        let good = member(message, "subtype") == "success" && !is_true(message, "is_error");
        let end = match std::mem::take(&mut self.stopping) {
            _ if good => End::Done,
            true => End::Stopped,
            false => End::Failed,
        };
        let mut heard = Vec::new();
        if end == End::Failed {
            let errors = items(message, "errors").iter().filter_map(Value::as_str);
            let told = [member(message, "result")].into_iter().chain(errors);
            let told: Vec<_> = told.filter(|told| !told.is_empty()).collect();
            let told = if told.is_empty() {
                format!("claude가 끝내지 못했습니다: {}", member(message, "subtype"))
            } else {
                told.join("\n")
            };
            heard.push(Heard::Act(Act::Trouble(told)));
        }
        heard.push(Heard::Act(Act::Turned {
            end,
            input: total(usage, &INPUTS),
            output: count(usage, "output_tokens"),
            took: count(message, "duration_ms"),
        }));
        heard
    }
}

impl Adapter for Claude {
    fn greet(&self) -> Value {
        let ours = Value::Array(vec![text("kestrel")]);
        let hook = Value::Array(vec![object([("hookCallbackIds", ours)])]);
        let hooks = object([(BEFORE, hook)]);
        let request = object([("subtype", text("initialize")), ("hooks", hooks)]);
        control(GREETING, request)
    }

    fn say(&mut self, said: &str, _: u64) -> Value {
        self.active = true;
        let message = object([("role", text("user")), ("content", text(said))]);
        object([("type", text("user")), ("message", message)])
    }

    fn stop(&mut self) -> Option<Value> {
        self.stopping = true;
        let stop = object([("subtype", text("interrupt"))]);
        Some(control("stop", stop))
    }

    fn settle(&mut self, ask: u64, allowed: bool, why: &str) -> Option<Answer> {
        let (call, held, allowed) = self.calls.answer(ask, allowed)?;
        Some(Answer::Reply(if allowed {
            let answer = object([("behavior", text("allow")), ("updatedInput", held.input)]);
            respond(&held.request, answer)
        } else {
            self.refuse(&call);
            deny(&held.request, why)
        }))
    }

    fn hear(&mut self, message: &Value, now: u64, guard: &Guard) -> Result<Vec<Heard>, Unfit> {
        let inner = member(message, "parent_tool_use_id");
        Ok(match member(message, "type") {
            "control_response" => return self.greeted(message),
            "control_request" => return self.asked(message, now, guard),
            "control_cancel_request" => {
                let request = member(message, "request_id");
                self.calls
                    .withdraw(|held| held.request == request, |_| None)
            }
            "system" if member(message, "subtype") == "init" => {
                if member(message, "permissionMode") != ASKS_FIRST {
                    return Err(UNGUARDED);
                }
                let known = |tool: &Value| {
                    let tool = tool.as_str();
                    tool.is_some_and(|tool| self.tools.contains(&tool) || self.note_tool(tool))
                };
                let tools = items(message, "tools");
                if tools.is_empty() || !tools.iter().all(known) {
                    return Err(ARMED);
                }
                let memory = within(message, &["memory_paths", "auto"]);
                if memory.is_some_and(|path| *path != Value::Null) {
                    return Err(REMEMBERING);
                }
                let id = member(message, "session_id");
                if !is_session(id) {
                    return Err(UNREADY);
                }
                let is_same = |known: String| (known == id) == self.copied;
                if self.session.take().is_some_and(is_same) {
                    return Err(LOST);
                }
                self.active = true;
                let mut heard = vec![Heard::Session {
                    id: id.to_owned(),
                    model: member(message, "model").to_owned(),
                }];
                if self.server.command.is_some()
                    && !items(message, "mcp_servers").iter().any(|s| {
                        member(s, "name") == "kestrel" && member(s, "status") == "connected"
                    })
                {
                    heard.push(crate::Server::failed("claude가 서버에 연결하지 못했습니다"));
                }
                heard
            }
            "system" if member(message, "subtype") == "background_tasks_changed" => {
                self.background = !items(message, "tasks").is_empty();
                Vec::new()
            }
            "assistant" => return self.spoke(message, inner),
            "user" => return self.returned(message),
            "result" => {
                self.active = false;
                self.rested(message)
            }
            _ => Vec::new(),
        })
    }

    fn in_turn(&self) -> bool {
        self.active
    }

    fn has_background(&self) -> bool {
        self.background
    }
}
