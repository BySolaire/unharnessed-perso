//! Message boundaries in the ACP stream. Chunks of one message share an id;
//! two messages in a row must not be glued into one paragraph.
type Log = Vec<(&'static str, String)>;

#[derive(Default)]
pub struct Stream {
    message: Option<String>,
    thought: Option<String>,
}
// Without an id on both sides there is no proof of a boundary: keep appending.
fn boundary(last: &mut Option<String>, id: Option<String>) -> bool {
    if id.is_none() {
        return false;
    }
    let changed = last.is_some() && *last != id;
    *last = id;
    changed
}
impl Stream {
    pub fn text(&mut self, log: &mut Log, text: String, id: Option<String>) {
        let next = boundary(&mut self.message, id);
        match log.last_mut() {
            Some(("Unharnessed", last)) if !next => last.push_str(&text),
            _ => log.push(("Unharnessed", text)),
        }
    }
    /// Consecutive thoughts stay in one collapsible row, one paragraph each.
    pub fn thought(&mut self, log: &mut Log, text: String, id: Option<String>) {
        let next = boundary(&mut self.thought, id);
        if let Some(("Réflexion", last)) = log.last_mut() {
            if next && !last.trim_end().is_empty() {
                last.truncate(last.trim_end().len());
                last.push_str("\n\n");
            }
            last.push_str(&text)
        } else {
            log.push(("Réflexion", text))
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn id(s: &str) -> Option<String> {
        Some(s.into())
    }
    #[test]
    fn chunks_join_but_messages_do_not() {
        let (mut s, mut log) = (Stream::default(), vec![]);
        for (text, key) in [
            ("Reste ", id("a")),
            ("intacte.", id("a")),
            ("Formatage", id("b")),
            (" réussi.", None),
            (" Fin.", id("b")),
        ] {
            s.text(&mut log, text.into(), key);
        }
        assert_eq!(
            log,
            [
                ("Unharnessed", "Reste intacte.".to_owned()),
                ("Unharnessed", "Formatage réussi. Fin.".to_owned())
            ]
        );
        log.push(("Cellule", "x".into()));
        s.text(&mut log, "Suite".into(), id("b"));
        assert_eq!(log.len(), 4);
    }
    #[test]
    fn thoughts_share_a_row_with_a_paragraph_break() {
        // A live thought starts with an empty row.
        let (mut s, mut log) = (Stream::default(), vec![("Réflexion", String::new())]);
        for (text, key) in [("Lire", "a"), (" le code\n", "a"), ("Tester", "b")] {
            s.thought(&mut log, text.into(), id(key));
        }
        assert_eq!(log, [("Réflexion", "Lire le code\n\nTester".to_owned())]);
        log.push(("Réflexion", String::new()));
        s.thought(&mut log, "Autre".into(), id("c"));
        assert_eq!(log[1].1, "Autre");
    }
}
