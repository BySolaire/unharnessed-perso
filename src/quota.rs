//! What is left of the connected subscriptions. The CLI does not tell, so this is
//! the one place where the app reads its access tokens: each one goes to its own
//! provider only, and is never renewed, stored, or shown. Only the pace in the
//! card is worked out here; every other number comes from the provider.
use super::*;
mod hover;
mod tally;
mod watch;
pub use hover::Hover;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    process::Stdio,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
};
pub use watch::Relay;

const CLAUDE: &str = "anthropic";
const CHATGPT: &str = "openai-codex";
const GEMINI: &str = "google-antigravity";
const GROK: &str = "xai";
const KNOWN: [&str; 4] = [CLAUDE, CHATGPT, GEMINI, GROK];
/// Seconds between two readings: usually, after a turn, and when asked.
const CALM: u64 = 300;
const TURN: u64 = 60;
const ASKED: u64 = 10;
const LOW: f32 = 15.;
const HALF: f32 = 50.;
/// A plan rarely changes.
const PLAN: u64 = 6 * 3600;

/// One limit, over one period.
#[derive(Clone, Debug, PartialEq)]
struct Part {
    period: String,
    /// Set when the limit is about one model only.
    model: Option<String>,
    left: f32,
    resets: Option<u64>,
    /// Of the whole period, in seconds.
    length: Option<u64>,
}
impl Part {
    fn new(period: String, used: f64, resets: Option<u64>) -> Self {
        Self {
            period,
            model: None,
            left: (100. - used).clamp(0., 100.) as f32,
            resets,
            length: None,
        }
    }
    fn over_a(mut self, length: u64) -> Self {
        self.length = Some(length);
        self
    }
    fn name(&self) -> String {
        match &self.model {
            Some(m) => format!("{} · {m}", self.period),
            None => self.period.clone(),
        }
    }
    /// A period that has ended since says nothing about the current one.
    fn over(&self, now: u64) -> bool {
        self.resets.is_some_and(|t| t <= now)
    }
    /// Rounded down: never promise more than there is.
    fn share(&self) -> String {
        match self.left {
            l if l > 0. && l < 1. => "< 1 %".into(),
            l => format!("{} %", l.floor()),
        }
    }
    /// Alone, without a number beside it: the colour says it at a glance.
    fn tone(&self) -> u32 {
        match self.left {
            l if l < LOW => 0xf07a7a,
            l if l < HALF => 0xf5b82e,
            _ => 0x22c58b,
        }
    }
    fn ink(&self, usual: u32) -> u32 {
        if self.left < LOW { 0xf2a55c } else { usual }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Trouble {
    /// No subscription here: an API key, or nothing at all.
    Absent,
    /// Only the CLI renews a token, the next time it uses the account.
    Expired,
    /// Google only answers its own apps.
    Closed,
    Busy,
    Unreadable,
}
impl Trouble {
    fn text(self) -> &'static str {
        match self {
            Self::Absent => "",
            Self::Expired => "Quota lisible après le prochain message envoyé à ce compte.",
            Self::Closed => "Quota non communiqué : Google le réserve à ses propres apps.",
            Self::Busy => "Trop de demandes au fournisseur · nouvel essai dans quelques minutes.",
            Self::Unreadable => "Quota illisible pour le moment.",
        }
    }
}
/// A free reset of the limits, given by the provider.
#[derive(Clone, Debug, PartialEq)]
struct Reset {
    id: Option<String>,
    expires: Option<u64>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Redeem {
    Sending,
    Done,
    Nothing,
    Gone,
    Unsure,
}
impl Redeem {
    fn text(self) -> &'static str {
        match self {
            Self::Sending => "Envoi à ChatGPT…",
            Self::Done => "Limites réinitialisées.",
            Self::Nothing => "Rien à réinitialiser pour le moment.",
            Self::Gone => "Cette réinitialisation n’est plus disponible.",
            Self::Unsure => "Pas de confirmation de ChatGPT. Vérifie le quota avant de réessayer.",
        }
    }
}
#[derive(Debug, Default)]
struct Report {
    parts: Vec<Part>,
    /// Only when it was asked for, or comes with the rest.
    plan: Option<String>,
    resets: Vec<Reset>,
}
#[derive(Clone, Default)]
struct State {
    parts: Vec<Part>,
    plan: Option<String>,
    planned: u64,
    resets: Vec<Reset>,
    redeem: Option<Redeem>,
    /// When `parts` was read.
    read: u64,
    tried: u64,
    /// Not before this time.
    next: u64,
    busy: bool,
    trouble: Option<Trouble>,
}
impl State {
    /// The general limits drawn around the logo, the longest period outside.
    fn rings(&self) -> Vec<&Part> {
        let mut parts: Vec<_> = self.parts.iter().filter(|p| p.model.is_none()).collect();
        parts.sort_by_key(|p| std::cmp::Reverse(p.length));
        parts.truncate(2);
        parts
    }
}
static STATES: Mutex<BTreeMap<&'static str, State>> = Mutex::new(BTreeMap::new());
static NEWS: AtomicBool = AtomicBool::new(false);
/// Changes with the accounts: an answer about the previous one is dropped.
static ROUND: AtomicU64 = AtomicU64::new(0);

pub fn changed() -> bool {
    NEWS.swap(false, Relaxed)
}
fn state(id: &str) -> Option<State> {
    STATES.lock().ok()?.get(id).cloned()
}
/// An account was added, replaced or removed.
pub fn forget() {
    if let Ok(mut all) = STATES.lock() {
        ROUND.fetch_add(1, Relaxed);
        all.clear();
        NEWS.store(true, Relaxed);
    }
}
fn sooner(state: &mut State, wait: u64) {
    // A provider that asked for a pause gets it.
    if state.trouble != Some(Trouble::Busy) {
        state.next = state.next.min(state.tried + wait)
    }
}
/// The user asked for fresh numbers.
pub fn refresh() {
    if let Ok(mut all) = STATES.lock() {
        all.values_mut().for_each(|s| sooner(s, ASKED))
    }
}
/// A turn has just used this account.
fn spent(id: &str) {
    if let Ok(mut all) = STATES.lock()
        && let Some(s) = all.get_mut(id)
    {
        sooner(s, TURN)
    }
}
/// Called while the numbers are on screen: cheap, unless a reading is due.
fn want(id: &str) {
    let Some(id) = KNOWN.into_iter().find(|k| *k == id) else {
        return;
    };
    let now = pill::now();
    let (round, plan) = {
        let Ok(mut all) = STATES.lock() else { return };
        let s = all.entry(id).or_default();
        if s.busy || now < s.next {
            return;
        }
        s.busy = true;
        let plan = s.plan.is_none() || now > s.planned + PLAN;
        (ROUND.load(Relaxed), plan)
    };
    std::thread::spawn(move || {
        let result = read(id, now, plan);
        let Ok(mut all) = STATES.lock() else { return };
        if ROUND.load(Relaxed) != round {
            return;
        }
        let s = all.entry(id).or_default();
        settle(s, result, now);
        NEWS.store(true, Relaxed);
    });
}
fn settle(s: &mut State, result: Result<Report, Trouble>, now: u64) {
    s.busy = false;
    s.tried = now;
    // Without a valid token nothing was sent: look at the file again soon.
    s.next = now
        + match result {
            Err(Trouble::Expired) => ASKED,
            _ => CALM,
        };
    match result {
        Ok(report) => {
            s.parts = report.parts;
            s.resets = report.resets;
            if report.plan.is_some() {
                s.plan = report.plan;
                s.planned = now
            }
            s.read = now;
            s.trouble = None
        }
        Err(t) => {
            // The last numbers stay, with their time.
            if t == Trouble::Absent {
                s.parts.clear();
                s.resets.clear()
            }
            s.trouble = Some(t)
        }
    }
}

/// What a request to this provider needs to be accepted.
fn headers(id: &str, now: u64) -> Result<Vec<String>, Trouble> {
    let file = sys::home().ok_or(Trouble::Absent)?;
    let file = std::fs::read(file.join(".unharnessed").join("auth.json"));
    let all: Value = file
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or(Trouble::Absent)?;
    if id == GEMINI && all[id]["type"] == "oauth" {
        return Err(Trouble::Closed);
    }
    let token = token(&all[id], now)?;
    let mut headers = vec![format!("Authorization: Bearer {token}")];
    match id {
        CLAUDE => headers.push("anthropic-beta: oauth-2025-04-20".into()),
        CHATGPT => {
            let account = all[id]["accountId"].as_str().filter(|a| plain(a));
            headers.extend(account.map(|a| format!("chatgpt-account-id: {a}")))
        }
        _ => {}
    }
    Ok(headers)
}
fn read(id: &str, now: u64, plan: bool) -> Result<Report, Trouble> {
    let headers = headers(id, now)?;
    let get = |url: &str| ask(url, &headers, None);
    let mut report = Report::default();
    match id {
        CLAUDE => {
            report.parts = claude(&get("https://api.anthropic.com/api/oauth/usage")?);
            if plan && let Ok(v) = get("https://api.anthropic.com/api/oauth/profile") {
                report.plan = claude_plan(&v)
            }
        }
        CHATGPT => {
            let v = get("https://chatgpt.com/backend-api/wham/usage")?;
            report.parts = chatgpt(&v);
            report.plan = v["plan_type"].as_str().and_then(title);
            let count = v["rate_limit_reset_credits"]["available_count"].as_u64();
            if let Some(count) = count.filter(|n| *n > 0) {
                let list = get(RESETS).unwrap_or_default();
                report.resets = resets(&list, count as usize, now)
            }
        }
        GROK => {
            const FROM: &str = "https://cli-chat-proxy.grok.com/v1";
            report.parts = grok(&get(&format!("{FROM}/billing?format=credits"))?);
            if plan && let Ok(v) = get(&format!("{FROM}/user?include=subscription")) {
                report.plan = v["subscriptionTier"].as_str().and_then(title)
            }
        }
        _ => return Err(Trouble::Absent),
    }
    if report.parts.is_empty() {
        return Err(Trouble::Unreadable);
    }
    Ok(report)
}
const RESETS: &str = "https://chatgpt.com/backend-api/wham/rate-limit-reset-credits";
/// The request that has no clear answer yet. Sent again under the same name, it
/// cannot use a second reset.
static PENDING: Mutex<Option<(Option<String>, String)>> = Mutex::new(None);
/// Use one reset, for good. Only ever called by the second click on it.
fn redeem(credit: Option<String>) {
    {
        let Ok(mut all) = STATES.lock() else { return };
        let s = all.entry(CHATGPT).or_default();
        if s.redeem == Some(Redeem::Sending) {
            return;
        }
        s.redeem = Some(Redeem::Sending);
    }
    let round = ROUND.load(Relaxed);
    std::thread::spawn(move || {
        let result = consume(credit);
        let Ok(mut all) = STATES.lock() else { return };
        if ROUND.load(Relaxed) != round {
            return;
        }
        let s = all.entry(CHATGPT).or_default();
        s.redeem = Some(result);
        // The numbers have just changed.
        s.next = 0;
        NEWS.store(true, Relaxed);
    });
}
/// What the last request gave is shown until the card opens again.
fn forget_redeem() {
    if let Ok(mut all) = STATES.lock()
        && let Some(s) = all.get_mut(CHATGPT)
        && s.redeem != Some(Redeem::Sending)
    {
        s.redeem = None
    }
}
fn consume(credit: Option<String>) -> Redeem {
    let name = {
        let Ok(mut pending) = PENDING.lock() else {
            return Redeem::Unsure;
        };
        match &*pending {
            Some((same, name)) if *same == credit => name.clone(),
            _ => {
                let Some(name) = unique() else {
                    return Redeem::Unsure;
                };
                *pending = Some((credit.clone(), name.clone()));
                name
            }
        }
    };
    let Ok(headers) = headers(CHATGPT, pill::now()) else {
        return Redeem::Unsure;
    };
    let mut body = serde_json::json!({"redeem_request_id": name});
    if let Some(id) = credit {
        body["credit_id"] = id.into()
    }
    let result = match ask(&format!("{RESETS}/consume"), &headers, Some(&body)) {
        Ok(v) => outcome(&v),
        Err(_) => Redeem::Unsure,
    };
    if result != Redeem::Unsure
        && let Ok(mut pending) = PENDING.lock()
    {
        *pending = None
    }
    result
}
fn outcome(v: &Value) -> Redeem {
    match v["code"].as_str() {
        Some("reset" | "already_redeemed") => Redeem::Done,
        Some("nothing_to_reset") => Redeem::Nothing,
        Some("no_credit") => Redeem::Gone,
        _ => Redeem::Unsure,
    }
}
/// A random UUID, version 4.
fn unique() -> Option<String> {
    let mut b = [0u8; 16];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b).ok()?;
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let hex: String = b.iter().map(|b| format!("{b:02x}")).collect();
    let parts = [
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..],
    ];
    Some(parts.join("-"))
}
/// The access token of a subscription, while it is valid.
fn token(entry: &Value, now: u64) -> Result<&str, Trouble> {
    if entry["type"] != "oauth" {
        return Err(Trouble::Absent);
    }
    let token = entry["access"].as_str().filter(|t| plain(t));
    let token = token.ok_or(Trouble::Unreadable)?;
    if entry["expires"].as_u64().is_some_and(|t| t / 1000 <= now) {
        return Err(Trouble::Expired);
    }
    Ok(token)
}
/// Safe between quotes in the configuration of `curl`.
fn plain(s: &str) -> bool {
    let odd = |b: u8| !b.is_ascii_graphic() || matches!(b, b'"' | b'\\');
    !s.is_empty() && !s.bytes().any(odd)
}
/// Under the app's own name, and without following any redirection: the token
/// must not leave for another address.
fn ask(url: &str, headers: &[String], body: Option<&Value>) -> Result<Value, Trouble> {
    const CAP: u64 = 1 << 20;
    let mut child = sys::command(links::curl())
        .args(["-q", "-s", "--proto", "=https", "--max-time", "20"])
        .args(["-A", "Unharnessed-Perso", "-w", "\n%{http_code}"])
        .args(["--url", url, "-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Trouble::Unreadable)?;
    // Through the input: any program can list the arguments of another one.
    if let Some(mut pipe) = child.stdin.take() {
        let _ = pipe.write_all(config(headers, body).as_bytes());
    }
    let mut text = String::new();
    let out = child.stdout.take();
    let whole = out.is_some_and(|o| o.take(CAP).read_to_string(&mut text).is_ok());
    if text.len() as u64 == CAP {
        let _ = child.kill();
    }
    let done = child.wait().is_ok_and(|s| s.success());
    if !whole || !done {
        return Err(Trouble::Unreadable);
    }
    answer(&text)
}
/// With a body, `curl` sends a POST.
fn config(headers: &[String], body: Option<&Value>) -> String {
    let mut text: String = headers
        .iter()
        .map(|h| format!("header = \"{h}\"\n"))
        .collect();
    if let Some(body) = body {
        let body = body.to_string().replace('\\', "\\\\").replace('"', "\\\"");
        text.push_str("header = \"Content-Type: application/json\"\n");
        text.push_str(&format!("data = \"{body}\"\n"));
    }
    text
}
fn answer(text: &str) -> Result<Value, Trouble> {
    let (body, code) = text.rsplit_once('\n').ok_or(Trouble::Unreadable)?;
    match code {
        "200" => serde_json::from_str(body).map_err(|_| Trouble::Unreadable),
        "401" => Err(Trouble::Expired),
        "429" => Err(Trouble::Busy),
        _ => Err(Trouble::Unreadable),
    }
}

/// Only times in UTC: these providers send no other.
fn date(v: &Value) -> Option<u64> {
    let text = v.as_str()?;
    let utc = text.ends_with('Z') || text.ends_with("+00:00");
    utc.then(|| pill::iso(text)).flatten()
}
fn span(seconds: u64) -> String {
    match (seconds / 86_400, seconds / 3600) {
        (7, _) => "Semaine".into(),
        (28..=31, _) => "Mois".into(),
        (0, h) if h > 0 => format!("{h} h"),
        (0, _) => format!("{} min", seconds / 60),
        (d, _) => format!("{d} j"),
    }
}
/// A plan as the provider writes it: `prolite`, `GrokPro`, `plus`.
fn title(raw: &str) -> Option<String> {
    let raw = if raw == "prolite" { "pro_lite" } else { raw };
    let mut out = String::new();
    for c in raw.chars().take(32) {
        let new = out.is_empty() || out.ends_with(' ');
        match c {
            '_' | '-' | ' ' if !new => out.push(' '),
            c if new && c.is_alphanumeric() => out.extend(c.to_uppercase()),
            c if c.is_uppercase() => out.extend([' ', c]),
            c if c.is_alphanumeric() => out.push(c),
            _ => {}
        }
    }
    let out = out.trim_end();
    (!out.is_empty()).then(|| out.into())
}
/// Only the plan is kept: the same answer also holds a name and an address.
fn claude_plan(v: &Value) -> Option<String> {
    let v = &v["organization"];
    let tier = v["rate_limit_tier"].as_str().unwrap_or_default();
    if let Some(times) = tier.strip_prefix("default_claude_max_") {
        return title(&format!("max_{times}"));
    }
    title(v["organization_type"].as_str()?.strip_prefix("claude_")?)
}
/// The next to expire first. The list may be missing: the count is enough.
fn resets(v: &Value, count: usize, now: u64) -> Vec<Reset> {
    let one = |c: &Value| {
        let expires = date(&c["expires_at"]);
        let ready = c["status"] == "available" && expires.is_none_or(|t| t > now);
        ready.then(|| Reset {
            id: c["id"].as_str().map(str::to_owned),
            expires,
        })
    };
    let list = v["credits"].as_array().into_iter().flatten();
    let mut list: Vec<_> = list.filter_map(one).collect();
    list.sort_by_key(|r| r.expires.unwrap_or(u64::MAX));
    if v["credits"].is_null() {
        list.push(Reset {
            id: None,
            expires: None,
        })
    }
    list.truncate(count);
    list
}
const WEEK: u64 = 7 * 86_400;
fn claude(v: &Value) -> Vec<Part> {
    let one = |l: &Value| {
        let (period, length) = match l["group"].as_str()? {
            "session" => ("5 h", 5 * 3600),
            "weekly" => ("Semaine", WEEK),
            _ => return None,
        };
        let used = l["percent_precise"].as_f64().or(l["percent"].as_f64())?;
        let part = Part::new(period.into(), used, date(&l["resets_at"]));
        let mut part = part.over_a(length);
        if !l["scope"].is_null() {
            // A limit about something unknown is not the general one.
            part.model = Some(l["scope"]["model"]["display_name"].as_str()?.to_owned());
        }
        Some(part)
    };
    let list = v["limits"].as_array().into_iter().flatten();
    let parts: Vec<_> = list.filter_map(one).collect();
    if !parts.is_empty() {
        return parts;
    }
    [
        ("five_hour", "5 h", 5 * 3600),
        ("seven_day", "Semaine", WEEK),
    ]
    .into_iter()
    .filter_map(|(key, period, length)| {
        let used = v[key]["utilization"].as_f64()?;
        let part = Part::new(period.into(), used, date(&v[key]["resets_at"]));
        Some(part.over_a(length))
    })
    .collect()
}
fn chatgpt(v: &Value) -> Vec<Part> {
    let mut parts = vec![];
    let mut add = |limit: &Value, model: Option<&str>| {
        for key in ["primary_window", "secondary_window"] {
            let w = &limit[key];
            if let (Some(used), Some(time)) = (
                w["used_percent"].as_f64(),
                w["limit_window_seconds"].as_u64(),
            ) {
                let mut part = Part::new(span(time), used, w["reset_at"].as_u64()).over_a(time);
                part.model = model.map(str::to_owned);
                parts.push(part)
            }
        }
    };
    add(&v["rate_limit"], None);
    for extra in v["additional_rate_limits"].as_array().into_iter().flatten() {
        if let Some(name) = extra["limit_name"].as_str() {
            add(&extra["rate_limit"], Some(name))
        }
    }
    parts
}
fn grok(v: &Value) -> Vec<Part> {
    let c = &v["config"];
    let period = match c["currentPeriod"]["type"].as_str() {
        Some("USAGE_PERIOD_TYPE_WEEKLY") => "Semaine",
        Some("USAGE_PERIOD_TYPE_MONTHLY") => "Mois",
        _ => "Période",
    };
    let (start, end) = (
        date(&c["currentPeriod"]["start"]),
        date(&c["currentPeriod"]["end"]),
    );
    let used = c["creditUsagePercent"].as_f64();
    let part = used.map(|u| Part {
        length: start.zip(end).and_then(|(a, b)| b.checked_sub(a)),
        ..Part::new(period.into(), u, end)
    });
    part.into_iter().collect()
}

fn provider(model: &str) -> Option<(String, String)> {
    let [provider, model] = serde_json::from_str::<[String; 2]>(model).ok()?;
    Some((provider, model))
}
impl Chat {
    /// The numbers of this account are out of date.
    pub fn spent_quota(&self) {
        if let Some((id, _)) = provider(self.value("model")) {
            spent(&id)
        }
    }
}
impl Desk {
    /// The rings of the icon bar are always there, except during the first launch.
    /// Behind other apps, only the accounts of agents at work are followed.
    pub fn watch_quota(&self, front: bool) {
        if self.tour.is_some() {
            return;
        }
        if front {
            KNOWN.into_iter().for_each(want);
            return;
        }
        for c in self.chats.iter().filter(|c| c.run.start.is_some()) {
            if let Some((id, _)) = provider(c.value("model")) {
                want(&id)
            }
        }
    }
    /// One dial for each account with numbers, or that should have some.
    pub fn quota_dials(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let now = pill::now();
        let one = |id: &'static str| {
            let s = state(id)?;
            let silent = matches!(s.trouble, None | Some(Trouble::Absent | Trouble::Closed));
            if s.parts.is_empty() && silent {
                return None;
            }
            let logo = dial(id, &s, now)
                .on_hover(cx.listener(move |s, on: &bool, _, cx| s.quota_over(id, *on, false, cx)))
                .on_click(cx.listener(|s, _, w, cx| {
                    s.close_quota();
                    s.show_providers(w, cx)
                }));
            let card = self.quota_card(id, &s, now, cx);
            let dot = self.quota_dot(id, &s, now).then(|| {
                div()
                    .absolute()
                    .right_0()
                    .top_0()
                    .size(px(7.))
                    .rounded_full()
                    .bg(rgb(0xffbf89))
            });
            Some(div().relative().child(logo).children(dot).children(card))
        };
        KNOWN.into_iter().filter_map(one).collect()
    }
}
/// The logo, and around it what is left of the general limits.
fn dial(id: &'static str, s: &State, now: u64) -> Stateful<Div> {
    let rings = s.rings().into_iter();
    let mut rings: Vec<_> = rings
        .map(|p| match p.over(now) {
            true => (0., DIM),
            false => (p.left / 100., p.tone()),
        })
        .collect();
    if rings.is_empty() {
        rings.push((0., DIM))
    }
    row()
        .id(id)
        .relative()
        .size(px(35.))
        .justify_center()
        .flex_shrink_0()
        .cursor_pointer()
        .child(motion::surface(17.5, 0x272729, None))
        .children(rings.into_iter().enumerate().map(|(i, (left, ink))| {
            div()
                .id(("dial", i))
                .absolute()
                .inset_0()
                .child(ui::circle(15.5 - i as f32 * 3.5, 2., left, ink).size_full())
        }))
        .child(icons::provider(id, false).small(14.))
        .when(s.trouble.is_some(), |d| d.opacity(0.5))
}
fn bar(part: &Part, usual: u32) -> Div {
    div()
        .h(px(3.))
        .rounded_full()
        .bg(rgba(0xffffff1c))
        .child(motion::level(part.left / 100., part.ink(usual)))
}
/// Under an account, in the settings.
pub fn account(id: &str) -> Option<Div> {
    let s = state(id)?;
    let now = pill::now();
    let mut note = match s.trouble {
        Some(Trouble::Absent) => return None,
        Some(t) => t.text().to_owned(),
        None if s.parts.is_empty() => "Lecture du quota…".into(),
        None => String::new(),
    };
    if s.trouble.is_some() && !s.parts.is_empty() {
        note = format!("Relevé : {} · {note}", pill::clock(s.read))
    }
    let rows = s.parts.iter().enumerate().map(|(i, p)| {
        let line = row()
            .id(SharedString::from(format!("quota-{id}-{i}")))
            .gap_3()
            .h(px(20.))
            .child(label(p.name()).w(px(130.)).flex_shrink_0().truncate());
        if p.over(now) {
            return line.child(label("Renouvelé depuis le dernier relevé"));
        }
        line.child(bar(p, ICE).flex_1())
            .child(
                label(format!("{} restants", p.share()))
                    .w(px(92.))
                    .flex_shrink_0()
                    .text_color(rgb(p.ink(TEXT))),
            )
            .child(
                label(match p.resets {
                    Some(t) => format!("Retour : {}", pill::clock(t)),
                    None => String::new(),
                })
                .w(px(150.))
                .flex_shrink_0(),
            )
    });
    Some(
        col()
            .pl(px(48.))
            .pr_1()
            .pb(px(11.))
            .gap(px(2.))
            .children(rows)
            .when(!note.is_empty(), |d| d.child(label(note))),
    )
}
/// In the project card: the account of the current model.
pub fn card(model: &str) -> Option<Div> {
    let (id, model) = provider(model)?;
    let s = state(&id)?;
    let now = pill::now();
    let mine = |p: &&Part| !p.over(now) && p.covers(&model);
    let parts: Vec<_> = s.parts.iter().filter(mine).collect();
    if parts.is_empty() {
        return None;
    }
    let old = s.trouble.is_some();
    let rows = parts.into_iter().enumerate().map(|(i, p)| {
        let mut hint = match p.resets {
            Some(t) => format!("Quota renouvelé : {}", pill::clock(t)),
            None => "Quota restant".into(),
        };
        if old {
            hint.push_str(&format!(" · relevé : {}", pill::clock(s.read)))
        }
        row()
            .id(("card-quota", i))
            .h(px(25.))
            .gap(px(9.))
            .text_size(px(12.5))
            .when(old, |d| d.opacity(0.6))
            .tooltip(move |_, cx| cx.new(|_| navigation::PathTip(hint.clone())).into())
            .child(
                div()
                    .w(px(66.))
                    .truncate()
                    .child(p.model.clone().unwrap_or_else(|| p.period.clone())),
            )
            .child(bar(p, TEXT).flex_1())
            .child(pill::soft(p.share()).text_color(rgb(p.ink(look::SOFT))))
    });
    let head = row()
        .h(px(29.))
        .gap(px(9.))
        .text_size(px(12.5))
        .child(icons::provider(&id, false).small(15.))
        .child("Quota restant");
    Some(col().child(head).children(rows))
}
#[cfg(test)]
mod tests {
    use super::{
        ASKED, KNOWN, Part, Redeem, Report, State, TURN, Trouble, answer, chatgpt, claude,
        claude_plan, config, grok, outcome, read, resets, settle, sooner, span, title, token,
        unique,
    };
    use serde_json::{Value, json};
    fn seen(parts: &[Part]) -> Vec<(&str, Option<&str>, String, Option<u64>)> {
        parts
            .iter()
            .map(|p| (p.period.as_str(), p.model.as_deref(), p.share(), p.resets))
            .collect()
    }
    #[test]
    fn claude_keeps_general_and_model_limits_apart() {
        let v = json!({"limits":[
            {"group":"session","percent":25,"percent_precise":24.9,"resets_at":"2026-12-25T23:00:00+00:00","scope":null},
            {"group":"weekly","percent":11,"resets_at":null,"scope":null},
            {"group":"weekly","percent":0,"resets_at":null,"scope":{"model":{"display_name":"Fable"}}},
            {"group":"weekly","percent":90,"resets_at":null,"scope":{"surface":"x"}},
            {"group":"autre","percent":90}]});
        assert_eq!(
            seen(&claude(&v)),
            [
                ("5 h", None, "75 %".into(), Some(1_798_239_600)),
                ("Semaine", None, "89 %".into(), None),
                ("Semaine", Some("Fable"), "100 %".into(), None),
            ]
        );
        let old = json!({"five_hour":{"utilization":99.5},"seven_day":null});
        assert_eq!(seen(&claude(&old)), [("5 h", None, "< 1 %".into(), None)]);
        assert!(claude(&json!({"error":"x"})).is_empty());
    }
    #[test]
    fn chatgpt_names_its_periods_from_their_length() {
        let v = json!({"rate_limit":{
            "primary_window":{"used_percent":58,"limit_window_seconds":604800,"reset_at":1798322146},
            "secondary_window":null},
            "additional_rate_limits":[{"limit_name":"Spark","rate_limit":{
                "primary_window":{"used_percent":120,"limit_window_seconds":18000}}}]});
        assert_eq!(
            seen(&chatgpt(&v)),
            [
                ("Semaine", None, "42 %".into(), Some(1_798_322_146)),
                ("5 h", Some("Spark"), "0 %".into(), None),
            ]
        );
        assert!(chatgpt(&json!({"rate_limit":null})).is_empty());
        assert_eq!(span(30 * 86_400), "Mois");
        assert_eq!(span(3 * 86_400), "3 j");
    }
    #[test]
    fn grok_needs_an_explicit_share() {
        let v = json!({"config":{"creditUsagePercent":3.0,"currentPeriod":{
            "type":"USAGE_PERIOD_TYPE_WEEKLY","end":"2026-12-31T18:29:44.894+00:00"}}});
        assert_eq!(
            seen(&grok(&v)),
            [("Semaine", None, "97 %".into(), Some(1_798_741_784))]
        );
        assert!(grok(&json!({"config":{}})).is_empty());
    }
    #[test]
    fn only_a_valid_subscription_token_is_used() {
        let t = |v: Value| token(&v, 1000).map(str::to_owned);
        assert_eq!(t(json!({"type":"apiKey"})), Err(Trouble::Absent));
        assert_eq!(t(Value::Null), Err(Trouble::Absent));
        let entry = |access: &str, end: u64| json!({"type":"oauth","access":access,"expires":end});
        assert_eq!(t(entry("abc", 1_000_000)), Err(Trouble::Expired));
        assert_eq!(t(entry("abc", 1_001_000)), Ok("abc".into()));
        for odd in ["", "a\"b", "a\nurl = x", "a\\b"] {
            assert_eq!(t(entry(odd, 9_000_000)), Err(Trouble::Unreadable));
        }
    }
    #[test]
    fn refusals_are_told_apart() {
        assert_eq!(answer("{\"a\":1}\n200"), Ok(json!({"a":1})));
        assert_eq!(answer("{}\n401"), Err(Trouble::Expired));
        assert_eq!(answer("{}\n429"), Err(Trouble::Busy));
        assert_eq!(answer("<html>\n200"), Err(Trouble::Unreadable));
        assert_eq!(answer("\n302"), Err(Trouble::Unreadable));
    }
    #[test]
    fn old_numbers_stay_with_their_time_and_pauses_are_kept() {
        let part = Part::new("5 h".into(), 40., Some(2000));
        let report = Report {
            parts: vec![part.clone()],
            ..Default::default()
        };
        let mut s = State::default();
        settle(&mut s, Ok(report), 1000);
        sooner(&mut s, TURN);
        assert_eq!(s.next, 1060);
        settle(&mut s, Err(Trouble::Busy), 1100);
        sooner(&mut s, ASKED);
        assert_eq!((s.next, s.read), (1400, 1000));
        assert_eq!(s.parts, [part]);
        assert!(!s.parts[0].over(1999) && s.parts[0].over(2000));
        settle(&mut s, Err(Trouble::Absent), 1500);
        assert!(s.parts.is_empty());
    }
    #[test]
    fn the_longest_period_is_outside_and_red_comes_last() {
        let part = |used, length| Part::new("p".into(), used, None).over_a(length);
        let mut fable = part(0., 900);
        fable.model = Some("Fable".into());
        let s = State {
            parts: vec![part(1., 5), part(2., 700), fable],
            ..Default::default()
        };
        assert_eq!(s.rings(), [&s.parts[1], &s.parts[0]]);
        let tone = |used| part(used, 1).tone();
        assert!(tone(50.) != tone(51.) && tone(85.) != tone(86.));
        assert_eq!(tone(51.), tone(85.));
    }
    #[test]
    fn plans_are_readable_and_nothing_else_is_kept() {
        let org = |v: Value| claude_plan(&json!({"account":{"email":"x"},"organization":v}));
        let max = org(
            json!({"rate_limit_tier":"default_claude_max_5x","organization_type":"claude_max"}),
        );
        assert_eq!(max.as_deref(), Some("Max 5x"));
        let pro =
            org(json!({"rate_limit_tier":"default_claude_ai","organization_type":"claude_pro"}));
        assert_eq!(pro.as_deref(), Some("Pro"));
        assert_eq!(org(json!({})), None);
        for (raw, text) in [
            ("prolite", "Pro Lite"),
            ("GrokPro", "Grok Pro"),
            ("plus", "Plus"),
        ] {
            assert_eq!(title(raw).as_deref(), Some(text));
        }
        assert_eq!(title("\n--"), None);
    }
    #[test]
    fn resets_ready_to_use_first_to_expire_first() {
        let v = json!({"credits":[
            {"id":"late","status":"available","expires_at":"2026-12-27T00:00:00Z"},
            {"id":"used","status":"redeemed","expires_at":"2026-12-27T00:00:00Z"},
            {"id":"old","status":"available","expires_at":"2026-12-20T00:00:00Z"},
            {"id":"soon","status":"available","expires_at":"2026-12-26T06:39:35.821659Z"}]});
        let now = 1_798_200_000;
        let ids =
            |v: &Value, n| -> Vec<_> { resets(v, n, now).into_iter().map(|r| r.id).collect() };
        assert_eq!(ids(&v, 5), [Some("soon".into()), Some("late".into())]);
        assert_eq!(ids(&Value::Null, 1), [None]);
    }
    #[test]
    fn a_reset_is_named_once_and_only_a_clear_answer_counts() {
        let id = unique().unwrap();
        assert_eq!((id.len(), &id[14..15]), (36, "4"));
        assert_ne!(Some(id), unique());
        let body = json!({"redeem_request_id":"a\"\\b"});
        assert_eq!(
            config(&["A: b".into()], Some(&body)),
            r#"header = "A: b"
header = "Content-Type: application/json"
data = "{\"redeem_request_id\":\"a\\\"\\\\b\"}"
"#
        );
        assert_eq!(config(&["A: b".into()], None), "header = \"A: b\"\n");
        for (code, seen) in [
            ("reset", Redeem::Done),
            ("already_redeemed", Redeem::Done),
            ("nothing_to_reset", Redeem::Nothing),
            ("no_credit", Redeem::Gone),
            ("autre", Redeem::Unsure),
        ] {
            assert_eq!(outcome(&json!({"code":code})), seen);
        }
    }
    /// Real accounts, read only: `cargo test live_quota -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_quota() {
        for id in KNOWN {
            println!("{id} : {:?}", read(id, crate::pill::now(), true));
        }
    }
}
