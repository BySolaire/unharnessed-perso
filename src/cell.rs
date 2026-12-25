use super::*;
use std::time::Instant;
#[derive(Default)]
pub struct Cell {
    pub title: String,
    pub code: String,
    pub output: String,
    pub status: String,
    pub expanded: bool,
    pub started: Option<Instant>,
    pub elapsed: Option<Duration>,
    pub output_tab: bool,
    pub wide: bool,
}
impl Cell {
    pub fn python(&self) -> bool {
        self.title == "Python cell"
    }
    pub fn running(&self) -> bool {
        !matches!(self.status.as_str(), "failed" | "completed" | "stopped")
    }
    /// The turn or the process that ran this cell is over: no result will come.
    pub fn settle(&mut self) {
        if self.running() {
            self.update("stopped".into(), String::new())
        }
    }
    pub fn update(&mut self, status: String, output: String) {
        let running = self.running();
        if !status.is_empty() {
            self.status = status
        }
        if !output.is_empty() {
            self.output = output
        }
        if running && !self.running() {
            self.elapsed = self.started.take().map(|t| t.elapsed());
            if self.status == "failed" {
                self.expanded = true;
                self.output_tab = !self.output.is_empty()
            }
        }
    }
    pub fn view(&self, id: &str, i: usize, chat: &Chat, cx: &mut Context<Desk>) -> Div {
        let (state, tint) = match self.status.as_str() {
            "completed" => ("Terminé", DIM),
            "failed" => ("Échec", 0xf1a594),
            "stopped" => ("Interrompu", DIM),
            _ => ("En cours", ICE),
        };
        let time = self
            .elapsed
            .or_else(|| {
                self.started
                    .map(|s| Duration::from_secs(s.elapsed().as_secs()))
            })
            .filter(|d| !d.is_zero())
            .map(timeline::duration);
        let name = if self.python() {
            "Python"
        } else {
            self.title.as_str()
        };
        let preview = self
            .code
            .lines()
            .map(str::trim)
            .find(|s| !matches!(*s, "" | "{" | "["))
            .filter(|s| !name.contains(*s))
            .unwrap_or_default()
            .chars()
            .take(85)
            .collect::<String>();
        let key = id.to_owned();
        let card = col()
            .flex_shrink_0()
            .when(self.expanded, |d| d.bg(rgb(PANEL)).mb_2())
            .rounded_lg()
            .overflow_hidden()
            .child(
                row()
                    .id(("tool", i))
                    .h(px(28.))
                    .px_1()
                    .gap_2()
                    .cursor_pointer()
                    .text_color(rgb(DIM))
                    .hover(|d| d.bg(rgb(0x232325)).text_color(rgb(TEXT)))
                    .child(motion::chevron(self.expanded, false, 13.))
                    .child(ui::icon(
                        if self.python() { "python" } else { "terminal" },
                        16.,
                    ))
                    .child(
                        div()
                            .max_w(relative(if preview.is_empty() { 0.58 } else { 0.35 }))
                            .truncate()
                            .text_size(px(13.))
                            .child(name.to_string()),
                    )
                    .child(
                        label(preview)
                            .min_w_0()
                            .truncate()
                            .flex_1()
                            .font_family(sys::MONO),
                    )
                    .when_some(time, |d, t| d.child(label(t)))
                    .child(label(state).text_color(rgb(tint)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(c) = s.chats[s.index].cells.get_mut(&key) {
                            c.expanded = !c.expanded;
                            cx.notify()
                        }
                    })),
            );
        if !self.expanded {
            return card;
        }
        let output = self.output_tab || self.code.is_empty();
        let text = if output { &self.output } else { &self.code };
        let mut tabs = row().gap_1().px_2().py_1();
        for (tab, title) in [
            (false, if self.python() { "Code" } else { "Entrée" }),
            (true, "Sortie"),
        ] {
            if !tab && self.code.is_empty() {
                continue;
            }
            let key = id.to_owned();
            tabs = tabs.child(
                label(title)
                    .id(SharedString::from(format!("part-{i}-{tab}")))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .when(tab == output, |d| d.bg(rgb(0x28313c)).text_color(rgb(TEXT)))
                    .hover(|d| d.text_color(rgb(ICE)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(c) = s.chats[s.index].cells.get_mut(&key) {
                            c.output_tab = tab;
                            cx.notify()
                        }
                    })),
            )
        }
        let copied = chat
            .run
            .copied
            .is_some_and(|(r, t, _)| r == i && t == output);
        let key = id.to_owned();
        let key2 = key.clone();
        let mut display = text.chars().take(16000).collect::<String>();
        let clipped = display.len() < text.len();
        if display.is_empty() {
            display = if self.running() {
                "En attente de la sortie…"
            } else {
                "Aucune sortie texte"
            }
            .into()
        }
        let spans = if output {
            vec![]
        } else {
            markdown::highlight(if self.python() { "python" } else { "json" }, &display)
        };
        tabs = tabs
            .child(div().flex_1())
            .when(clipped, |d| d.child(label("Extrait")))
            .when(!text.is_empty(), |d| {
                d.child(
                    ui::tinted_action(
                        if copied { "check" } else { "copy" },
                        "Copier le contenu intégral",
                        if copied { ICE } else { DIM },
                    )
                    .id(("cell-copy", i))
                    .size(px(26.))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let c = &mut s.chats[s.index];
                        if let Some(cell) = c.cells.get(&key) {
                            cx.write_to_clipboard(ClipboardItem::new_string(if output {
                                cell.output.clone()
                            } else {
                                cell.code.clone()
                            }));
                            c.run.copied = Some((i, output, Instant::now()));
                            cx.notify()
                        }
                    })),
                )
            })
            .child(
                ui::action(
                    if self.wide { "shrink" } else { "expand" },
                    "Agrandir ou réduire",
                )
                .id(("cell-size", i))
                .size(px(26.))
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(c) = s.chats[s.index].cells.get_mut(&key2) {
                        c.wide = !c.wide;
                        cx.notify()
                    }
                })),
            );
        card.child(tabs).child(
            div()
                .id(SharedString::from(format!("cell-data-{i}-{output}")))
                .max_h(px(if self.wide { 360. } else { 152. }))
                .overflow_scroll()
                .bg(rgb(0x0b0e12))
                .p_3()
                .font_family(sys::MONO)
                .text_size(px(12.))
                .line_height(px(19.))
                .whitespace_nowrap()
                .when(output && self.status == "failed", |d| {
                    d.text_color(rgb(0xf1a594))
                })
                .child(StyledText::new(display).with_highlights(spans)),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::Cell;
    #[test]
    fn settle_only_stops_a_cell_without_result() {
        for (status, expected) in [
            ("in_progress", "stopped"),
            ("", "stopped"),
            ("completed", "completed"),
            ("failed", "failed"),
        ] {
            let mut c = Cell::default();
            c.update(status.into(), String::new());
            c.settle();
            assert_eq!(c.status, expected);
        }
    }
    #[test]
    fn failed_opens_output_once() {
        let mut c = Cell::default();
        c.update("failed".into(), "error".into());
        assert!(c.expanded && c.output_tab);
        c.expanded = false;
        c.update("failed".into(), String::new());
        assert!(!c.expanded);
        assert_eq!(c.output, "error");
    }
}
