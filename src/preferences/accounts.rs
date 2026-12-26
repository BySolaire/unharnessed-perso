//! Which accounts are connected, for the first launch and for the composer. Only
//! names and states are kept here: the CLI owns every key. Only `quota.rs` reads
//! its access tokens, to ask what is left.
use super::*;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering::Relaxed},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    pub id: String,
    pub browser: bool,
    pub connected: bool,
    warning: String,
}
/// Offered first: what most people already pay for.
pub const USUAL: [(&str, &str, &str); 4] = [
    ("anthropic", "Claude", "Abonnement Pro ou Max"),
    ("openai-codex", "ChatGPT", "Abonnement Plus ou Pro"),
    ("github-copilot", "GitHub Copilot", "Abonnement Copilot"),
    ("xai", "Grok", "Compte xAI"),
];
static KNOWN: Mutex<Option<Vec<Account>>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);
static NEWS: AtomicBool = AtomicBool::new(false);

fn parse(data: &Value) -> Vec<Account> {
    rows(data, "providers")
        .iter()
        .map(|p| Account {
            id: strv(p, "id"),
            browser: p["login"] == "browser",
            connected: p["connected"] == true,
            warning: strv(p, "warning"),
        })
        .collect()
}
/// Every answer about providers goes through here, also from the settings.
pub(super) fn learn(data: &Value) {
    if let Ok(mut known) = KNOWN.lock() {
        *known = Some(parse(data));
        NEWS.store(true, Relaxed);
    }
}
pub fn changed() -> bool {
    NEWS.swap(false, Relaxed)
}
/// `None` until the CLI has answered.
pub fn list() -> Option<Vec<Account>> {
    KNOWN.lock().ok()?.clone()
}
pub fn missing() -> bool {
    list().is_some_and(|l| !l.is_empty() && !l.iter().any(|a| a.connected))
}
/// Whether a model, `["provider","model"]`, has an account. `None` when that is
/// not known, as for a provider set by hand: never stand in the way then.
fn usable_in(list: &[Account], model: &str) -> Option<bool> {
    let [provider, _] = serde_json::from_str::<[String; 2]>(model).ok()?;
    let mut same = list.iter().filter(|a| a.id == provider).peekable();
    same.peek()?;
    Some(same.any(|a| a.connected))
}
pub fn usable(model: &str) -> Option<bool> {
    usable_in(&list()?, model)
}
/// Ask the CLI once, without opening a session.
pub fn check() {
    if setup::binary().is_none() || BUSY.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        let agent = Agent::control(sys::home().unwrap_or_else(std::env::temp_dir));
        let (tx, rx) = channel();
        let _ = agent.tx.send(Input::Preferences(Call {
            method: PROVIDERS,
            params: json!({}),
            tx,
        }));
        if let Ok(Reply::Done(Ok(data))) = rx.recv_timeout(Duration::from_secs(20)) {
            learn(&data);
        }
        BUSY.store(false, Relaxed);
    });
}
impl Desk {
    /// One click on a known name goes straight to its own sign-in page. The CLI
    /// may have something to say first: then it is shown, and confirmed.
    pub fn connect_account(
        &mut self,
        id: &'static str,
        name: &'static str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.is_some() || self.cli.is_none() {
            return;
        }
        let known = list().unwrap_or_default();
        let known = known.into_iter().find(|a| a.id == id && a.browser);
        self.toggle_settings(w, cx);
        let p = self.panel_mut();
        let mut op = Intent::new(LOGIN, id.into(), name.into());
        op.warning = known.map(|a| a.warning).unwrap_or_default();
        let warned = !op.warning.is_empty();
        p.request = None;
        p.direct = true;
        p.confirm = Some(op);
        if !warned {
            p.confirm(cx);
        }
        cx.notify()
    }
    /// The first launch comes back by itself once an account is connected.
    pub fn return_to_tour(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let done = self.settings.as_ref().is_some_and(|p| p.linked);
        if done && self.tour.is_some() {
            self.exit_settings(w, cx)
        }
    }
    /// An empty thread that started without an account holds a model nobody can
    /// use. Start it again: the CLI then picks one of the account.
    pub(super) fn refresh_empty(&mut self) {
        if missing() {
            return;
        }
        for c in &mut self.chats {
            let stuck = usable(c.value("model")) == Some(false);
            if stuck && !c.dormant && c.log.is_empty() && c.status == "Prêt" && !c.shared() {
                c.relaunch()
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{parse, usable_in};
    use serde_json::json;
    #[test]
    fn a_model_is_refused_only_when_its_provider_is_known_and_absent() {
        let data = json!({"providers":[
            {"id":"anthropic","login":"browser","connected":false},
            {"id":"anthropic","login":"apiKey","connected":true},
            {"id":"xai","login":"browser","connected":false}]});
        let l = parse(&data);
        assert_eq!(usable_in(&l, r#"["anthropic","claude"]"#), Some(true));
        assert_eq!(usable_in(&l, r#"["xai","grok"]"#), Some(false));
        assert_eq!(usable_in(&l, r#"["maison","llama"]"#), None);
        assert_eq!(usable_in(&l, ""), None);
    }
}
