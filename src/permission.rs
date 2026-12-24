//! One explicit, single-use decision, tied to this ACP process and request.
use super::*;
use serde_json::{Value, json};
pub struct Question {
    pub token: u64,
    pub title: String,
    pub details: String,
    pub offer: Option<peek::Offer>,
}
pub struct Pending {
    pub token: u64,
    id: Value,
    choice: String,
}
fn strong_title(text: &str) -> Div {
    div()
        .h(px(18.))
        .truncate()
        .text_size(px(12.5))
        .child(text.to_owned())
}
impl Pending {
    pub fn parse(packet: &Value, session: &str, token: u64) -> Option<(Self, Question)> {
        let p = &packet["params"];
        if session.is_empty()
            || p["sessionId"] != session
            || !(packet["id"].is_number() || packet["id"].is_string())
        {
            return None;
        }
        let options = p["options"].as_array()?;
        let mut once = options.iter().filter(|o| o["kind"] == "allow_once");
        let choice = once.next()?["optionId"].as_str()?;
        if once.next().is_some()
            || choice.is_empty()
            || options.iter().filter(|o| o["optionId"] == choice).count() != 1
        {
            return None;
        }
        let call = &p["toolCall"];
        let title = call["title"].as_str()?.trim();
        if title.is_empty()
            || title.len() > 200
            || title.chars().any(char::is_control)
            || call["toolCallId"].as_str()?.is_empty()
            || call["rawInput"].is_null()
        {
            return None;
        }
        let details = serde_json::to_string_pretty(&call["rawInput"]).ok()?;
        if details.len() > 16000 {
            return None;
        }
        Some((
            Self {
                token,
                id: packet["id"].clone(),
                choice: choice.into(),
            },
            Question {
                token,
                title: title.into(),
                details,
                offer: peek::Offer::parse(call),
            },
        ))
    }
    pub fn answer(self, yes: bool) -> Value {
        let outcome = if yes {
            json!({"outcome":"selected","optionId":self.choice})
        } else {
            json!({"outcome":"cancelled"})
        };
        json!({"jsonrpc":"2.0","id":self.id,"result":{"outcome":outcome}})
    }
}
impl Desk {
    // Keyboard consent must target a live button of this exact request. A draft,
    // a preview, a tab change or a previous question cannot act as consent.
    pub fn aim_permission(
        &mut self,
        backward: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.overlay.is_some() || self.composing(cx) {
            return false;
        }
        let Some(c) = self
            .chats
            .get(self.index)
            .filter(|c| !c.browsing && !c.dormant && c.status == "En cours" && !c.menu_open(cx))
        else {
            return false;
        };
        let Some(p) = &c.run.permission else {
            return false;
        };
        let yes = if c.permit_focus[0].is_focused(w) {
            true
        } else if c.permit_focus[1].is_focused(w) {
            false
        } else {
            backward
        };
        self.consent = Some((self.index, p.token, yes));
        w.focus(&c.permit_focus[yes as usize]);
        cx.notify();
        true
    }
    pub fn answer_target(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let i = self.index;
        let Some(c) = self.chats.get(i) else {
            return false;
        };
        let Some(hit) = c.permit_focus.iter().position(|f| f.is_focused(w)) else {
            return false;
        };
        if let Some((id, token, allow)) = self.consent.take()
            && id == i
            && allow == (hit == 1)
            && !self.composing(cx)
        {
            self.decide_once(id, token, allow, w, cx)
        }
        true
    }
    #[cfg(debug_assertions)]
    pub fn demo_allow(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let i = self.index;
        if let Some(token) = self.chats[i].run.permission.as_ref().map(|q| q.token) {
            self.decide_once(i, token, true, w, cx)
        }
    }
    fn decide_once(
        &mut self,
        idx: usize,
        token: u64,
        yes: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if idx != self.index && !self.in_control() {
            return;
        }
        let Some(c) = self.chats.get_mut(idx) else {
            return;
        };
        if c.status != "En cours" || !c.run.permission.as_ref().is_some_and(|p| p.token == token) {
            return;
        }
        self.consent = None;
        c.run.permission = None;
        c.close_peek();
        if !yes {
            c.queue.pause()
        }
        if c.agent.tx.send(Input::Decision(token, yes)).is_err() {
            c.queue.pause();
            c.draft.error = "Réponse impossible · agent indisponible".into()
        }
        if idx == self.index && self.overlay.is_none() {
            w.focus(&c.editor.focus_handle(cx))
        }
        cx.notify()
    }
}
impl Desk {
    /// Writing during a request refuses it and tells the agent what to do.
    pub fn refuse_and_redirect(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let i = self.index;
        let Some(token) = self
            .chats
            .get(i)
            .and_then(|c| c.run.permission.as_ref())
            .map(|p| p.token)
        else {
            return false;
        };
        self.decide_once(i, token, false, w, cx);
        true
    }
}
impl Chat {
    /// The request inside the pill: what would run, then two equal buttons.
    pub fn approval(&self, idx: usize, cx: &mut Context<Desk>) -> Option<(Div, f32)> {
        let p = self.run.permission.as_ref()?;
        let token = p.token;
        let shown: Vec<&str> = p.details.lines().take(60).collect();
        let text = (shown.len() as f32 * 17.).min(119.) + 14.;
        let mut buttons = row().gap_2().h(px(32.));
        for (yes, title) in [(false, "Refuser"), (true, "Autoriser")] {
            buttons = buttons.child(
                row()
                    .id((if yes { "pill-allow" } else { "pill-refuse" }, idx))
                    .track_focus(&self.permit_focus[yes as usize])
                    .flex_1()
                    .h_full()
                    .justify_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(rgba(0xffffff00))
                    .focus(|d| d.border_color(rgb(ICE)))
                    .bg(rgba(0xffffff12))
                    .hover(|d| d.bg(rgba(0xffffff20)))
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .child(title)
                    .on_click(
                        cx.listener(move |s, _, w, cx| s.decide_once(idx, token, yes, w, cx)),
                    ),
            )
        }
        if p.offer.is_some() {
            buttons = buttons.child(
                ui::square("pill-diff", "split")
                    .size(px(32.))
                    .bg(rgba(0xffffff12))
                    .tooltip(|_, cx| cx.new(|_| ui::Tip("Voir la modification  ⌘ J")).into())
                    .on_click(cx.listener(|s, _, w, cx| s.toggle_peek(w, cx))),
            )
        }
        let view = col()
            .p(px(10.))
            .gap(px(8.))
            .child(strong_title(&p.title))
            .child(
                div()
                    .id(("pill-details", idx))
                    .h(px(text))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(8.))
                    .bg(rgba(0x00000040))
                    .overflow_y_scroll()
                    .font_family(ui::mono(cx))
                    .text_size(px(11.5))
                    .line_height(px(17.))
                    .child(shown.join("\n")),
            )
            .child(buttons);
        Some((view, 20. + 18. + 8. + text + 8. + 32.))
    }
    pub fn permission_view(&self, idx: usize, cx: &mut Context<Desk>) -> Option<AnyElement> {
        let p = self.run.permission.as_ref()?;
        let token = p.token;
        let mut buttons = row().justify_end().gap_2().flex_wrap();
        if p.offer.is_some() {
            buttons = buttons
                .child(
                    btn(if self.inspecting() {
                        "Retour au fil"
                    } else {
                        "Voir le diff"
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if s.in_control() {
                            s.close_overlay(w, cx);
                            s.reveal_tab(idx, w, cx)
                        }
                        if s.index == idx
                            && s.chats[idx]
                                .run
                                .permission
                                .as_ref()
                                .is_some_and(|q| q.token == token)
                        {
                            s.toggle_peek(w, cx)
                        }
                    })),
                )
                .child(div().flex_1());
        }
        for (yes, title) in [(false, "Refuser"), (true, "Autoriser une fois")] {
            buttons = buttons.child(
                icon_btn(
                    title,
                    if yes { "check" } else { "close" },
                    if yes { ICE } else { DIM },
                )
                .id((if yes { "allow-once" } else { "decline" }, idx))
                .track_focus(&self.permit_focus[yes as usize])
                .when(yes, |d| d.bg(rgb(0x303a3e)).text_color(rgb(ICE)))
                .border_1()
                .border_color(rgba(0xffffff00))
                .focus(|d| d.border_color(rgb(ICE)))
                .on_click(cx.listener(move |s, _, w, cx| s.decide_once(idx, token, yes, w, cx))),
            );
        }
        let panel = col()
            .rounded(px(15.))
            .border_1()
            .border_color(rgba(0xffffff1c))
            .bg(rgb(PANEL))
            .p_3()
            .gap_2()
            .child(
                row()
                    .gap_2()
                    .child(ui::glyph("shield", 16., 0xffcc92))
                    .child(label("Autorisation requise").text_color(rgb(0xffcc92))),
            )
            .child(
                col()
                    .id(("permission-body", idx))
                    .max_h(px(if self.inspecting() { 54. } else { 104. }))
                    .overflow_y_scroll()
                    .gap_1()
                    .child(div().text_size(px(14.)).child(p.title.clone()))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_family(ui::mono(cx))
                            .line_height(px(18.))
                            .child(p.details.clone()),
                    ),
            )
            .child(buttons);
        Some(motion::appear(panel, ("ask-once", idx), 145, 4.))
    }
}
#[cfg(test)]
mod tests {
    use super::{Pending, json};
    #[test]
    fn allow_once_only() {
        let mut v = json!({"id":"call","params":{"sessionId":"a","toolCall":{"title":"Exemple","toolCallId":"t1","rawInput":{"file":"test.txt"}},"options":[{"kind":"allow_always","optionId":"all"},{"kind":"allow_once","optionId":"one"}]}});
        assert!(Pending::parse(&v, "b", 1).is_none());
        let (req, _) = Pending::parse(&v, "a", 42).unwrap();
        assert_eq!(req.answer(true)["result"]["outcome"]["optionId"], "one");
        let (req, _) = Pending::parse(&v, "a", 42).unwrap();
        assert_eq!(
            req.answer(false)["result"]["outcome"]["outcome"],
            "cancelled"
        );
        v["params"]["options"][1]["kind"] = json!("allow_always");
        assert!(Pending::parse(&v, "a", 1).is_none());
        v["params"]["options"][1]["kind"] = json!("allow_once");
        v["params"]["toolCall"]["rawInput"] = json!(null);
        assert!(Pending::parse(&v, "a", 1).is_none());
    }
}
