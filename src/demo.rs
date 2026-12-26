//! Debug builds only: replay a few steps at launch to check a screen without
//! touching the mouse. `UH_DEMO="resume;settings 6;pick voice;type @a"`.
use super::*;
pub fn start(w: &mut Window, cx: &mut Context<Desk>) {
    let Ok(script) = std::env::var("UH_DEMO") else {
        return;
    };
    cx.spawn_in(w, async move |desk, cx| {
        for step in script.split(';').map(str::trim) {
            cx.background_executor()
                .timer(Duration::from_millis(900))
                .await;
            let (verb, arg) = step.split_once(' ').unwrap_or((step, ""));
            let _ = desk.update_in(cx, |s, w, cx| {
                // macOS stops drawing a covered window. Show it without focus.
                #[cfg(target_os = "macos")]
                if let Some(m) = objc2::MainThreadMarker::new() {
                    for v in objc2_app_kit::NSApplication::sharedApplication(m).windows() {
                        v.orderFrontRegardless()
                    }
                }
                let i = s.index;
                match verb {
                    "resume" => s.activate(i, w, cx),
                    "settings" => s.demo_settings(arg.parse().unwrap_or(0), w, cx),
                    "role" => s.demo_role(w, cx),
                    "models" => s.demo_models(arg, w, cx),
                    "find" => {
                        s.close_models(w, cx);
                        s.open_models(arg, w, cx)
                    }
                    "pick" => s.open_choice("voice", false, w, cx),
                    "type" => s.chats[i]
                        .editor
                        .update(cx, |v, cx| v.complete(0, arg, w, cx)),
                    "paste" => s.paste_media(w, cx),
                    "send" => s.send(&SendPrompt, w, cx),
                    "allow" => s.demo_allow(w, cx),
                    "context" => s.chats[i].draft.usage = arg.parse().ok().map(|n| (n, 100)),
                    "palette" => s.palette(w, cx),
                    "tour" => s.demo_tour(arg.parse().unwrap_or(0), w, cx),
                    "voice" => {
                        if let Some(r) = team::find(arg) {
                            s.chats[i].choose_voice(r)
                        }
                    }
                    "new" => s.new_chat(&NewChat, w, cx),
                    "accent" => drop(theme::change(|v| v.accent = arg.into())),
                    "base" => drop(theme::change(|v| v.base = arg.into())),
                    "size" => {
                        let (x, y) = arg.split_once(' ').unwrap_or(("860", "590"));
                        let n = |v: &str| px(v.parse().unwrap_or(600.));
                        w.resize(size(n(x), n(y)))
                    }
                    // The menu of a thread as Windows draws it, and what it does.
                    "menu" => {
                        let items = s.thread_menu(i, arg == "tab");
                        s.open_menu(i, items, point(px(160.), px(60.)), w, cx)
                    }
                    "act" => {
                        use menu::{Act, What};
                        let (n, name) = arg.split_once(' ').unwrap_or(("0", arg));
                        let i = n.parse().unwrap_or(i);
                        let act = match name.split_once(' ').unwrap_or((name, "")) {
                            ("unread", _) => Act::Unread,
                            ("aside", n) => Act::Later(pill::now() + n.parse().unwrap_or(9000)),
                            ("model", id) => Act::Model(models::resolve(&models::latest(id))),
                            ("role", id) => Act::Role(id.into()),
                            ("fork", _) => Act::Fork(false),
                            ("worktree", _) => Act::Fork(true),
                            ("answer", _) => Act::Copy(What::Answer),
                            ("talk", _) => Act::Copy(What::Talk),
                            ("terminal", _) => Act::Terminal,
                            ("detach", _) => Act::Detach,
                            ("archive", _) => Act::Archive,
                            _ => Act::Delete,
                        };
                        s.act(i, act, w, cx)
                    }
                    "peek" => s.toggle_peek(w, cx),
                    "orbs" => s.demo_orbs = true,
                    "attach" => s.chats[i].draft.attach_files(vec![arg.into()]),
                    "later" => s.submit(true, w, cx),
                    "view" => {
                        let c = &s.chats[i];
                        if let Some(list) = c.pictures.values().max_by_key(|l| l.len()).cloned() {
                            s.view_pictures(list, 0, w, cx)
                        }
                    }
                    // Simulated notices, to check a screen without a provider.
                    "ask" => {
                        let c = &mut s.chats[i];
                        c.start_turn("Relance les tests".into(), vec![]);
                        c.run.permission = Some(permission::Question {
                            token: 1,
                            title: "Exécuter une commande".into(),
                            details: "npm run db:reset -- --env test".into(),
                            offer: None,
                        });
                    }
                    "say" => s.chats[i]
                        .log
                        .push(("Unharnessed", arg.replace("\\n", "\n"))),
                    "limit" => {
                        s.chats[i].pill.limit =
                            pill::limit("usage limit reached, resets in 2h", pill::now())
                    }
                    "error" => s.chats[i].draft.error = arg.into(),
                    "lost" => s.chats[i].status = "Déconnecté",
                    "turn" => {
                        let c = &mut s.chats[i];
                        c.pill.toggle(pill::Kind::Working)
                    }
                    "discuss" => s.discuss(w, cx),
                    "rights" => s.toggle_access(w, cx),
                    "access" => {
                        s.choose_access(access::Access::ALL[arg.parse().unwrap_or(2)], w, cx)
                    }
                    "chooser" => s.choose_home(w, cx),
                    "status" => s.toggle_sorting(cx),
                    "unread" => s.chats[arg.parse::<usize>().unwrap_or(0)].unread = true,
                    "dock" => s.toggle_dock(w, cx),
                    "answer" => {
                        s.answer(arg.parse().unwrap_or(1) - 1, w, cx);
                    }
                    "index" => s.toggle_settings(w, cx),
                    "leave" => s.home(w, cx),
                    "wait" => {}
                    _ => eprintln!("Étape inconnue : {step}"),
                }
                cx.notify()
            });
            if verb == "wait" {
                let n = arg.parse().unwrap_or(1);
                cx.background_executor().timer(Duration::from_secs(n)).await;
            }
        }
    })
    .detach();
}
/// Every orb, at the size of the chat and enlarged, in the agents' colours.
pub fn orbs() -> Div {
    use orb::{Morph, Orb::*, view};
    let tints = ["", "claude", "openai", "gemini", "grok"].map(models::tint);
    row()
        .size_full()
        .bg(rgb(NIGHT))
        .flex_wrap()
        .gap_6()
        .p_8()
        .children(
            [Wake, Think, Search, Run, Write, Fold, Hold]
                .into_iter()
                .enumerate()
                .map(|(i, o)| {
                    col()
                        .items_center()
                        .gap_4()
                        .child(view(Morph::still(o), tints[i % 5], 120.))
                        .child(
                            row()
                                .gap_2()
                                .children(tints.map(|t| view(Morph::still(o), t, 30.))),
                        )
                        .child(label(format!("{o:?}")))
                }),
        )
}
