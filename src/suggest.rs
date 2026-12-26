//! The message the user is likely to type next, in grey in the empty draft: Tab
//! takes it, and nothing is ever sent without them. One small request to the
//! model of the thread, so that its text goes nowhere else: without reasoning,
//! without any tool, and without a trace in the session.
use super::*;
use std::{
    io::{Read, Write},
    process::Stdio,
    sync::Mutex,
    time::Instant,
};

const GUIDE: &str = r#"You complete a chat box. A person talks to their coding agent; you get the end of the conversation and output the message the person types next, nothing else: no reasoning before it.

You are the person: you give orders and answers. The agent is the one who works.

Output a single dash - when:
- the agent waits for something only the person can do, know or decide (a key, a password, a number, a preference, a login, a test by hand);
- the agent only explained something and left nothing to do.
Otherwise output one line of 2 to 14 words, with the language, register, case and punctuation habits of the person's own messages:
- the agent offered or asked permission: accept, naming the thing;
- the agent listed what is left (not tested, not committed, a known defect): order it.

Never ask the agent what it should do. Never say that you did something. Never invent facts, names, files or figures. No thanks alone, no quotes, no markdown.

Examples:
agent: "C’est corrigé, les tests passent. Rien n’est commité." -> commite
agent: "C’est prêt, mais il me faut ton mot de passe SMTP." -> -
agent: "Le tri est fait. Le filtre par date a le même problème." -> corrige aussi le filtre par date
agent: "How many customers do you have?" -> -
agent: "I can also add dark mode if you want." -> yes, add dark mode
agent: "Une closure capture les variables de sa portée." -> -"#;
/// A thread only looked at in passing asks nothing.
const STAY: Duration = Duration::from_millis(600);
const LIMIT: Duration = Duration::from_secs(12);
/// A model that did not answer is left alone for a while.
const REST: Duration = Duration::from_secs(1800);
static TIRED: Mutex<Vec<(String, Instant)>> = Mutex::new(vec![]);

#[derive(Default)]
pub struct Next {
    /// The answer it follows: its row and its length.
    at: Option<(usize, usize)>,
    since: Option<Instant>,
    asked: bool,
    job: Option<Receiver<Option<String>>>,
    text: Option<String>,
}
impl Chat {
    /// The answer waiting for a message, when nothing else asks for attention.
    fn answered(&self) -> Option<(usize, usize)> {
        let calm = self.status == "Prêt"
            && !self.dormant
            && self.run.permission.is_none()
            && self.pill.limit.is_none()
            && self.draft.error.is_empty()
            && !self.queue.waiting()
            && !self.queue.editing();
        let row = self.log.len().checked_sub(1).filter(|_| calm)?;
        let (role, text) = &self.log[row];
        (*role == "Unharnessed" && !text.trim().is_empty()).then_some((row, text.len()))
    }
    /// `shown`: the thread is in front of the user, with an empty draft.
    pub fn tick_next(&mut self, shown: bool) -> bool {
        let at = self.answered();
        if at != self.next.at {
            let had = self.next.text.is_some();
            self.next = Next {
                at,
                ..Default::default()
            };
            return had;
        }
        if at.is_none() {
            return false;
        }
        if let Some(job) = &self.next.job {
            let Ok(text) = job.try_recv() else {
                return false;
            };
            self.next.job = None;
            self.next.text = text;
            return self.next.text.is_some();
        }
        if self.next.asked {
            return false;
        }
        if let Some((_, q)) = self.question() {
            // The agent has already written the likely answer.
            self.next.asked = true;
            self.next.text = q.options.into_iter().next();
            return true;
        }
        if !shown {
            self.next.since = None;
            return false;
        }
        if self.next.since.get_or_insert_with(Instant::now).elapsed() < STAY {
            return false;
        }
        self.next.asked = true;
        // What is left of a short account is for the work itself.
        let model = self.value("model").to_owned();
        if !model.is_empty() && self.low().is_none() && !tired(&model) {
            let story = story(&self.log);
            let (tx, rx) = channel();
            self.next.job = Some(rx);
            std::thread::spawn(move || {
                let said = ask(&model, &story);
                if said.is_none()
                    && let Ok(mut tired) = TIRED.lock()
                {
                    tired.push((model, Instant::now()))
                }
                let _ = tx.send(said.as_deref().and_then(clean));
            });
        }
        false
    }
    pub fn next_message(&self) -> Option<&str> {
        self.next.text.as_deref()
    }
}
fn tired(model: &str) -> bool {
    TIRED.lock().is_ok_and(|mut list| {
        list.retain(|(_, t)| t.elapsed() < REST);
        list.iter().any(|(m, _)| m == model)
    })
}
fn head(text: &str, most: usize) -> String {
    let text = text.trim();
    match text.char_indices().nth(most) {
        Some((i, _)) => format!("{}…", &text[..i]),
        None => text.into(),
    }
}
fn tail(text: &str, most: usize) -> String {
    let text = text.trim();
    let count = text.chars().count();
    match count.checked_sub(most).filter(|n| *n > 0) {
        Some(n) => format!("…{}", text.chars().skip(n).collect::<String>()),
        None => text.into(),
    }
}
/// The last answer, and a little of what led to it: enough for the subject and
/// for the way the user writes.
fn story(log: &[(&'static str, String)]) -> String {
    let mut parts = vec![];
    let mut asked = 0;
    let mut answer = true;
    for (role, text) in log.iter().rev() {
        match *role {
            "Unharnessed" if answer => {
                let most = if asked == 0 { 3000 } else { 500 };
                parts.push(format!("<agent>{}</agent>", tail(text, most)));
                answer = false
            }
            "Vous" => {
                parts.push(format!("<person>{}</person>", head(text, 400)));
                (asked, answer) = (asked + 1, true);
                if asked == 4 {
                    break;
                }
            }
            _ => {}
        }
    }
    parts.reverse();
    parts.push("The person's next message:".into());
    parts.join("\n\n")
}
/// Through the input: the text of a thread must not appear in the list of the
/// processes. `None` when the model did not answer.
fn ask(model: &str, story: &str) -> Option<String> {
    oneshot(model, GUIDE, story, LIMIT)
}
/// One question to a model of the user, without a thread and without a tool.
pub fn oneshot(model: &str, guide: &str, story: &str, limit: Duration) -> Option<String> {
    let [provider, model] = serde_json::from_str::<[String; 2]>(model).ok()?;
    let binary = setup::binary()?;
    let mut command = sys::command(&binary);
    engine::isolate(&mut command, &binary);
    let mut child = command
        .args(["-p", "--no-session", "--no-tools", "--no-skills"])
        .args(["--no-context-files", "--no-prompt-templates"])
        .args(["--provider", &provider, "--model", &model])
        .args(["--thinking", "off", "--system-prompt", guide])
        .env("PATH", cli::search_path())
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut pipe = child.stdin.take()?;
    let story = story.to_owned();
    std::thread::spawn(move || pipe.write_all(story.as_bytes()));
    let out = child.stdout.take()?;
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let whole = out.take(65_536).read_to_string(&mut text).is_ok();
        let _ = tx.send(whole.then_some(text));
    });
    let text = rx.recv_timeout(limit).ok().flatten();
    if text.is_none() {
        let _ = child.kill();
    }
    let done = child.wait().is_ok_and(|s| s.success());
    text.filter(|_| done)
}
/// One short line that the user could have written, or nothing.
fn clean(said: &str) -> Option<String> {
    // Some models think aloud first: the message is the last line.
    let line = said.lines().map(str::trim).rfind(|l| !l.is_empty())?;
    let line = line.trim_matches(['"', '“', '”', '`', '*']).trim();
    let line = line
        .strip_prefix('«')
        .and_then(|l| l.strip_suffix('»'))
        .map_or(line, str::trim);
    let words = line.split_whitespace().count();
    let low = line.to_lowercase().replace('’', "'");
    // The voice of the agent, or something the user has not done.
    let odd = [
        "tu veux que ",
        "veux-tu que ",
        "souhaites-tu ",
        "voulez-vous ",
        "je peux ",
        "j'ai ",
        "je viens ",
        "should i ",
        "do you want me ",
        "would you like ",
        "i can ",
        "i have ",
        "i've ",
        "i just ",
    ];
    let good = line.chars().any(char::is_alphanumeric)
        && words <= 18
        && line.chars().count() <= 140
        && !odd.iter().any(|o| low.starts_with(o));
    good.then(|| line.to_owned())
}
impl Desk {
    /// Only the thread in front of the user, while its draft is empty.
    pub fn watch_next(&mut self, front: bool, cx: &App) -> bool {
        let calm = front
            && self.suggest
            && self.settings.is_none()
            && self.tour.is_none()
            && self.overlay.is_none();
        let Some(c) = self.chats.get_mut(self.index) else {
            return false;
        };
        if !self.suggest {
            c.next = Next::default();
            return false;
        }
        let empty = c.editor.read(cx).content.is_empty() && c.draft.files.is_empty();
        c.tick_next(calm && empty && !c.browsing)
    }
    /// What the draft shows in grey now.
    pub fn next_shown<'a>(&self, c: &'a Chat, cx: &App) -> Option<&'a str> {
        let editor = c.editor.read(cx);
        let free = self.suggest && editor.content.is_empty() && !editor.composing();
        c.next_message().filter(|_| free && c.picker.is_none())
    }
    /// Tab: the text becomes an ordinary draft, to edit or to send.
    pub fn take_next(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.overlay.is_some() {
            return false;
        }
        let Some(c) = self.chats.get(self.index) else {
            return false;
        };
        let Some(text) = self.next_shown(c, cx).map(str::to_owned) else {
            return false;
        };
        w.focus(&c.editor.focus_handle(cx));
        c.editor.update(cx, |v, cx| v.complete(0, &text, w, cx));
        cx.notify();
        true
    }
    /// Over the empty field: grey text, then the key that takes it.
    pub fn next_ghost(&self, c: &Chat, width: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let text = self.next_shown(c, cx)?.to_owned();
        let room = width - 74.;
        let ink = look::mix(TEXT, look::RAISED_2, 56);
        let line = row()
            .h(px(editor::LINE))
            .gap(px(9.))
            .child(
                div()
                    .text_size(px(editor::SIZE))
                    .line_height(px(editor::LINE))
                    .whitespace_nowrap()
                    .text_color(rgb(ink))
                    .child(threads::faded(text, room, editor::SIZE, cx)),
            )
            .child(
                ui::keycap("Tab")
                    .id("next-take")
                    .cursor_pointer()
                    .hover(|d| d.bg(rgba(0xffffff1c)))
                    .tooltip(|_, cx| cx.new(|_| ui::Tip("Reprendre cette réponse")).into())
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.take_next(w, cx);
                    })),
            );
        Some(motion::appear(line, ("next", c.log.len()), 220, 0.))
    }
}
#[cfg(test)]
mod tests {
    use super::{clean, story};
    #[test]
    fn only_a_short_message_of_the_user_is_kept() {
        let keep = |s: &str| clean(s);
        assert_eq!(keep("commite\n").as_deref(), Some("commite"));
        assert_eq!(
            keep("The agent offered a fix.\n\n“go ahead”").as_deref(),
            Some("go ahead")
        );
        assert_eq!(keep("« ajoute le PDF »").as_deref(), Some("ajoute le PDF"));
        assert_eq!(
            keep("relance `make test`, puis pousse").as_deref(),
            Some("relance `make test`, puis pousse")
        );
        for no in [
            "",
            "-",
            " - \n",
            "Tu veux que je commite ?",
            "J’ai mis la clé dans `.env`.",
            "Should I go ahead?",
            &"mot ".repeat(19),
        ] {
            assert_eq!(keep(no), None, "{no}")
        }
    }
    #[test]
    fn the_story_is_short_and_in_order() {
        let long = "é".repeat(5000);
        let mut log = vec![("Vous", "tout premier".to_owned())];
        for i in 0..4 {
            log.push(("Unharnessed", format!("début {i}")));
            log.push(("Cellule", "secret d’outil".into()));
            log.push(("Unharnessed", format!("réponse {i} {long}")));
            log.push(("Vous", format!("demande {i}")));
        }
        log.push(("Réflexion", "pensée".into()));
        log.push(("Unharnessed", format!("{long} fin")));
        let text = story(&log);
        assert!(text.chars().count() < 6500);
        assert!(!text.contains("secret") && !text.contains("pensée"));
        assert!(!text.contains("tout premier") && !text.contains("début"));
        let at = |s: &str| text.find(s).unwrap();
        assert!(at("demande 0") < at("demande 3") && at("demande 3") < at(" fin</agent>"));
        assert!(text.ends_with("next message:"));
    }
}
