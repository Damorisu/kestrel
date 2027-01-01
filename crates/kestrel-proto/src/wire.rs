use crate::{Call, News, Overview, Read, Refusal, Reply, Timeline, object, read_id, text};
use kestrel_json::{
    Limits, Value, parse_with,
    rpc::{self, Id, Message},
    to_string,
};

pub const MAX_REQUEST: usize = 64 << 10;
pub const MAX_TOOL_REQUEST: usize = 640 << 10;
pub const MAX_LONG_REQUEST: usize = 384 << 10;
pub const MAX_REPLY: usize = 18 << 20;
const MAX_DEPTH: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    Answer(Id, Value),
    Refused(Option<Id>, Refusal),
    News(News),
}

fn write(message: &Message) -> String {
    let mut line = to_string(&rpc::encode(message, rpc::Mode::Strict)).unwrap_or_default();
    line.push('\n');
    line
}

fn read(line: &[u8], max_bytes: usize) -> Option<Message> {
    let limits = Limits {
        max_depth: MAX_DEPTH,
        max_bytes,
    };
    rpc::decode(parse_with(line, &limits).ok()?, rpc::Mode::Strict).ok()
}

pub fn request(id: Id, call: &Call) -> String {
    write(&Message::Request {
        id,
        method: call.method().into(),
        params: call.encode(),
    })
}

pub fn read_request(line: &[u8]) -> Option<(Id, Read<Call>)> {
    let Message::Request { id, method, params } = read(line, MAX_TOOL_REQUEST)? else {
        return None;
    };
    let params = params.unwrap_or(Value::Null);
    let longest = match method.as_str() {
        "tool.call" => MAX_TOOL_REQUEST,
        "agent.run" | "agent.say" if params.get("attached").is_some() => MAX_LONG_REQUEST,
        _ => MAX_REQUEST,
    };
    if line.len() > longest {
        return None;
    }
    Some((id, Call::decode(&method, &params)))
}

pub fn answer(id: Option<Id>, result: &Read<Reply>) -> String {
    write(&match (id, result) {
        (Some(id), Ok(reply)) => Message::Response {
            id,
            result: reply.encode(),
        },
        (id, result) => Message::ErrorResponse {
            id,
            error: result.as_ref().err().unwrap_or(&Refusal::Invalid).encode(),
        },
    })
}

pub fn notice(news: &News) -> String {
    let (method, params) = match news {
        News::Overview(overview) => ("overview", Some(overview.encode())),
        News::Moments(id, timeline) => {
            let [first, moments] = timeline.encode();
            let id = ("id", text(id.to_string()));
            ("moments", Some(object([id, first, moments])))
        }
        News::Stopping => ("stopping", None),
    };
    write(&Message::Notification {
        method: method.into(),
        params,
    })
}

pub fn read_incoming(line: &[u8]) -> Option<Incoming> {
    Some(match read(line, MAX_REPLY)? {
        Message::Request { .. } => return None,
        Message::Response { id, result } => Incoming::Answer(id, result),
        Message::ErrorResponse { id, error } => Incoming::Refused(id, Refusal::decode(&error)),
        Message::Notification { method, params } => Incoming::News(match method.as_str() {
            "stopping" => News::Stopping,
            "overview" => News::Overview(Overview::decode(&params?).ok()?),
            "moments" => {
                let params = params?;
                let id = read_id(&params, "id").ok()?;
                News::Moments(id, Timeline::decode(&params).ok()?)
            }
            _ => return None,
        }),
    })
}
