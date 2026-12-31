mod settings;
mod telling;

use crate::calls::{Calls, Consent, Retained, Seen, share};
use crate::value::{count, is_known, is_true, items, member, number, object, parts, text, within};
use crate::writing::middle;
use crate::{
    Adapter, Answer, Guard, Heard, Look, MAX_OUTPUT, Opening, Requests, Unfit, Verdict, is_session,
    shown, unknown, unshown,
};
use kestrel_json::rpc::{self, Mode};
use kestrel_json::{Number, Object, Value};
use kestrel_proto::{Act, Deed, End, MAX_MODELS, Manner, Model, clean_name, is_call, is_model};
use settings::TOOL;
use std::collections::{BTreeSet, HashMap};
use std::ffi::OsString;
use telling::{Changes, File};

const MAJOR: u32 = 0;
const MINOR: u32 = 177;
const GREETING: i64 = 1;
const SETTINGS: i64 = 2;
const ACCOUNT: i64 = 3;
const SIGNING_IN: i64 = 4;
const MODELS: i64 = 5;
const OPENING: i64 = 6;
const FORGETTING: i64 = 7;
const FIRST: i64 = 10;
const SIGN_IN: &str = "https://auth.openai.com/";
const MAX_ADDRESS: usize = 4 << 10;
const MAX_SENT: usize = 100;

const OWN_SERVER: &str = "codex";
const INTERRUPT: &str = "\u{3}";
const ASK_COMMAND: &str = "item/commandExecution/requestApproval";
const ASK_CHANGE: &str = "item/fileChange/requestApproval";
const ASK_TOOL: &str = "item/tool/call";
const ASK_POWERS: &str = "item/permissions/requestApproval";
const ASK_ANSWERS: &str = "item/tool/requestUserInput";
const ASK_FORM: &str = "mcpServer/elicitation/request";
const REQUESTS: [&str; 10] = [
    ASK_COMMAND,
    ASK_CHANGE,
    ASK_TOOL,
    ASK_POWERS,
    ASK_ANSWERS,
    ASK_FORM,
    "account/chatgptAuthTokens/refresh",
    "applyPatchApproval",
    "attestation/generate",
    "execCommandApproval",
];

const ASKED: [&str; 4] = ["turnId", "command", "cwd", "arguments"];
const WHOLE: [&str; 7] = [
    "server",
    "type",
    "changes",
    "tool",
    "command",
    "cwd",
    "arguments",
];

const UNREADY: Unfit = Unfit("codex가 준비하지 못했습니다");
const UNKNOWN_VERSION: Unfit = Unfit("확인하지 않은 codex 판이라 실행하지 않습니다");
const UNSIGNED: Unfit =
    Unfit("codex에 로그인해야 합니다. 새 에이전트에서 codex를 고르면 로그인할 수 있습니다");
const NOT_SIGNED_IN: Unfit = Unfit("codex에 로그인하지 못했습니다. 다시 고르면 처음부터 합니다");
const UNCHECKED: Unfit =
    Unfit("계정을 확인하지 못했습니다. 네트워크를 확인하거나 새 에이전트에서 다시 로그인하세요");
const FOREIGN: Unfit =
    Unfit("codex에 Kestrel이 넣지 않은 설정이 있어 실행하지 않습니다 (/etc/codex나 조직 설정)");
const LOST: Unfit =
    Unfit("codex에 이 대화의 기록이 없어 이어 갈 수 없습니다. 새 에이전트로 시키세요");
const UNGUARDED: Unfit = Unfit("codex가 Kestrel이 정한 규칙을 벗어나 멈췄습니다");
const UNASKED: Unfit = Unfit("codex가 허용 없이 실행하거나 파일을 바꿔 멈췄습니다");
const FED: Unfit = Unfit("codex가 실행 중인 명령에 묻지 않고 글을 보내 멈췄습니다");
const STRAY: &str = "codex가 차례 밖에서 알린 호출이라 받지 않았습니다";

struct Wish {
    params: Value,
    folder: String,
    scratch: String,
    manner: Manner,
    session: Option<String>,
}

enum Aim {
    Look,
    SignIn,
    Forget(String),
    Work(Wish),
}

struct Held {
    request: Value,
    command: Option<String>,
}

struct Errand {
    request: Option<Value>,
    call: String,
}

impl Errand {
    fn record(&self) -> Option<String> {
        Some(part(&self.call, 1)).filter(|call| is_call(call))
    }
}

enum Kind {
    Command,
    Tool,
    Files(Changes),
    Note,
    Other,
    Glance,
}

#[derive(Default)]
struct Turn {
    request: i64,
    id: String,
    since: u64,
    before: Option<(u64, u64)>,
    input: u64,
    output: u64,
}

pub struct Codex {
    server: crate::Server,
    aim: Aim,
    step: i64,
    version: String,
    session: String,
    stopping: bool,
    request: i64,
    turn: Option<Turn>,
    lasting: Option<u64>,
    sent: BTreeSet<i64>,
    ended: Seen,
    requests: Requests,
    errands: HashMap<u64, Errand>,
    calls: Calls<Kind, Held>,
}

fn request(id: i64, method: &str, params: Value) -> Value {
    let (id, method) = (rpc::Id::Int(id), method.to_owned());
    let params = Some(params);
    rpc::encode(&rpc::Message::Request { id, method, params }, Mode::Omit)
}

fn answer(request: &Value, result: Value) -> Value {
    object([("id", request.clone()), ("result", result)])
}

fn decided(request: &Value, allowed: bool) -> Value {
    let decision = if allowed { "accept" } else { "decline" };
    answer(request, object([("decision", text(decision))]))
}

fn returned(request: &Value, told: &str, good: bool) -> Value {
    let part = object([("type", text("inputText")), ("text", text(told))]);
    let parts = Value::Array(vec![part]);
    let result = [("contentItems", parts), ("success", Value::Bool(good))];
    answer(request, object(result))
}

fn refused(request: &Value, method: &str) -> Value {
    let nothing = || Value::Object(Object::new());
    match method {
        ASK_COMMAND | ASK_CHANGE => decided(request, false),
        ASK_TOOL => returned(request, "This request cannot be shown to the user.", false),
        ASK_POWERS => answer(request, object([("permissions", nothing())])),
        ASK_ANSWERS => answer(request, object([("answers", nothing())])),
        ASK_FORM => {
            let declined = [("action", text("decline")), ("content", Value::Null)];
            answer(request, object(declined))
        }
        _ => {
            let code = Value::Number(Number::from_i64(rpc::METHOD_NOT_FOUND));
            let error = object([("code", code), ("message", text("not supported"))]);
            object([("id", request.clone()), ("error", error)])
        }
    }
}

fn is_null(value: &Value, key: &str) -> bool {
    matches!(value.get(key), None | Some(Value::Null))
}

fn is_own(call: &Value) -> bool {
    member(call, "tool") == TOOL && is_null(call, "namespace")
}

fn is_foreign(item: &Value, server: &crate::Server) -> bool {
    match member(item, "type") {
        "dynamicToolCall" => !is_own(item),
        "mcpToolCall" => {
            member(item, "server") != OWN_SERVER
                && !(member(item, "server") == "kestrel" && server.owns(member(item, "tool")))
        }
        "collabAgentToolCall" | "subAgentActivity" | "imageGeneration" | "hookPrompt" => true,
        _ => false,
    }
}

fn glance(item: &Value) -> Option<(Deed, &str)> {
    Some(match member(item, "type") {
        "webSearch" => (Deed::Fetch, member(item, "query")),
        "imageView" => (Deed::Read, member(item, "path")),
        "agentMessage" | "plan" | "reasoning" | "userMessage" | "functionCallOutput"
        | "contextCompaction" | "sleep" | "enteredReviewMode" | "exitedReviewMode" => return None,
        other => (Deed::Other, other),
    })
}

fn is_sign_in(address: &str) -> bool {
    let plain = address.bytes().all(|byte| byte.is_ascii_graphic());
    plain && address.len() <= MAX_ADDRESS && address.starts_with(SIGN_IN)
}

fn models(result: &Value) -> Vec<Model> {
    let models = items(result, "data").iter();
    let models = models.filter(|model| !is_true(model, "hidden"));
    let models = models.filter_map(|model| {
        let (id, name) = (member(model, "model"), member(model, "displayName"));
        let name = clean_name(name).unwrap_or(id).to_owned();
        let id = is_model(id).then(|| id.to_owned())?;
        Some(Model { id, name })
    });
    models.take(MAX_MODELS).collect()
}

fn part(call: &str, at: usize) -> String {
    format!("{call}-{at}")
}

fn failed(call: String) -> Heard {
    Heard::Act(Act::Returned {
        call,
        text: String::new(),
        failed: true,
    })
}

fn failure(error: Option<&Value>) -> Vec<Heard> {
    let error = error.unwrap_or(&Value::Null);
    if member(error, "codexErrorInfo") == "unauthorized" {
        let trouble = Act::Trouble(UNSIGNED.0.to_owned());
        return vec![Heard::SignedOut, Heard::Act(trouble)];
    }
    let why = Some(member(error, "message").trim()).filter(|why| !why.is_empty());
    let why = why.unwrap_or("까닭 모름");
    vec![Heard::Act(Act::Trouble(why.to_owned()))]
}

impl Retained for Kind {
    fn bytes(&self) -> usize {
        match self {
            Self::Files(changes) => changes.bytes(),
            _ => 0,
        }
    }
}

impl Kind {
    fn of(item: &Value) -> Option<(Self, Vec<(Deed, String)>)> {
        Some(match member(item, "type") {
            "commandExecution" => {
                let command = telling::script(member(item, "command"));
                (Self::Command, vec![(Deed::Run, command)])
            }
            "fileChange" => {
                let changes = Changes::of(item);
                let names = changes.files.iter().map(|file| file.name().to_owned());
                let told = names.map(|name| (Deed::Write, name)).collect();
                (Self::Files(changes), told)
            }
            "dynamicToolCall" => {
                let input = item.get("arguments").unwrap_or(&Value::Null);
                let command = member(input, "command").to_owned();
                (Self::Tool, vec![(Deed::Run, command)])
            }
            "mcpToolCall" if member(item, "server") == "kestrel" => (Self::Note, Vec::new()),
            "mcpToolCall" => {
                let tool = member(item, "tool").to_owned();
                (Self::Other, vec![(Deed::Other, tool)])
            }
            _ => {
                glance(item)?;
                (Self::Glance, Vec::new())
            }
        })
    }

    fn is_asked_by(&self, method: &str) -> bool {
        matches!(
            (self, method),
            (Self::Command, ASK_COMMAND) | (Self::Files(_), ASK_CHANGE) | (Self::Tool, ASK_TOOL)
        )
    }

    fn parts(&self, call: &str) -> Vec<String> {
        let count = match self {
            Self::Files(changes) => changes.files.len(),
            Self::Note | Self::Glance => 0,
            _ => 1,
        };
        (1..=count).map(|at| part(call, at)).collect()
    }
}

impl Codex {
    pub const ENVIRONMENT: [(&'static str, &'static str); 1] = [("GIT_DIR", "/var/empty")];

    pub fn arguments(opening: Option<&Opening>) -> Vec<OsString> {
        settings::arguments(opening.and_then(|opening| opening.tools?.to_str()))
    }

    pub fn new(first_ask: u64, opening: Option<&Opening>) -> Self {
        let aim = opening.map_or(Aim::Look, |opening| {
            let fence = opening.fence.cloned().unwrap_or_default();
            Aim::Work(Wish {
                params: settings::thread(opening, &fence),
                folder: opening.folder.to_owned(),
                scratch: fence.scratch,
                manner: opening.manner,
                session: opening.session.map(str::to_owned),
            })
        });
        Self {
            server: crate::Server::new(opening),
            ..Self::aiming(aim, first_ask)
        }
    }

    pub fn signing_in() -> Self {
        Self::aiming(Aim::SignIn, 0)
    }

    pub fn forgetting(session: &str) -> Self {
        Self::aiming(Aim::Forget(session.to_owned()), 0)
    }

    fn aiming(aim: Aim, next: u64) -> Self {
        Self {
            server: crate::Server::default(),
            aim,
            step: GREETING,
            version: String::new(),
            session: String::new(),
            stopping: false,
            request: FIRST,
            turn: None,
            lasting: None,
            sent: BTreeSet::new(),
            ended: Seen::default(),
            requests: Requests::default(),
            errands: HashMap::new(),
            calls: Calls::new(next),
        }
    }

    fn ask_for(&mut self, step: i64, method: &str, params: Value) -> Vec<Heard> {
        self.step = step;
        vec![Heard::Reply(request(step, method, params))]
    }

    fn send(&mut self, method: &str, more: &[(&str, Value)]) -> (i64, Value) {
        let id = self.request;
        self.request += 1;
        let mut params = Object::new();
        params.insert("threadId".to_owned(), text(&self.session));
        for (key, value) in more {
            params.insert((*key).to_owned(), value.clone());
        }
        (id, request(id, method, Value::Object(params)))
    }

    fn known(&self, models: Vec<Model>) -> Heard {
        let version = self.version.clone();
        Heard::Known { version, models }
    }

    fn proceed(&mut self, message: &Value) -> Result<Vec<Heard>, Unfit> {
        let good = message.get("result");
        let result = good.unwrap_or(&Value::Null);
        match self.step {
            ACCOUNT if good.is_none() => self.unchecked(),
            SIGNING_IN if good.is_none() => Err(NOT_SIGNED_IN),
            step if good.is_none() && step != OPENING => Err(UNREADY),
            GREETING => {
                let told = member(result, "userAgent").split_once('/');
                let version = told.and_then(|(_, rest)| rest.split(' ').next());
                let version = version.unwrap_or_default();
                if !is_known(version, MAJOR, MINOR) {
                    return Err(UNKNOWN_VERSION);
                }
                version.clone_into(&mut self.version);
                let mut params = Object::new();
                params.insert("includeLayers".to_owned(), Value::Bool(true));
                if let Aim::Work(wish) = &self.aim {
                    params.insert("cwd".to_owned(), text(&wish.folder));
                }
                let ready = rpc::Message::Notification {
                    method: "initialized".to_owned(),
                    params: None,
                };
                let mut heard = vec![Heard::Reply(rpc::encode(&ready, Mode::Omit))];
                heard.extend(self.ask_for(SETTINGS, "config/read", Value::Object(params)));
                Ok(heard)
            }
            SETTINGS if !settings::is_ours(result, self.server.command.as_deref()) => Err(FOREIGN),
            SETTINGS => {
                let (step, method, param) = match &self.aim {
                    Aim::SignIn => (SIGNING_IN, "account/login/start", ("type", text("chatgpt"))),
                    Aim::Forget(id) => (FORGETTING, "thread/delete", ("threadId", text(id))),
                    Aim::Look | Aim::Work(_) => (
                        ACCOUNT,
                        "account/read",
                        ("refreshToken", Value::Bool(false)),
                    ),
                };
                Ok(self.ask_for(step, method, object([param])))
            }
            ACCOUNT => {
                let needed = result.get("requiresOpenaiAuth") != Some(&Value::Bool(false));
                self.identified(needed && is_null(result, "account"))
            }
            SIGNING_IN => {
                let address = member(result, "authUrl");
                let safe = is_sign_in(address).then(|| Heard::Visit(address.to_owned()));
                safe.map(|visit| vec![visit]).ok_or(NOT_SIGNED_IN)
            }
            FORGETTING => Ok(vec![self.known(Vec::new())]),
            MODELS => Ok(vec![self.known(models(result))]),
            _ => self.opened(good),
        }
    }

    fn unchecked(&self) -> Result<Vec<Heard>, Unfit> {
        if matches!(self.aim, Aim::Work(_)) {
            return Err(UNCHECKED);
        }
        let why = Heard::Act(Act::Trouble(UNCHECKED.0.to_owned()));
        Ok(vec![Heard::SignedOut, why, self.known(Vec::new())])
    }

    fn identified(&mut self, signed_out: bool) -> Result<Vec<Heard>, Unfit> {
        let (method, params) = match &self.aim {
            Aim::Work(_) if signed_out => return Err(UNSIGNED),
            Aim::Work(wish) if wish.session.is_some() => ("thread/resume", wish.params.clone()),
            Aim::Work(wish) => ("thread/start", wish.params.clone()),
            _ if signed_out => return Ok(vec![Heard::SignedOut, self.known(Vec::new())]),
            _ => return Ok(self.list()),
        };
        Ok(self.ask_for(OPENING, method, params))
    }

    fn list(&mut self) -> Vec<Heard> {
        self.ask_for(MODELS, "model/list", Value::Object(Object::new()))
    }

    fn opened(&mut self, result: Option<&Value>) -> Result<Vec<Heard>, Unfit> {
        let Aim::Work(wish) = &self.aim else {
            return Err(UNREADY);
        };
        let again = wish.session.as_ref();
        let result = result.ok_or(if again.is_some() { LOST } else { UNREADY })?;
        let fenced = settings::is_fenced(result, "sandbox", wish.manner, &wish.scratch);
        if !fenced || !items(result, "instructionSources").is_empty() {
            return Err(UNGUARDED);
        }
        let id = within(result, &["thread", "id"]).and_then(Value::as_str);
        let id = id.filter(|id| is_session(id)).ok_or(UNREADY)?;
        if again.is_some_and(|again| again != id) {
            return Err(LOST);
        }
        id.clone_into(&mut self.session);
        let session = Heard::Session {
            id: id.to_owned(),
            model: member(result, "model").to_owned(),
        };
        Ok(vec![session, Heard::Ready])
    }

    fn interrupt(&mut self) -> Option<Value> {
        let turn = self.turn.as_ref().filter(|turn| !turn.id.is_empty())?;
        let turn = [("turnId", text(&turn.id))];
        Some(self.send("turn/interrupt", &turn).1)
    }

    fn started(&mut self, id: &str, now: u64) -> Result<Option<Heard>, Unfit> {
        if self.ended.has(id) {
            return Err(Unfit("이미 끝난 차례입니다"));
        }
        let begun = Turn {
            since: now,
            ..Turn::default()
        };
        let turn = self.turn.get_or_insert(begun);
        let fresh = turn.id.is_empty() && !id.is_empty();
        if fresh {
            id.clone_into(&mut turn.id);
        }
        let stop = fresh && self.stopping;
        Ok(stop.then(|| self.interrupt().map(Heard::Reply)).flatten())
    }

    fn answered(&mut self, id: i64, message: &Value, now: u64) -> Result<Vec<Heard>, Unfit> {
        if !self.sent.remove(&id) {
            return Ok(Vec::new());
        }
        let begins = self.turn.as_ref().is_some_and(|turn| turn.request == id);
        let Some(error) = message.get("error") else {
            let turn = within(message, &["result", "turn"]).unwrap_or(&Value::Null);
            let started = begins
                .then(|| self.started(member(turn, "id"), now))
                .transpose()?;
            return Ok(started.flatten().into_iter().collect());
        };
        match self.turn.take_if(|_| begins) {
            Some(turn) => self.wrap_up(turn, End::Failed, Some(error), now),
            None => Ok(failure(Some(error))),
        }
    }

    fn spent(&mut self, params: &Value) -> Option<Heard> {
        let turn = self.turn.as_mut()?;
        if member(params, "turnId") != turn.id {
            return None;
        }
        let used = |which: &str| {
            let used = within(params, &["tokenUsage", which]).unwrap_or(&Value::Null);
            (count(used, "inputTokens"), count(used, "outputTokens"))
        };
        let (all, last) = (used("total"), used("last"));
        let first = (all.0.saturating_sub(last.0), all.1.saturating_sub(last.1));
        let before = *turn.before.get_or_insert(first);
        turn.input = all.0.saturating_sub(before.0);
        turn.output = all.1.saturating_sub(before.1);
        Some(Heard::Used(turn.input.saturating_add(turn.output)))
    }

    fn began(&mut self, params: &Value) -> Result<Vec<Heard>, Unfit> {
        let item = params.get("item").unwrap_or(&Value::Null);
        let id = member(item, "id");
        let mut heard = Vec::new();
        if !self.calls.known(id) {
            let Some((kind, told)) = Kind::of(item) else {
                return Ok(heard);
            };
            let free = self.is_free(&kind);
            self.calls.open(id, kind)?;
            if free {
                self.calls.pass(id);
            }
            let turn = self.turn.as_ref().filter(|turn| !turn.id.is_empty());
            if turn.is_none_or(|turn| turn.id != member(params, "turnId")) {
                heard.push(Heard::Act(Act::Trouble(STRAY.to_owned())));
                self.calls.close(id, &mut heard);
            }
            let parts = self.calls.get(id).map(|kind| kind.parts(id));
            let called = parts.into_iter().flatten().zip(told);
            let called = called.filter(|(call, _)| is_call(call));
            let called = called.map(|(call, (deed, what))| Act::Called { call, deed, what });
            heard.extend(called.map(Heard::Act));
        }
        self.calls.tell(id, &parts(params, ["turnId"]));
        self.calls.tell(id, &parts(item, WHOLE));
        Ok(heard)
    }

    fn is_scratch(&self, file: &File) -> bool {
        let Aim::Work(wish) = &self.aim else {
            return false;
        };
        file.paths().all(|path| {
            let inner = path.strip_prefix(&*wish.scratch);
            let inner = inner.filter(|inner| inner.starts_with('/'));
            inner.is_some_and(|inner| !inner.split('/').any(|part| part == ".."))
        })
    }

    fn is_free(&self, kind: &Kind) -> bool {
        match kind {
            Kind::Note | Kind::Command | Kind::Other | Kind::Glance => true,
            Kind::Tool => false,
            Kind::Files(Changes { files, .. }) => {
                !files.is_empty() && files.iter().all(|file| self.is_scratch(file))
            }
        }
    }

    fn finished(&mut self, params: &Value, now: u64) -> Result<Vec<Heard>, Unfit> {
        let heard = self.began(params)?;
        let item = params.get("item").unwrap_or(&Value::Null);
        if self.calls.known(member(item, "id")) {
            return self.ended(item, heard, now);
        }
        let say = |said: &str| said.trim().to_owned();
        let told = match member(item, "type") {
            "agentMessage" | "plan" => Act::Said(say(member(item, "text"))),
            "reasoning" => {
                let parts = items(item, "summary").iter().filter_map(Value::as_str);
                Act::Thought(say(&parts.collect::<Vec<_>>().join("\n\n")))
            }
            _ => return Ok(heard),
        };
        let silent = matches!(&told, Act::Said(said) | Act::Thought(said) if said.is_empty());
        Ok(if silent {
            Vec::new()
        } else {
            vec![Heard::Act(told)]
        })
    }

    fn ended(
        &mut self,
        item: &Value,
        mut heard: Vec<Heard>,
        now: u64,
    ) -> Result<Vec<Heard>, Unfit> {
        let id = member(item, "id");
        let good = !matches!(member(item, "status"), "failed" | "declined");
        if good && !self.calls.may_succeed(id) {
            return Err(UNASKED);
        }
        let kind = self.calls.close(id, &mut heard);
        let mut running = false;
        for errand in self.errands.values_mut().filter(|errand| errand.call == id) {
            errand.request = None;
            running = true;
        }
        let Some(kind) = kind.filter(|_| !running) else {
            return Ok(heard);
        };
        let parts = kind.parts(id).into_iter();
        let returned = |text: &str, failed: bool| {
            Heard::Act(Act::Returned {
                call: part(id, 1),
                text: text.to_owned(),
                failed,
            })
        };
        let mut told: Vec<_> = match &kind {
            Kind::Command => {
                let code = item.get("exitCode").and_then(number);
                let output = member(item, "aggregatedOutput").replace("\r\n", "\n");
                vec![returned(output.trim_end(), !good || code != Some(0))]
            }
            Kind::Files(Changes { files, .. }) if good => {
                let changed = parts.zip(files).map(|(call, file)| {
                    let (added, removed) = file.counts();
                    Heard::Act(Act::Changed {
                        call,
                        path: file.name().to_owned(),
                        added,
                        removed,
                        patch: file.patch().trim_end_matches('\n').to_owned(),
                    })
                });
                changed.collect()
            }
            Kind::Note => vec![],
            Kind::Other if good => vec![returned("", false)],
            Kind::Glance => {
                let told = glance(item).map(|(deed, what)| {
                    let (call, what) = (part(id, 1), what.to_owned());
                    [
                        Heard::Act(Act::Called { call, deed, what }),
                        returned("", !good),
                    ]
                });
                told.into_iter().flatten().collect()
            }
            Kind::Files(_) | Kind::Tool | Kind::Other => parts.map(failed).collect(),
        };
        told.retain(|told| match told {
            Heard::Act(
                Act::Called { call, .. } | Act::Returned { call, .. } | Act::Changed { call, .. },
            ) => is_call(call),
            _ => true,
        });
        heard.append(&mut told);
        heard.extend(self.settle_down(now));
        Ok(heard)
    }

    fn settle_down(&mut self, now: u64) -> Option<Heard> {
        if self.turn.is_some() || self.has_background() {
            return None;
        }
        let since = self.lasting.take()?;
        Some(Heard::Act(Act::Turned {
            end: End::Done,
            input: 0,
            output: 0,
            took: now.saturating_sub(since),
        }))
    }

    fn rested(&mut self, done: &Value, now: u64) -> Result<Vec<Heard>, Unfit> {
        let id = member(done, "id");
        let ours = |turn: &mut Turn| turn.id.is_empty() || turn.id == id;
        let Some(mut turn) = self.turn.take_if(ours) else {
            self.leave(id)?;
            return Ok(Vec::new());
        };
        if turn.id.is_empty() {
            id.clone_into(&mut turn.id);
        }
        let end = match member(done, "status") {
            "completed" => End::Done,
            "interrupted" => End::Stopped,
            _ => End::Failed,
        };
        self.wrap_up(turn, end, done.get("error"), now)
    }

    fn leave(&mut self, turn: &str) -> Result<(), Unfit> {
        if !turn.is_empty() && !self.ended.has(turn) {
            self.ended.check(share(turn))?;
            self.ended.add(turn.to_owned(), ());
        }
        Ok(())
    }

    fn wrap_up(
        &mut self,
        turn: Turn,
        end: End,
        error: Option<&Value>,
        now: u64,
    ) -> Result<Vec<Heard>, Unfit> {
        self.leave(&turn.id)?;
        let mut heard = self.calls.withdraw(
            |_| true,
            |held| {
                let reply = match held.command {
                    None => decided(&held.request, false),
                    Some(_) => returned(&held.request, "The turn has ended.", false),
                };
                Some(Heard::Reply(reply))
            },
        );
        if end != End::Done {
            let detached: BTreeSet<_> = self
                .errands
                .drain()
                .filter(|(_, errand)| self.calls.get(&errand.call).is_none())
                .filter_map(|(_, errand)| errand.record())
                .collect();
            heard.extend(detached.into_iter().map(failed));
        }
        for errand in self.errands.values_mut() {
            errand.request = None;
        }
        let closing: Vec<_> = self
            .calls
            .iter()
            .filter(|(call, kind, consent)| {
                let lasts = matches!(kind, Kind::Command) && *consent == Consent::Given;
                let runs = self.errands.values().any(|e| e.call == call.as_str());
                end != End::Done || !(lasts || runs)
            })
            .map(|(call, ..)| call.clone())
            .collect();
        for call in closing {
            let Some(kind) = self.calls.close(&call, &mut heard) else {
                continue;
            };
            let parts = kind.parts(&call).into_iter();
            heard.extend(parts.filter(|call| is_call(call)).map(failed));
        }
        self.lasting = self.has_background().then_some(now);
        self.stopping = false;
        if end != End::Done {
            let clean = self.send("thread/backgroundTerminals/clean", &[]).1;
            heard.push(Heard::Reply(clean));
        }
        if end == End::Failed {
            heard.extend(failure(error));
        }
        heard.push(Heard::Act(Act::Turned {
            end,
            input: turn.input,
            output: turn.output,
            took: now.saturating_sub(turn.since),
        }));
        Ok(heard)
    }

    fn asked(
        &mut self,
        id: &Value,
        (method, params): (&str, &Value),
        now: u64,
        guard: &Guard,
    ) -> Result<Vec<Heard>, Unfit> {
        let folder = match &self.aim {
            Aim::Work(wish) => wish.folder.clone(),
            Aim::Look | Aim::SignIn | Aim::Forget(_) => String::new(),
        };
        let notice = |command: &str, place: &str| {
            let look = Look {
                deed: Deed::Run,
                what: command,
                place,
                own: false,
            };
            match guard(&look) {
                Verdict::Ask(notice) => notice,
                Verdict::Pass | Verdict::Except(_) => String::new(),
            }
        };
        let call = member(
            params,
            if method == ASK_TOOL {
                "callId"
            } else {
                "itemId"
            },
        );
        let same = self.calls.fits(call, &parts(params, ASKED));
        let first = self.calls.consent(call) == Some(Consent::Unasked);
        let doing = self.calls.get(call).filter(|kind| {
            let once = first || !matches!(kind, Kind::Tool);
            same && once && kind.is_asked_by(method)
        });
        let Some(doing) = doing else {
            self.calls.withhold(call)?;
            return Ok(vec![Heard::Reply(refused(id, method)), unshown()]);
        };
        let (told, command) = match method {
            ASK_COMMAND => {
                let kind = member(params, "kind");
                let plain = matches!(kind, "" | "command");
                let plain = plain && is_null(params, "networkApprovalContext");
                let command = telling::script(member(params, "command"));
                let notice = notice(&command, member(params, "cwd"));
                let detail = telling::command(params, &notice, &folder);
                let told = plain.then_some((Deed::Run, command, detail));
                (told, None)
            }
            ASK_CHANGE => {
                let told = match doing {
                    Kind::Files(changes) if is_null(params, "grantRoot") => Some(changes),
                    _ => None,
                };
                let told = told.map(|changes| {
                    let detail = changes.detail(member(params, "reason"));
                    (Deed::Write, changes.names.clone(), detail)
                });
                (told, None)
            }
            _ => {
                let input = params.get("arguments").unwrap_or(&Value::Null);
                let command = member(input, "command").to_owned();
                let notice = notice(&command, &folder);
                let detail = telling::errand(member(input, "why"), &notice);
                let told = is_own(params).then(|| (Deed::Run, command.clone(), detail));
                (told, Some(command))
            }
        };
        let held = Held {
            request: id.clone(),
            command,
        };
        let ask = told.and_then(|(deed, what, detail)| {
            self.calls
                .hold(call, held, |n| shown(n, now, deed, &what, &detail))
        });
        let Some(ask) = ask else {
            self.calls.withhold(call)?;
            return Ok(vec![Heard::Reply(refused(id, method)), unshown()]);
        };
        Ok(vec![Heard::Ask(ask)])
    }

    fn noticed(&mut self, method: &str, params: &Value, now: u64) -> Result<Vec<Heard>, Unfit> {
        if method == "account/login/completed" && self.step == SIGNING_IN {
            let good = is_true(params, "success");
            return if good {
                Ok(self.list())
            } else {
                Err(NOT_SIGNED_IN)
            };
        }
        let Aim::Work(wish) = &self.aim else {
            return Ok(Vec::new());
        };
        if method == "mcpServer/startupStatus/updated"
            && self.server.command.is_some()
            && member(params, "name") == "kestrel"
            && member(params, "status") == "failed"
        {
            let reason = member(params, "error");
            return Ok(vec![crate::Server::failed(if reason.is_empty() {
                "codex가 서버를 시작하지 못했습니다"
            } else {
                reason
            })]);
        }
        if self.session.is_empty() || member(params, "threadId") != self.session {
            let foreign = method.starts_with("item/") && !self.session.is_empty();
            return if foreign {
                Err(UNGUARDED)
            } else {
                Ok(Vec::new())
            };
        }
        let within = |key: &str| params.get(key).unwrap_or(&Value::Null);
        Ok(match method {
            "item/started" | "item/completed" if is_foreign(within("item"), &self.server) => {
                return Err(UNGUARDED);
            }
            "item/started" => self.began(params)?,
            "item/completed" => self.finished(params, now)?,
            "turn/completed" => self.rested(within("turn"), now)?,
            "turn/started" => {
                let started = self.started(member(within("turn"), "id"), now)?;
                started.into_iter().collect()
            }
            "thread/tokenUsage/updated" => self.spent(params).into_iter().collect(),
            "thread/settings/updated" => {
                let settings = within("threadSettings");
                let fenced =
                    settings::is_fenced(settings, "sandboxPolicy", wish.manner, &wish.scratch);
                fenced.then(Vec::new).ok_or(UNGUARDED)?
            }
            "item/commandExecution/terminalInteraction" => {
                let sent = member(params, "stdin");
                let harmless = sent.is_empty() || sent == INTERRUPT;
                harmless.then(Vec::new).ok_or(FED)?
            }
            "serverRequest/resolved" => {
                let request = params.get("requestId");
                for errand in self.errands.values_mut() {
                    errand.request.take_if(|own| Some(&*own) == request);
                }
                self.calls
                    .withdraw(|held| Some(&held.request) == request, |_| None)
            }
            _ => Vec::new(),
        })
    }
}

impl Adapter for Codex {
    fn greet(&self) -> Value {
        let able = object([("experimentalApi", Value::Bool(true))]);
        let info = [("name", "kestrel"), ("title", "Kestrel"), ("version", "1")];
        let info = info.map(|(key, value)| (key, text(value)));
        let params = [("clientInfo", object(info)), ("capabilities", able)];
        request(GREETING, "initialize", object(params))
    }

    fn say(&mut self, said: &str, now: u64) -> Value {
        let part = object([("type", text("text")), ("text", text(said))]);
        let input = [("input", Value::Array(vec![part]))];
        let (request, message) = self.send("turn/start", &input);
        self.sent.insert(request);
        if self.sent.len() > MAX_SENT {
            self.sent.pop_first();
        }
        if self.turn.is_none() {
            self.stopping = false;
            self.lasting = None;
            self.turn = Some(Turn {
                request,
                since: now,
                ..Turn::default()
            });
        }
        message
    }

    fn stop(&mut self) -> Option<Value> {
        self.stopping = true;
        self.interrupt()
    }

    fn settle(&mut self, ask: u64, allowed: bool, why: &str) -> Option<Answer> {
        let (call, Held { request, command }, allowed) = self.calls.answer(ask, allowed)?;
        Some(match command {
            None => Answer::Reply(decided(&request, allowed)),
            Some(_) if !allowed => Answer::Reply(returned(&request, why, false)),
            Some(command) => {
                let request = Some(request);
                self.errands.insert(ask, Errand { request, call });
                Answer::Run(command)
            }
        })
    }

    fn report(&mut self, errand: u64, printed: &str, code: Option<i32>, now: u64) -> Vec<Heard> {
        let Some(errand) = self.errands.remove(&errand) else {
            return Vec::new();
        };
        let record = errand.record();
        let mut heard = Vec::new();
        self.calls.close(&errand.call, &mut heard);
        let output = printed.trim_end();
        let ended = code.map_or("It did not finish.".to_owned(), |code| {
            format!("Exit code {code}")
        });
        let good = code == Some(0);
        let reply = errand.request.map(|request| {
            let output = middle(output, MAX_OUTPUT);
            let told = format!("{ended}\n{output}");
            Heard::Reply(returned(&request, told.trim_end(), good))
        });
        let done = record.map(|call| {
            Heard::Act(Act::Returned {
                call,
                text: output.to_owned(),
                failed: !good,
            })
        });
        heard.extend(reply);
        heard.extend(done);
        heard.extend(self.settle_down(now));
        heard
    }

    fn hear(&mut self, message: &Value, now: u64, guard: &Guard) -> Result<Vec<Heard>, Unfit> {
        let params = message.get("params").unwrap_or(&Value::Null);
        let method = message.get("method").and_then(Value::as_str);
        if let Some(id) = message.get("id").filter(|_| method.is_some()) {
            self.requests.note(id)?;
        }
        match (method, message.get("id")) {
            (Some(method @ (ASK_COMMAND | ASK_CHANGE | ASK_TOOL)), Some(id)) => {
                if self.session.is_empty() || member(params, "threadId") != self.session {
                    return Err(UNGUARDED);
                }
                self.asked(id, (method, params), now, guard)
            }
            (Some(method), Some(id)) => {
                let calls = ["itemId", "callId"].map(|key| member(params, key));
                for call in calls.into_iter().filter(|call| !call.is_empty()) {
                    self.calls.withhold(call)?;
                }
                Ok(vec![Heard::Reply(refused(id, method)), unknown(method)])
            }
            (Some(method), None) if REQUESTS.contains(&method) => {
                Err(Unfit("허용 요청에 번호가 없습니다"))
            }
            (Some(method), None) => self.noticed(method, params, now),
            (None, Some(id)) => match number(id) {
                Some(id) if id >= FIRST => self.answered(id, message, now),
                Some(id) if self.session.is_empty() && id == self.step => self.proceed(message),
                _ => Ok(Vec::new()),
            },
            (None, None) => Ok(Vec::new()),
        }
    }

    fn in_turn(&self) -> bool {
        self.turn.is_some()
    }

    fn has_background(&self) -> bool {
        self.turn.is_none() && (self.calls.iter().next().is_some() || !self.errands.is_empty())
    }
}
