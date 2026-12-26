//! Warnings that do not need the card to be open, and the account that could
//! take over when one is about to run out.
use super::hover::{around, capital, wait};
use super::*;

/// A limit is worth a warning when this little is left and it will not last.
const SHORT: f32 = 25.;
const SPARE: f32 = 30.;
const DAY: u64 = 86_400;
/// Seconds between two looks at the numbers that are already here.
const PAUSE: u64 = 5;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Alert {
    /// The same for the whole period: said once.
    key: String,
    /// When it no longer matters.
    until: u64,
    text: String,
}
impl Part {
    /// Whether this model is concerned: the general limits are for all of them.
    pub(super) fn covers(&self, model: &str) -> bool {
        let model = model.to_lowercase();
        let same = |m: &String| model.contains(&m.to_lowercase().replace(' ', "-"));
        self.model.as_ref().is_none_or(same)
    }
    fn short(&self, now: u64) -> bool {
        let fast = || self.pace(now).is_some_and(|p| p.out.is_some());
        !self.over(now) && (self.left <= 0. || self.left <= SHORT && fast())
    }
    fn alert(&self, id: &str, now: u64) -> Option<Alert> {
        let until = self.resets.filter(|_| self.short(now))?;
        let what = self.subject();
        let text = match self.pace(now).and_then(|p| p.out) {
            Some(t) if self.left > 0. => {
                format!("à ce rythme, {what} épuisée {}", around(t, now))
            }
            _ => format!("{what} épuisée · retour dans {}", wait(until - now)),
        };
        Some(Alert {
            // To the hour: some providers move the end by a few seconds.
            key: format!("{id}|{what}|{}", (until + 1800) / 3600),
            until,
            text,
        })
    }
}
fn name(id: &str) -> &str {
    let names = preferences::accounts::USUAL;
    names.iter().find(|a| a.0 == id).map_or(id, |a| a.1)
}
fn alerts(id: &str, s: &State, now: u64) -> Vec<Alert> {
    // Old numbers may describe a day of work that is over.
    let recent = now < s.read + 3600;
    let parts = s.parts.iter().filter(|_| recent);
    let mut out: Vec<_> = parts.filter_map(|p| p.alert(id, now)).collect();
    let ends = s.resets.iter().filter_map(|r| Some((r, r.expires?)));
    for (r, t) in ends.filter(|(_, t)| *t > now && *t < now + DAY) {
        out.push(Alert {
            key: format!("reset|{}", r.id.as_deref().unwrap_or_default()),
            until: t,
            text: format!("une réinitialisation offerte expire dans {}", wait(t - now)),
        })
    }
    out
}
pub(super) fn keys(id: &str) -> Vec<String> {
    let s = state(id).unwrap_or_default();
    let all = alerts(id, &s, pill::now());
    all.into_iter().map(|a| a.key).collect()
}
/// `anthropic|limite 5 h|499516`: gone with its period.
fn stale(key: &str, now: u64) -> bool {
    let hour = key.rsplit('|').next().and_then(|h| h.parse::<u64>().ok());
    !key.starts_with("reset|") && hour.is_none_or(|h| h * 3600 + 3600 < now)
}
#[derive(Clone, Debug, PartialEq)]
pub struct Relay {
    pub model: String,
    pub name: String,
}
/// The account with the most room, if it has enough to be worth the change.
fn room<'a>(from: &str, all: &'a BTreeMap<&'static str, State>, now: u64) -> Option<&'a str> {
    let left = |s: &State| {
        let parts = s.rings().into_iter().filter(|p| !p.over(now));
        parts.map(|p| p.left).fold(100., f32::min)
    };
    let fit = |s: &State| {
        s.trouble.is_none()
            && !s.parts.is_empty()
            && !s.rings().iter().any(|p| p.short(now))
            && left(s) >= SPARE
    };
    all.iter()
        .filter(|(id, s)| **id != from && fit(s))
        .max_by(|a, b| left(a.1).total_cmp(&left(b.1)))
        .map(|(id, _)| *id)
}
fn relay(from: &str) -> Option<Relay> {
    let now = pill::now();
    let all = STATES.lock().ok()?.clone();
    let id = room(from, &all, now)?;
    let spent: Vec<_> = all[id].parts.iter().filter(|p| p.short(now)).collect();
    let list: Vec<_> = models::all()
        .into_iter()
        .filter(|m| {
            provider(&m.id).is_some_and(|(p, name)| {
                p == id && !spent.iter().any(|s| s.model.is_some() && s.covers(&name))
            })
        })
        .collect();
    let best = list.iter().find(|m| m.favorite).or(list.first())?;
    Some(Relay {
        model: best.id.clone(),
        name: best.name.clone(),
    })
}
/// The account of a thread is about to run out.
pub struct Low {
    pub key: String,
    pub account: String,
    pub text: String,
}
impl Chat {
    pub fn low(&self) -> Option<Low> {
        let (id, model) = provider(self.value("model"))?;
        let s = state(&id)?;
        let now = pill::now();
        if now > s.read + 3600 {
            return None;
        }
        let parts = s.parts.iter().filter(|p| p.covers(&model));
        let mut found: Vec<_> = parts.filter_map(|p| p.alert(&id, now)).collect();
        // The longest wait first: it is the one that decides.
        found.sort_by_key(|a| std::cmp::Reverse(a.until));
        let first = found.into_iter().next()?;
        (self.pill.quiet.as_ref() != Some(&first.key)).then(|| Low {
            key: first.key,
            account: name(&id).into(),
            text: capital(&first.text),
        })
    }
    /// Roles have their own models: nothing is changed for them.
    pub fn relay(&self) -> Option<Relay> {
        let (id, _) = provider(self.value("model"))?;
        (!self.shared() && self.status == "Prêt").then(|| relay(&id))?
    }
}
impl Desk {
    /// The dot on a dial, until its card has been opened.
    pub(super) fn quota_dot(&self, id: &str, s: &State, now: u64) -> bool {
        let seen = &self.quota.seen;
        let all = alerts(id, s, now);
        self.quota_alerts && all.iter().any(|a| !seen.contains(&a.key))
    }
    /// Said once per period. In front of the app, the dial and the thread are
    /// enough; otherwise, a notification without anything private.
    pub fn warn_quota(&mut self, front: bool) {
        let now = pill::now();
        if now < self.quota.checked + PAUSE || self.tour.is_some() {
            return;
        }
        self.quota.checked = now;
        self.quota.sent.retain(|k| !stale(k, now));
        if !self.quota_alerts {
            return;
        }
        for id in KNOWN {
            let Some(s) = state(id) else { continue };
            for a in alerts(id, &s, now) {
                if self.quota.sent.contains(&a.key) {
                    continue;
                }
                if !front {
                    navigation::post(format!("{} : {}", name(id), a.text))
                }
                self.quota.sent.push(a.key)
            }
        }
        // Resets have no hour in their key: keep the last ones only.
        let extra = self.quota.sent.len().saturating_sub(24);
        self.quota.sent.drain(..extra);
    }
}
#[cfg(test)]
mod tests {
    use super::{Part, Reset, State, alerts, room, stale};
    use std::collections::BTreeMap;
    const NOW: u64 = 1_798_200_000;
    fn part(used: f64) -> Part {
        Part::new("5 h".into(), used, Some(NOW + 7200)).over_a(18_000)
    }
    fn state(parts: Vec<Part>) -> State {
        State {
            parts,
            read: NOW,
            ..Default::default()
        }
    }
    #[test]
    fn a_warning_needs_little_left_and_a_fast_pace() {
        let say = |used| alerts("anthropic", &state(vec![part(used)]), NOW);
        // 60 % of the period is gone.
        assert!(say(55.).is_empty() && say(70.).is_empty());
        let one = say(80.);
        assert_eq!(one.len(), 1);
        assert!(
            one[0]
                .text
                .starts_with("à ce rythme, limite 5 h épuisée vers ")
        );
        let end = say(100.);
        assert_eq!(end[0].text, "limite 5 h épuisée · retour dans 2 h 00");
        assert_eq!(end[0].key, one[0].key);
        let mut old = state(vec![part(80.)]);
        old.read = NOW - 4000;
        assert!(alerts("anthropic", &old, NOW).is_empty());
    }
    #[test]
    fn a_reset_is_announced_on_its_last_day() {
        let with = |ahead| {
            let mut s = state(vec![]);
            s.resets = vec![Reset {
                id: Some("a".into()),
                expires: Some(NOW + ahead),
            }];
            alerts("openai-codex", &s, NOW)
        };
        assert!(with(90_000).is_empty());
        let one = with(20_400);
        assert_eq!(
            one[0].text,
            "une réinitialisation offerte expire dans 5 h 40"
        );
        assert_eq!(one[0].key, "reset|a");
    }
    #[test]
    fn sent_warnings_are_forgotten_with_their_period() {
        let key = &alerts("xai", &state(vec![part(80.)]), NOW)[0].key;
        assert!(!stale(key, NOW) && !stale(key, NOW + 7200));
        assert!(stale(key, NOW + 4 * 3600));
        assert!(!stale("reset|a", NOW) && stale("abc", NOW));
    }
    #[test]
    fn the_account_with_the_most_room_takes_over() {
        let all = |a, b, c| {
            BTreeMap::from([
                ("anthropic", state(vec![part(a)])),
                ("openai-codex", state(vec![part(b)])),
                ("xai", state(vec![part(c)])),
            ])
        };
        assert_eq!(room("anthropic", &all(90., 40., 20.), NOW), Some("xai"));
        assert_eq!(room("xai", &all(10., 40., 95.), NOW), Some("anthropic"));
        assert_eq!(room("anthropic", &all(0., 80., 90.), NOW), None);
        let mut blind = all(90., 40., 20.);
        blind.get_mut("xai").unwrap().trouble = Some(super::Trouble::Expired);
        assert_eq!(room("anthropic", &blind, NOW), Some("openai-codex"));
    }
    #[test]
    fn a_limit_on_one_model_leaves_the_others_alone() {
        let mut fable = part(100.);
        fable.model = Some("Fable".into());
        assert!(fable.covers("claude-fable-5-2") && !fable.covers("claude-opus-5-6"));
        assert!(part(1.).covers("claude-opus-5-6"));
    }
}
