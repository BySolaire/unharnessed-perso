use crate::{
    access::Access,
    cli::{Launch, Link},
};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};
#[derive(Clone, Debug)]
pub struct Saved {
    pub id: String,
    pub file: PathBuf,
    pub title: String,
    pub date: String,
}
fn saved(v: &Value, dir: &std::path::Path) -> Option<Saved> {
    if std::path::Path::new(v["cwd"].as_str()?) != dir {
        return None;
    }
    let file = PathBuf::from(v["_meta"]["unharnessed"]["path"].as_str()?);
    if !file.is_absolute() {
        return None;
    }
    Some(Saved {
        id: v["sessionId"].as_str()?.into(),
        file,
        title: v["title"]
            .as_str()
            .unwrap_or("Sans titre")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        date: v["updatedAt"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(10)
            .collect(),
    })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Success,
    Cancelled,
    Limit,
    Refused,
    Failed,
    Unknown,
    Setting,
}
impl End {
    pub fn from_reason(reason: &str) -> Self {
        match reason {
            "end_turn" => Self::Success,
            "cancelled" => Self::Cancelled,
            "refusal" => Self::Refused,
            "max_tokens" | "max_turn_requests" => Self::Limit,
            _ => Self::Unknown,
        }
    }
    pub fn caption(self) -> &'static str {
        match self {
            Self::Success => "Terminé",
            Self::Cancelled => "Interrompu",
            Self::Limit => "Limite atteinte",
            Self::Refused => "Refusé",
            Self::Failed => "Échec",
            Self::Unknown => "Fin non confirmée",
            Self::Setting => "Réglage",
        }
    }
}
#[derive(Default, Debug)]
pub struct Usage {
    pub context: Option<(u64, u64)>,
    pub cost: Option<f64>,
    pub billed: bool,
    pub cached: u64,
    pub reusable: u64,
    pub saved: f64,
    pub compacting: bool,
}
impl Usage {
    fn parse(u: &Value) -> Self {
        Self {
            context: u["tokens"]
                .as_u64()
                .zip(u["window"].as_u64())
                .filter(|(_, n)| *n > 0),
            cost: u["cost"].as_f64().filter(|x| *x >= 0.),
            billed: u["billed"] == true,
            cached: u["cacheReused"].as_u64().unwrap_or_default(),
            reusable: u["cacheReusable"].as_u64().unwrap_or_default(),
            saved: u["cacheSaved"].as_f64().unwrap_or_default(),
            compacting: u["compacting"] == true,
        }
    }
}
/// ACP replaces the complete plan on each update. Unknown states are not
/// interpreted as successful steps.
#[derive(Clone, Copy, PartialEq, Eq, serde::Deserialize, Debug)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Pending,
    InProgress,
    Completed,
}
#[derive(serde::Deserialize, Debug)]
pub struct Step {
    pub content: String,
    pub status: StepStatus,
}
pub enum Event {
    Plan(Vec<Step>),
    Review(crate::turn::Report),
    Permission(crate::permission::Question),
    Thinking(bool),
    Thought(String, Option<String>),
    Kernel(Value),
    Tail(String, String),
    Call(String, String, String),
    Progress(String, String, String),
    Commands(Vec<(String, String)>),
    Usage(Usage),
    ReplayEnd(String, String),
    History(Result<Vec<Saved>, String>),
    User(String),
    /// A picture of the user message being replayed.
    Picture(PathBuf),
    /// Answer to `Input::Steer`: accepted, or the turn was already over.
    Steered(u64, bool),
    /// The oldest accepted message has just been given to the model.
    SteerRead,
    Ready(Value, String, Option<PathBuf>),
    Config(Value),
    Text(String, Option<String>),
    Tool(String),
    /// The provider or the CLI refused the turn.
    Fault(String),
    Done(End),
    Error(String),
}
pub enum Input {
    Preferences(crate::preferences::Call),
    CancelLogin,
    Decision(u64, bool),
    Tail(String),
    List,
    Ask(Vec<Value>),
    /// Give a message to the running turn, without stopping it.
    Steer(u64, Vec<Value>),
    Set(String, String),
    Cancel,
    Packet(Value),
    Closed,
    Exit,
}
pub struct Agent {
    pub tx: Sender<Input>,
    pub rx: Receiver<Event>,
}
impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.tx.send(Input::Exit);
    }
}
impl Agent {
    /// A restored tab must never launch a process before the user chooses it.
    pub fn dormant() -> Self {
        Self {
            tx: mpsc::channel().0,
            rx: mpsc::channel().1,
        }
    }

    pub fn start(dir: PathBuf, resume: Option<Saved>, access: Access) -> Self {
        let launch = Launch {
            resume,
            access,
            instructions: crate::pill::GUIDE.into(),
            ..Default::default()
        };
        Self::spawn(dir, launch, Mode::Owner)
    }
    pub fn control(dir: PathBuf) -> Self {
        Self::spawn(dir, Launch::default(), Mode::Control)
    }
    /// A participant of a conversation whose transcript belongs to this app.
    pub fn join(dir: PathBuf, launch: Launch) -> Self {
        Self::spawn(dir, launch, Mode::Guest)
    }
    fn spawn(dir: PathBuf, launch: Launch, mode: Mode) -> Self {
        let (tx, commands) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        let reader = tx.clone();
        thread::spawn(move || {
            if let Err(e) = serve(dir, launch, commands, reader, &events, mode) {
                let _ = events.send(Event::Error(e.to_string()));
            }
        });
        Self { tx, rx }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// The CLI replays its own transcript.
    Owner,
    /// The app owns the transcript: a replay would duplicate it.
    Guest,
    /// Settings only, without a session.
    Control,
}
/// "Internal error" alone hides the reason given by the provider.
fn reason(error: &Value) -> String {
    let short = error["message"].as_str().unwrap_or("Erreur ACP");
    match error["data"]["details"].as_str() {
        Some(d) => d
            .trim_start_matches("unharnessed turn failed: ")
            .chars()
            .take(600)
            .collect(),
        None => short.to_owned(),
    }
}
fn process(dir: &Path, launch: &Launch) -> Result<Command, &'static str> {
    let binary = crate::setup::binary().ok_or("CLI absent · ouvre le guide de configuration")?;
    let mut command = launch.access.command(&binary, dir)?;
    crate::engine::isolate(&mut command, &binary);
    #[cfg(test)]
    if dir.join(".fixture-agent").is_dir() {
        command
            .env("UNHARNESSED_AGENT_DIR", dir.join(".fixture-agent"))
            .arg("--offline")
            .arg("--session-dir")
            .arg(dir.join(".fixture-agent/sessions"));
    }
    command.args(launch.arguments());
    Ok(command)
}
/// A process of its own for one exchange with the CLI, outside of any thread.
/// It blocks: never on the thread of the interface.
struct Errand {
    link: Link,
    rx: Receiver<Input>,
    serial: u64,
}
impl Errand {
    fn start(command: Command, dir: &Path) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let link = Link::open(command, dir, tx).map_err(|e| e.to_string())?;
        let mut errand = Self {
            link,
            rx,
            serial: 0,
        };
        errand.call(
            "initialize",
            json!({"protocolVersion":1,"clientCapabilities":{}}),
        )?;
        Ok(errand)
    }
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.serial += 1;
        let id = self.serial;
        self.link
            .write(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .map_err(|e| e.to_string())?;
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(Input::Packet(v)) if v["id"] == id => {
                    return match v.get("error") {
                        Some(e) => Err(reason(e)),
                        None => Ok(v["result"].clone()),
                    };
                }
                Ok(Input::Packet(_)) => {}
                Ok(_) => return Err("Connexion au CLI interrompue".into()),
                Err(_) => return Err("Le CLI n’a pas répondu.".into()),
            }
        }
    }
}
/// Copy a saved session into `dir`. The source is only read.
pub fn fork(source: &Path, dir: &Path, access: Access) -> Result<Saved, String> {
    let launch = Launch {
        access,
        ..Default::default()
    };
    let mut command = process(dir, &launch)?;
    command.arg("--fork").arg(source);
    let mut errand = Errand::start(command, dir)?;
    let made = errand.call("session/new", json!({"cwd":dir,"mcpServers":[]}))?;
    let saved = &made["_meta"]["unharnessed"]["saved"];
    let (Some(id), Some(file)) = (saved["sessionId"].as_str(), saved["path"].as_str()) else {
        return Err("Le CLI n’a pas enregistré la copie.".into());
    };
    Ok(Saved {
        id: id.into(),
        file: file.into(),
        title: String::new(),
        date: String::new(),
    })
}
/// Erase saved sessions, through the CLI that owns them.
pub fn erase(ids: &[String]) -> Result<(), String> {
    let dir = crate::sys::home().unwrap_or_else(std::env::temp_dir);
    erase_in(&dir, ids)
}
fn erase_in(dir: &Path, ids: &[String]) -> Result<(), String> {
    let mut errand = Errand::start(process(dir, &Launch::default())?, dir)?;
    for id in ids {
        let mut tries = 0;
        while let Err(why) = errand.call("_unharnessed/sessions/delete", json!({"sessionId":id})) {
            // Never saved, or already gone.
            if why.starts_with("No saved conversation") {
                break;
            }
            // The agent that has just been stopped can hold it a little longer.
            tries += 1;
            if tries > 12 {
                return Err(why);
            }
            thread::sleep(Duration::from_millis(250));
        }
    }
    Ok(())
}
fn serve(
    dir: PathBuf,
    launch: Launch,
    commands: Receiver<Input>,
    reader: Sender<Input>,
    events: &Sender<Event>,
    mode: Mode,
) -> Result<(), Box<dyn std::error::Error>> {
    let control = mode == Mode::Control;
    let resume = launch.resume.clone();
    let mut command = process(&dir, &launch)?;
    if let Some(r) = &resume {
        command.arg("--resume").arg(&r.file);
    }
    let mut link = Link::open(command, &dir, reader)?;
    let mut write = |v: Value| link.write(v);
    write(
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"clientCapabilities":{}}}),
    )?;
    let mut ready = mode != Mode::Guest;
    let mut session = String::new();
    let mut id = 2;
    let mut request: Option<crate::permission::Pending> = None;
    let mut serial = 0u64;
    let mut cancelling = false;
    let mut pending = None;
    let mut prefs = crate::preferences::Router::default();
    // ACP initialization is a barrier. In particular, a fresh settings agent
    // receives its first catalog request before the reader has delivered id 1.
    let mut initialized = false;
    let mut deferred = Vec::new();
    let mut blocked = false;
    let mut before = None;
    // The CLI only accepts a message for a turn it names itself.
    let mut turn: Option<u64> = None;
    let mut early: Vec<(u64, Vec<Value>)> = vec![];
    let finish_review =
        |snapshot: &mut Option<crate::turn::Snapshot>| -> Result<(), mpsc::SendError<Event>> {
            if let Some(start) = snapshot.take() {
                events.send(Event::Review(start.compare(crate::turn::capture(&dir))))?;
            }
            Ok(())
        };
    for cmd in commands {
        match cmd {
            Input::Exit => break,
            Input::Preferences(call) => {
                if !initialized {
                    deferred.push(call);
                    continue;
                }
                write(prefs.frame(call))?;
            }
            Input::CancelLogin => write(
                json!({"jsonrpc":"2.0","method":"_unharnessed/providers/login_cancel","params":{}}),
            )?,
            Input::Tail(handle) => write(
                json!({"jsonrpc":"2.0","id":format!("tail:{handle}"),"method":"_unharnessed/kernel/tail","params":{"sessionId":session,"id":handle,"lines":60}}),
            )?,
            Input::List => write(
                json!({"jsonrpc":"2.0","id":"history","method":"session/list","params":{"cwd":dir}}),
            )?,
            Input::Set(key, value) => {
                id += 1;
                pending = Some((id, false));
                write(
                    json!({"jsonrpc":"2.0","id":id,"method":"session/set_config_option","params":{"sessionId":session,"configId":key,"value":value}}),
                )?
            }
            Input::Closed => return Err("Connexion au CLI interrompue".into()),
            Input::Ask(blocks) => {
                before = Some(crate::turn::capture(&dir));
                id += 1;
                pending = Some((id, true));
                turn = None;
                blocked = false;
                cancelling = false;
                write(
                    json!({"jsonrpc":"2.0","id":id,"method":"session/prompt","params":{"sessionId":session,"prompt":blocks}}),
                )?
            }
            Input::Steer(token, blocks) => match turn {
                _ if cancelling || !pending.is_some_and(|(_, ask)| ask) => {
                    events.send(Event::Steered(token, false))?
                }
                Some(n) => write(steer(&session, n, token, blocks))?,
                None => early.push((token, blocks)),
            },
            Input::Decision(token, yes) => {
                if request.as_ref().is_some_and(|r| r.token == token) {
                    let r = request.take().unwrap();
                    blocked |= !yes;
                    write(r.answer(yes))?;
                    events.send(Event::Tool(
                        if yes {
                            "Action autorisée une fois"
                        } else {
                            "Action refusée"
                        }
                        .into(),
                    ))?;
                }
            }
            Input::Cancel => {
                cancelling = true;
                if let Some(r) = request.take() {
                    write(r.answer(false))?;
                }
                write(
                    json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":session}}),
                )?
            }
            Input::Packet(v) => {
                if prefs.route(&v) {
                    continue;
                }
                if v["method"] == "_unharnessed/kernel/changed" {
                    events.send(Event::Kernel(v["params"].clone()))?;
                    continue;
                }
                if let Some(handle) = v["id"].as_str().and_then(|i| i.strip_prefix("tail:")) {
                    let text = match &v["result"]["tail"] {
                        Value::String(t) => t.clone(),
                        Value::Array(lines) => lines
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("\n"),
                        _ => v["error"]["message"]
                            .as_str()
                            .unwrap_or("Sortie indisponible")
                            .into(),
                    };
                    events.send(Event::Tail(handle.into(), text))?;
                    continue;
                }

                if let Some(method) = v["method"].as_str() {
                    if !v["id"].is_null() {
                        let answer = if method == "session/request_permission" {
                            serial += 1;
                            if !cancelling
                                && request.is_none()
                                && pending.is_some_and(|(_, ask)| ask)
                            {
                                if let Some((r, q)) =
                                    crate::permission::Pending::parse(&v, &session, serial)
                                {
                                    request = Some(r);
                                    events.send(Event::Permission(q))?;
                                    continue;
                                }
                            }
                            blocked = true;
                            events.send(Event::Tool(
                                "Autorisation requise · action refusée".into(),
                            ))?;
                            json!({"jsonrpc":"2.0","id":v["id"],"result":{"outcome":{"outcome":"cancelled"}}})
                        } else {
                            json!({"jsonrpc":"2.0","id":v["id"],"error":{"code":-32601,"message":"Unsupported"}})
                        };
                        write(answer)?;
                    } else if method == "session/update" {
                        let update = &v["params"]["update"];
                        let meta = &update["_meta"]["unharnessed"];
                        match meta["turnStart"]["origin"].as_str() {
                            Some("prompt") if pending.is_some_and(|(_, ask)| ask) => {
                                turn = meta["promptTurnId"].as_u64();
                                for (token, blocks) in early.drain(..) {
                                    let n = turn.unwrap_or_default();
                                    write(steer(&session, n, token, blocks))?;
                                }
                            }
                            Some("steer") => events.send(Event::SteerRead)?,
                            _ => {}
                        }
                        if ready
                            && update["sessionUpdate"] == "user_message_chunk"
                            && let Some(data) = update["content"]["data"].as_str()
                        {
                            let mime = update["content"]["mimeType"].as_str().unwrap_or("");
                            if let Some(path) = crate::pictures::received(data, mime) {
                                events.send(Event::Picture(path))?;
                            }
                            continue;
                        }
                        if meta["outcome"] == "error" || meta["command"]["severity"] == "error" {
                            blocked = true;
                        }
                        if let Some(e) = decode(&v["params"]["update"])
                            && (ready || matches!(e, Event::Commands(_) | Event::Usage(_)))
                        {
                            events.send(e)?;
                        }
                    }
                    continue;
                }
                if let Some(token) = v["id"].as_str().and_then(|i| i.strip_prefix("steer:")) {
                    if let Ok(token) = token.parse() {
                        events.send(Event::Steered(token, v.get("error").is_none()))?;
                    }
                    continue;
                }
                if v["id"] == "history" {
                    let rows = v["result"]["sessions"]
                        .as_array()
                        .map(|list| list.iter().filter_map(|row| saved(row, &dir)).collect())
                        .ok_or_else(|| {
                            v["error"]["message"]
                                .as_str()
                                .unwrap_or("Historique indisponible")
                                .to_owned()
                        });
                    events.send(Event::History(rows))?;
                    continue;
                }
                if pending.is_some_and(|(key, _)| v["id"] == key) {
                    turn = None;
                    for (token, _) in early.drain(..) {
                        events.send(Event::Steered(token, false))?;
                    }
                    if let Some(r) = request.take() {
                        blocked = true;
                        write(r.answer(false))?;
                    }
                }
                if let Some(e) = v.get("error") {
                    if let Some((_, ask)) = pending.filter(|(n, _)| v["id"] == *n) {
                        pending = None;
                        let why = reason(e);
                        events.send(if ask {
                            Event::Fault(why)
                        } else {
                            Event::Tool(why)
                        })?;
                        if ask {
                            finish_review(&mut before)?;
                        }
                        events.send(Event::Done(if ask { End::Failed } else { End::Setting }))?;
                        continue;
                    }
                    return Err(reason(e).into());
                }
                if v["id"].as_u64() == Some(1) && !initialized {
                    initialized = true;
                    for call in deferred.drain(..) {
                        write(prefs.frame(call))?;
                    }
                }
                match v["id"].as_u64() {
                    Some(1) if control => {
                        events.send(Event::Ready(Value::Null, String::new(), None))?
                    }
                    Some(1) if resume.is_some() => write(
                        json!({"jsonrpc":"2.0","id":2,"method":"session/load","params":{"cwd":dir,"sessionId":resume.as_ref().unwrap().id,"mcpServers":[]}}),
                    )?,
                    Some(1) => write(
                        json!({"jsonrpc":"2.0","id":2,"method":"session/new","params":{"cwd":dir,"mcpServers":[]}}),
                    )?,
                    Some(2) => {
                        session = v["result"]["sessionId"]
                            .as_str()
                            .ok_or("Session ACP absente")?
                            .into();
                        ready = true;
                        events.send(Event::Ready(
                            v["result"]["configOptions"].clone(),
                            v["result"]["_meta"]["unharnessed"]["saved"]["sessionId"]
                                .as_str()
                                .unwrap_or(&session)
                                .to_string(),
                            v["result"]["_meta"]["unharnessed"]["saved"]["path"]
                                .as_str()
                                .map(PathBuf::from)
                                .filter(|p| p.is_absolute()),
                        ))?
                    }
                    Some(n) if pending.is_some_and(|(key, _)| key == n) => {
                        let (_, ask) = pending.take().unwrap();
                        if let Some(opts) = v["result"].get("configOptions") {
                            events.send(Event::Config(opts.clone()))?;
                        }
                        let mut end = if ask {
                            End::from_reason(v["result"]["stopReason"].as_str().unwrap_or_default())
                        } else {
                            End::Setting
                        };
                        if end == End::Success && blocked {
                            end = End::Failed;
                        }
                        if ask {
                            finish_review(&mut before)?;
                        }
                        events.send(Event::Done(end))?
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(())
}
fn steer(session: &str, turn: u64, token: u64, blocks: Vec<Value>) -> Value {
    json!({"jsonrpc":"2.0","id":format!("steer:{token}"),"method":"_unharnessed/session/steer",
        "params":{"sessionId":session,"turn":turn,"prompt":blocks}})
}
fn tool_output(u: &Value) -> String {
    let mut parts: Vec<String> = u["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| b["content"]["text"].as_str().map(str::to_owned))
        .collect();
    if let Some(meta) = u.pointer("/_meta/unharnessed/ipython") {
        if let Some(name) = meta["errorEname"].as_str() {
            if !parts.iter().any(|s| s.contains(name)) {
                parts.insert(0, name.to_owned())
            }
        }
        if let Some(count) = meta["diffCount"].as_u64().filter(|n| *n > 0) {
            parts.push(format!("Diffs affichés : {count}"))
        }
        for item in meta["attachments"].as_array().into_iter().flatten() {
            let name = item["path"].as_str().unwrap_or("Pièce jointe");
            let mime = item["mimeType"].as_str().unwrap_or("fichier");
            parts.push(format!("{name} · {mime}"));
        }
    }
    parts.join("\n")
}
fn message_id(u: &Value) -> Option<String> {
    u["messageId"].as_str().map(str::to_owned)
}
fn decode(u: &Value) -> Option<Event> {
    match u["sessionUpdate"].as_str()? {
        "plan" => {
            let entries = u.get("entries")?.as_array()?;
            if entries.len() > 256 {
                return None;
            }
            let plan: Vec<Step> = entries
                .iter()
                .map(|v| serde_json::from_value(v.clone()))
                .collect::<Result<_, _>>()
                .ok()?;
            if plan
                .iter()
                .any(|e| e.content.trim().is_empty() || e.content.len() > 8192)
            {
                return None;
            }
            Some(Event::Plan(plan))
        }
        "config_option_update" => Some(Event::Config(u["configOptions"].clone())),
        "available_commands_update" => Some(Event::Commands(
            u["availableCommands"]
                .as_array()?
                .iter()
                .filter_map(|v| {
                    Some((
                        format!("/{}", v["name"].as_str()?),
                        v["description"].as_str().unwrap_or("").into(),
                    ))
                })
                .collect(),
        )),
        "session_info_update" => {
            if let Some(state) = u
                .pointer("/_meta/unharnessed/thinking/state")
                .and_then(Value::as_str)
            {
                return match state {
                    "start" => Some(Event::Thinking(true)),
                    "end" => Some(Event::Thinking(false)),
                    _ => None,
                };
            }
            let meta = u.pointer("/_meta/unharnessed")?;
            if let Some(end) = meta.get("turnEnd") {
                return Some(Event::ReplayEnd(
                    end["state"].as_str()?.into(),
                    end["error"].as_str().unwrap_or_default().into(),
                ));
            }
            if let Some(msg) = meta["command"]["text"].as_str() {
                return Some(Event::Tool(msg.to_owned()));
            }
            if meta["outputLimit"] == true {
                return Some(Event::Tool(
                    "Limite de sortie atteinte · poursuite de la réponse".into(),
                ));
            }
            if let Some(n) = meta["compaction"]["tokensBefore"].as_u64() {
                return Some(Event::Tool(format!(
                    "Contexte condensé · {n} tokens avant résumé"
                )));
            }
            Some(Event::Usage(Usage::parse(meta.get("usage")?)))
        }
        "user_message_chunk" => Some(Event::User(u["content"]["text"].as_str()?.into())),
        "agent_thought_chunk" => Some(Event::Thought(
            u["content"]["text"].as_str()?.into(),
            message_id(u),
        )),
        "agent_message_chunk" => Some(Event::Text(
            u["content"]["text"].as_str()?.into(),
            message_id(u),
        )),
        "tool_call" => Some(Event::Call(
            u["toolCallId"].as_str()?.into(),
            u["title"].as_str().unwrap_or("Outil").into(),
            match &u["rawInput"] {
                Value::Null => String::new(),
                v if u["title"] == "Python cell" => v["code"].as_str().unwrap_or_default().into(),
                Value::String(s) => s.clone(),
                v => serde_json::to_string_pretty(v).unwrap_or_default(),
            },
        )),
        "tool_call_update" => Some(Event::Progress(
            u["toolCallId"].as_str()?.into(),
            u["status"].as_str().unwrap_or_default().into(),
            tool_output(u),
        )),
        _ => None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plan_snapshots_are_all_or_nothing() {
        let packet = |entries: Value| json!({"sessionUpdate":"plan","entries":entries});
        let Some(Event::Plan(p)) = decode(&packet(
            json!([{"status":"completed","content":"Étudier"},{"status":"in_progress","content":"Coder"},{"status":"pending","content":"Tester"}]),
        )) else {
            panic!()
        };
        assert_eq!(p[1].status, StepStatus::InProgress);
        assert!(decode(&packet(json!([{"status":"completed","content":"Valide"},{"status":"unknown","content":"Test"}]))).is_none());
        assert!(matches!(decode(&packet(json!([]))),Some(Event::Plan(p)) if p.is_empty()));
    }
    #[test]
    fn provider_errors_are_shown() {
        let e = json!({"message":"Internal error","data":{"details":"unharnessed turn failed: 429 quota"}});
        assert_eq!(reason(&e), "429 quota");
        assert_eq!(
            reason(&json!({"message":"Session inconnue"})),
            "Session inconnue"
        );
    }
    #[test]
    fn usage_and_outcomes() {
        let u = json!({"sessionUpdate":"session_info_update","_meta":{"unharnessed":{"usage":{"tokens":132,"window":500,"cost":0.016,"billed":true,"cacheReused":90}}}});
        let Some(Event::Usage(v)) = decode(&u) else {
            panic!()
        };
        assert_eq!(v.context, Some((132, 500)));
        assert!(v.billed);
        assert_eq!(v.cost, Some(0.016));
        assert_eq!(v.cached, 90);
        assert_eq!(End::from_reason("end_turn"), End::Success);
        for r in [
            "refusal",
            "cancelled",
            "max_turn_requests",
            "max_tokens",
            "",
            "error",
        ] {
            assert_ne!(End::from_reason(r), End::Success);
        }
    }
    #[test]
    fn cells() {
        let call = decode(
            &json!({"sessionUpdate":"tool_call","toolCallId":"a","title":"Python cell","rawInput":{"code":"print(42)"}}),
        );
        assert!(matches!(call,Some(Event::Call(id,_,src)) if id=="a" && src=="print(42)"));
        let result = decode(
            &json!({"sessionUpdate":"tool_call_update","toolCallId":"a","status":"completed","content":[{"content":{"type":"text","text":"42"}}]}),
        );
        assert!(
            matches!(result,Some(Event::Progress(id,status,out)) if id=="a" && status=="completed" && out=="42")
        );
    }
    #[test]
    fn phase() {
        for (state, expected) in [("start", true), ("end", false)] {
            let packet = json!({"sessionUpdate":"session_info_update","_meta":{"unharnessed":{"thinking":{"state":state}}}});
            assert!(matches!(decode(&packet),Some(Event::Thinking(v)) if v==expected));
        }
    }
    #[test]
    fn chunks() {
        assert!(
            matches!(decode(&json!({"sessionUpdate":"agent_message_chunk","content":{"text":"ça"}})),Some(Event::Text(t,None)) if t=="ça")
        );
        assert!(
            matches!(decode(&json!({"sessionUpdate":"agent_message_chunk","messageId":"m1","content":{"text":"ça"}})),Some(Event::Text(_,Some(id))) if id=="m1")
        );
    }
    #[test]
    #[ignore]
    fn handshake() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(temp.path().join(".fixture-agent/sessions")).unwrap();
        let a = Agent::start(crate::sys::real(temp.path()), None, Access::Full);
        match a
            .rx
            .recv_timeout(std::time::Duration::from_secs(12))
            .unwrap()
        {
            Event::Ready(opts, _, _) => {
                assert!(opts.as_array().unwrap().iter().any(|o| o["id"] == "model"
                    && o["options"].as_array().is_some_and(|v| !v.is_empty())))
            }
            Event::Error(s) => panic!("{s}"),
            _ => panic!(),
        }
    }

    #[test]
    #[ignore]
    fn replay() {
        let temp = tempfile::tempdir().unwrap();
        let dir = crate::sys::real(temp.path());
        let sessions = dir.join(".fixture-agent/sessions");
        std::fs::create_dir_all(&sessions).unwrap();
        let id = "12345678-1234-4321-8123-123456789012";
        let ts = "2026-01-01T12:00:00.000Z";
        let header = json!({"type":"session","version":3,"id":id,"timestamp":ts,"cwd":dir});
        let user = json!({"type":"message","id":"aa11bb22","parentId":null,"timestamp":ts,"message":{"role":"user","content":"Bonjour Atelier","timestamp":1767268800000i64}});
        std::fs::write(
            sessions.join(format!("{id}.jsonl")),
            format!("{header}\n{user}\n"),
        )
        .unwrap();
        let next = |a: &Agent| match a
            .rx
            .recv_timeout(std::time::Duration::from_secs(8))
            .unwrap()
        {
            Event::Error(s) => panic!("{s}"),
            e => e,
        };
        let first = Agent::start(dir.clone(), None, Access::Full);
        assert!(matches!(next(&first), Event::Ready(..)));
        first.tx.send(Input::List).unwrap();
        let mut rows = loop {
            match next(&first) {
                Event::History(r) => break r.unwrap(),
                Event::Commands(v) => assert!(!v.is_empty()),
                // Without an account, the options are sent again once they are known.
                Event::Kernel(_) | Event::Usage(_) | Event::Config(_) => {}
                _ => panic!("history"),
            }
        };
        assert_eq!(rows.len(), 1);
        let row = rows.pop().unwrap();
        assert_eq!(row.id, id);
        drop(first);
        let transcript = row.file.clone();
        let original = std::fs::read(&transcript).unwrap();
        let second = Agent::start(dir, Some(row), Access::Full);
        let mut found = false;
        loop {
            match next(&second) {
                Event::User(s) => found = s == "Bonjour Atelier",
                Event::Ready(_, saved, file) => {
                    assert!(file.is_some_and(|p| p.starts_with(&sessions)));
                    assert_eq!(saved, id);
                    break;
                }
                _ => {}
            }
        }
        assert!(found);
        assert_eq!(std::fs::read(&transcript).unwrap(), original);
        // A copy is made while the source is in use, and lives on its own.
        let dir = crate::sys::real(temp.path());
        let copy = fork(&transcript, &dir, Access::Full).unwrap();
        assert_ne!(copy.id, id);
        assert!(
            std::fs::read_to_string(&copy.file)
                .unwrap()
                .contains("Bonjour Atelier")
        );
        assert_eq!(std::fs::read(&transcript).unwrap(), original);
        drop(second);
        erase_in(&dir, &[id.into(), "unknown".into()]).unwrap();
        assert!(!transcript.exists() && copy.file.exists());
    }
}
