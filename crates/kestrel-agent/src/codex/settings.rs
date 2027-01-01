use crate::value::{is_true, items, member, object, text, within};
use crate::{Fence, Opening};
use kestrel_json::{Object, Value};
use kestrel_proto::Manner;
use std::ffi::OsString;

pub(super) const TOOL: &str = "run_in_user_shell";
const PROFILE: &str = "kestrel";
const PERSON: &str = "user";
const START: [&str; 4] = ["app-server", "--listen", "stdio://", "--strict-config"];
const OFF: [&str; 20] = [
    "apps",
    "browser_use",
    "browser_use_external",
    "computer_use",
    "daemon_auto_start",
    "daemon_updates",
    "goals",
    "hooks",
    "image_generation",
    "in_app_browser",
    "in_app_updates",
    "memories",
    "multi_agent",
    "multi_agent_v2",
    "plugins",
    "remote_plugin",
    "shell_snapshot",
    "skill_mcp_dependency_install",
    "tool_suggest",
    "unified_exec_tty",
];
const SETTINGS: [&str; 16] = [
    "agents.enabled=false",
    "allow_login_shell=false",
    "analytics.enabled=false",
    "check_for_update_on_startup=false",
    "cloud.skills.enabled=false",
    "default_permissions=\":read-only\"",
    "features.exec_permission_approvals=true",
    "feedback.enabled=false",
    "notify=[]",
    "project_doc_max_bytes=0",
    "shell_environment_policy.exclude=[\"CODEX_HOME\",\"GIT_DIR\"]",
    "skills.bundled.enabled=false",
    "skills.include_instructions=false",
    "suppress_unstable_features_warning=true",
    "tools.experimental_request_user_input.enabled=false",
    "web_search=\"cached\"",
];
const READABLE: [&str; 12] = [
    ":minimal",
    ":workspace_roots",
    "/Applications",
    "/Library",
    "/System",
    "/bin",
    "/dev",
    "/opt",
    "/private/etc",
    "/private/var/db",
    "/sbin",
    "/usr",
];
const USED_BY_CODEX: [&str; 2] = ["sessionFlags", "packagedDefaults"];
const GIVEN: [&str; 5] = [
    "command",
    "args",
    "default_tools_approval_mode",
    "startup_timeout_sec",
    "tool_timeout_sec",
];
const ABOUT_TOOL: &str = "Runs one command in the user's own shell, outside the sandbox, after the user has read and allowed it. Returns the exit code and the output, and ends whatever the command leaves running.";
const RULES: &str = "Rules of this app:

The user sees every command, every change and every answer of yours, and allows or refuses each request listed below.

Without asking, commands can read this workspace, the system and installed developer tools. They can write only inside $TMPDIR, and they have no network.

The user is asked about each of these:
- apply_patch, for every change to a file outside $TMPDIR. Use it instead of changing files with commands.
- exec_command with sandbox_permissions \"with_additional_permissions\", for a command that needs the network or must write somewhere, such as a build. Name the narrowest folders.
- exec_command with sandbox_permissions \"require_escalated\", only when the folders cannot be named. It gives no network.
- run_in_user_shell, for a command that needs a saved login, the keychain or a file that looks like a secret, such as git push, gh or a build that reads .env. Files that look like secrets stay closed to every other command, even to an allowed one.

An answer can take minutes. While a cell is still running, wait for it: do not end your turn and do not send the same request again. After a refusal, do not look for another way around it.
";
const READING: &str = "
The user chose a way of working that only reads. Read and answer. Changing files, asking for more permissions and run_in_user_shell are all refused, so do not try them.
";

const fn policy(manner: Manner) -> &'static str {
    match manner {
        Manner::Asks => "on-request",
        Manner::Reads => "never",
    }
}

pub(super) fn arguments(command: Option<&str>) -> Vec<OsString> {
    let off = OFF.map(|name| format!("features.{name}=false"));
    let settings = off.into_iter().chain(SETTINGS.map(str::to_owned));
    let settings = settings.flat_map(|setting| ["-c".into(), setting.into()]);
    let start = START.into_iter().map(OsString::from);
    let mut args: Vec<_> = start.chain(settings).collect();
    if let Some(command) = command
        && let Ok(command) = kestrel_json::to_string(&text(command))
    {
        let config = format!(
            r#"mcp_servers={{kestrel={{command={command},args=["mcp"],default_tools_approval_mode="approve",startup_timeout_sec=20,tool_timeout_sec=2400}}}}"#
        );
        args.extend(["-c".into(), config.into()]);
    }
    args
}

fn profile(fence: &Fence) -> Value {
    let mut files = Object::new();
    let readable = READABLE.iter().copied();
    for place in readable.chain(fence.readable.iter().map(String::as_str)) {
        files.insert(place.to_owned(), text("read"));
    }
    files.insert(fence.scratch.clone(), text("write"));
    for place in &fence.closed {
        files.insert(place.clone(), text("deny"));
    }
    let network = object([("enabled", Value::Bool(false))]);
    object([("filesystem", Value::Object(files)), ("network", network)])
}

fn tool() -> Value {
    let word = || object([("type", text("string"))]);
    let taken = object([("command", word()), ("why", word())]);
    let taken = object([
        ("type", text("object")),
        ("properties", taken),
        ("required", Value::Array(vec![text("command"), text("why")])),
        ("additionalProperties", Value::Bool(false)),
    ]);
    object([
        ("type", text("function")),
        ("name", text(TOOL)),
        ("description", text(ABOUT_TOOL)),
        ("inputSchema", taken),
    ])
}

pub(super) fn thread(opening: &Opening, fence: &Fence) -> Value {
    let reading = match opening.manner {
        Manner::Asks => "",
        Manner::Reads => READING,
    };
    let distrusted = object([("trust_level", text("untrusted"))]);
    let config = object([
        ("permissions", object([(PROFILE, profile(fence))])),
        ("projects", object([(opening.folder, distrusted)])),
    ]);
    let instructions = format!("{RULES}{reading}\n{}", fence.guides);
    let mut params = Object::new();
    let given = [
        ("cwd", text(opening.folder)),
        ("approvalPolicy", text(policy(opening.manner))),
        ("approvalsReviewer", text(PERSON)),
        ("permissions", text(PROFILE)),
        ("developerInstructions", text(&instructions)),
        ("config", config),
    ];
    for (key, value) in given {
        params.insert(key.to_owned(), value);
    }
    if let Some(model) = opening.model {
        params.insert("model".to_owned(), text(model));
    }
    let more = match opening.session {
        Some(session) => [
            ("threadId", text(session)),
            ("excludeTurns", Value::Bool(true)),
        ]
        .to_vec(),
        None => vec![("dynamicTools", Value::Array(vec![tool()]))],
    };
    for (key, value) in more {
        params.insert(key.to_owned(), value);
    }
    Value::Object(params)
}

fn is_our_server(server: &Value, command: Option<&str>) -> bool {
    let is = |key: &str, wanted: &str| server.get(key).and_then(Value::as_str) == Some(wanted);
    let takes = |key: &str, seconds: f64| match server.get(key) {
        Some(Value::Number(number)) => number.as_f64() == Some(seconds),
        _ => false,
    };
    let given = command.is_some_and(|command| is("command", command))
        && items(server, "args") == [text("mcp")]
        && is("default_tools_approval_mode", "approve")
        && takes("startup_timeout_sec", 20.0)
        && takes("tool_timeout_sec", 2_400.0);
    let plain = |(key, value): (&str, &Value)| match key {
        "enabled" => *value == Value::Bool(true),
        "environment_id" => value.as_str() == Some("local"),
        key => GIVEN.contains(&key),
    };
    given && server.as_object().is_some_and(|all| all.iter().all(plain))
}

pub(super) fn is_ours(configuration: &Value, command: Option<&str>) -> bool {
    let valid = |layer: &Value| {
        let Some(servers) = within(layer, &["config", "mcp_servers"]) else {
            return true;
        };
        let Some(map) = servers.as_object() else {
            return false;
        };
        if map.is_empty() {
            return true;
        }
        let Some(server) = servers.get("kestrel") else {
            return false;
        };
        map.len() == 1 && is_our_server(server, command)
    };
    if !valid(configuration) {
        return false;
    }
    let layers = items(configuration, "layers");
    let used = |layer: &Value| {
        let kind = within(layer, &["name", "type"]).and_then(Value::as_str);
        let kind = kind.unwrap_or_default();
        let blank = layer.get("config").and_then(Value::as_object);
        let blank = blank.is_some_and(Object::is_empty);
        let off = layer.get("disabledReason").and_then(Value::as_str);
        off.is_some() || blank || USED_BY_CODEX.contains(&kind) && valid(layer)
    };
    !layers.is_empty() && layers.iter().all(used)
}

pub(super) fn is_fenced(settings: &Value, sandbox: &str, manner: Manner, scratch: &str) -> bool {
    let sandbox = settings.get(sandbox).unwrap_or(&Value::Null);
    let writable = items(sandbox, "writableRoots");
    let asked = member(settings, "approvalPolicy") == policy(manner);
    let person = member(settings, "approvalsReviewer") == PERSON;
    let profile = within(settings, &["activePermissionProfile", "id"]);
    let profile = profile.and_then(Value::as_str) == Some(PROFILE);
    let closed = member(sandbox, "type") == "workspaceWrite"
        && matches!(writable, [place] if place.as_str() == Some(scratch))
        && is_true(sandbox, "excludeSlashTmp")
        && sandbox.get("networkAccess") == Some(&Value::Bool(false));
    asked && person && profile && closed
}
