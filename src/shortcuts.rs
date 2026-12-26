//! One table for the shortcuts a user may change, their defaults and labels.
use super::*;
pub struct Shortcut {
    pub id: &'static str,
    pub label: &'static str,
    pub key: &'static str,
}
macro_rules! shortcuts {
    ($($id:literal $label:literal $key:literal $action:expr;)*) => {
        pub const LIST: &[Shortcut] = &[$(Shortcut { id: $id, label: $label, key: $key }),*];
        fn binding(id: &str, key: &str) -> Option<KeyBinding> {
            match id {
                $($id => Some(KeyBinding::new(key, $action, None)),)*
                _ => None,
            }
        }
    };
}
shortcuts! {
    "new" "Nouveau fil" "cmd-n" NewChat;
    "open" "Ouvrir un projet" "cmd-o" OpenProject;
    "palette" "Palette de commandes" "cmd-k" Palette;
    "models" "Choisir le modèle" "cmd-e" ChooseModel;
    "queue" "Envoyer le message après ce tour" "cmd-enter" QueuePrompt;
    "find" "Rechercher dans les conversations" "cmd-f" FindChats;
    "favorite" "Ajouter ou retirer des favoris" "cmd-d" ToggleFavorite;
    "write" "Écrire dans la conversation" "cmd-l" FocusChat;
    "close" "Masquer l’onglet" "cmd-w" CloseView;
    "reopen" "Rouvrir le dernier onglet" "cmd-shift-t" ReopenView;
    "back" "Page précédente" "cmd-[" GoBack;
    "forward" "Page suivante" "cmd-]" GoNext;
    "sidebar" "Afficher ou masquer les projets" "cmd-b" ToggleNav;
    "dock" "Fichiers, Git et Kernel" "cmd-shift-b" ToggleDock;
    "terminal" "Terminal" "ctrl-`" ToggleTerm;
    "review" "Revue des changements" "cmd-shift-g" ShowReview;
    "peek" "Voir la modification" "cmd-j" TogglePeek;
    "permission" "Aller à la demande d’autorisation" "cmd-shift-j" AimPermission;
    "file" "Ouvrir un fichier" "cmd-p" QuickFile;
    "search" "Rechercher dans le projet" "cmd-shift-f" FindProject;
    "save" "Enregistrer le fichier" "cmd-s" SaveCode;
    "missions" "Mission Control" "cmd-shift-m" Missions;
    "history" "Historique du projet" "cmd-shift-h" ShowHistory;
    "bottom" "Derniers messages" "cmd-alt-j" BottomThread;
    "glass" "Verre ou mat" "cmd-alt-g" ChangeGlass;
    "wave" "Suspendre ou reprendre le fond animé" "cmd-shift-p" PauseField;
    "settings" "Réglages" "cmd-," Settings;
}
/// Kept for text editing, tabs and the window itself.
const RESERVED: [&str; 13] = [
    "cmd-q",
    "cmd-c",
    "cmd-v",
    "cmd-x",
    "cmd-a",
    "cmd-z",
    "cmd-shift-z",
    "cmd-h",
    "cmd-m",
    "cmd-alt-up",
    "cmd-alt-down",
    "cmd-shift-[",
    "cmd-shift-]",
];
/// A binding written for macOS, on the keyboard of this system.
pub fn on<A: Action>(key: &str, action: A, context: Option<&str>) -> KeyBinding {
    KeyBinding::new(&sys::keys(key), action, context)
}
/// What this system can do. The glass is a material of macOS.
pub fn list() -> impl Iterator<Item = &'static Shortcut> {
    LIST.iter().filter(|s| !sys::WINDOWS || s.id != "glass")
}
/// The shortcut before any change. Brackets and the backquote need AltGr on many
/// Windows keyboards.
pub fn origin(s: &Shortcut) -> String {
    match s.id {
        "back" if sys::WINDOWS => "alt-left".into(),
        "forward" if sys::WINDOWS => "alt-right".into(),
        "terminal" if sys::WINDOWS => "ctrl-t".into(),
        _ => sys::keys(s.key),
    }
}
fn reserved(key: &str) -> bool {
    const WINDOWS: [&str; 5] = [
        "ctrl-y",
        "alt-f4",
        "ctrl-pageup",
        "ctrl-pagedown",
        "ctrl-tab",
    ];
    RESERVED.iter().any(|r| sys::keys(r) == key) || sys::WINDOWS && WINDOWS.contains(&key)
}
pub fn key(s: &Shortcut) -> String {
    theme::current()
        .keys
        .get(s.id)
        .filter(|k| Keystroke::parse(k).is_ok())
        .cloned()
        .unwrap_or_else(|| origin(s))
}
/// The keys of a shortcut of the list, as they are now.
pub fn of(id: &str) -> Option<String> {
    LIST.iter().find(|s| s.id == id).map(key)
}
pub fn bind(cx: &mut App) {
    cx.bind_keys(list().filter_map(|s| binding(s.id, &key(s))));
}
/// `cmd-shift-g` as shown in menus: `⇧ ⌘ G`, or `Ctrl+Maj+G` on Windows.
pub fn shown(key: &str) -> String {
    let text = symbols(key);
    if sys::WINDOWS { spelled(&text) } else { text }
}
/// Mac symbols in a text, spelled as on a Windows keyboard: `⇧ ⌘ G` is
/// `Ctrl+Maj+G`. Everything else is kept.
fn spelled(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(['⌃', '⌥', '⇧', '⌘']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let (mut ctrl, mut alt, mut shift) = (false, false, false);
        while let Some(c) = rest.chars().next() {
            match c {
                '⌃' | '⌘' => ctrl = true,
                '⌥' => alt = true,
                '⇧' => shift = true,
                _ => break,
            }
            rest = &rest[c.len_utf8()..];
            // One space at most: more of them separate two hints.
            rest = rest.strip_prefix(' ').unwrap_or(rest);
        }
        for (on, name) in [(ctrl, "Ctrl+"), (alt, "Alt+"), (shift, "Maj+")] {
            if on {
                out.push_str(name)
            }
        }
        if let Some(after) = rest.strip_prefix('↵') {
            out.push_str("Entrée");
            rest = after;
        }
    }
    out + rest
}
/// A hint written with Mac symbols, as it must be shown on this system.
pub fn hint(text: impl Into<SharedString>) -> SharedString {
    let text = text.into();
    if !sys::WINDOWS {
        return text;
    }
    live(&text).map_or(text, Into::into)
}
fn symbols(key: &str) -> String {
    let Ok(k) = Keystroke::parse(key) else {
        return key.into();
    };
    let m = k.modifiers;
    let mut out: Vec<String> = [
        (m.control, "⌃"),
        (m.alt, "⌥"),
        (m.shift, "⇧"),
        (m.platform, "⌘"),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, s)| s.to_owned())
    .collect();
    out.push(match k.key.as_str() {
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "enter" => "↵".into(),
        "space" => "Espace".into(),
        other => other.to_uppercase(),
    });
    out.join(" ")
}
/// Hints are written with the default shortcut. Show the user's own instead.
pub fn live(text: &str) -> Option<String> {
    let custom = theme::current().keys;
    if custom.is_empty() && !sys::WINDOWS {
        return None;
    }
    let own = LIST
        .iter()
        .filter(|s| sys::WINDOWS || custom.contains_key(s.id))
        .find_map(|s| {
            let head = text.strip_suffix(&symbols(s.key))?;
            // `⌘ G` is also the end of `⇧ ⌘ G`, another shortcut.
            let longer = ["⇧ ", "⌥ ", "⌃ "].iter().any(|m| head.ends_with(m));
            (!longer).then(|| format!("{head}{}", shown(&key(s))))
        });
    own.or_else(|| sys::WINDOWS.then(|| spelled(text)))
}
pub fn check(id: &str, key: &str) -> Result<(), String> {
    let k = Keystroke::parse(key).map_err(|_| "Raccourci non reconnu.".to_owned())?;
    // `Alt` with a letter types a character on many keyboards; with an arrow, never.
    let alt = sys::WINDOWS && k.modifiers.alt && k.key.chars().count() > 1;
    if !k.modifiers.platform && !k.modifiers.control && !alt {
        return Err(if sys::WINDOWS {
            "Ajoute Ctrl : une touche seule sert à écrire."
        } else {
            "Ajoute ⌘ ou ⌃ : une touche seule sert à écrire."
        }
        .into());
    }
    let digit = k.key.len() == 1 && k.key.bytes().all(|b| b.is_ascii_digit());
    if reserved(key) || digit && k.modifiers.secondary() {
        return Err(format!("{} est réservé.", shown(key)));
    }
    match list().find(|s| s.id != id && self::key(s) == key) {
        Some(s) => Err(format!("{} sert déjà à « {} ».", shown(key), s.label)),
        None => Ok(()),
    }
}
#[cfg(test)]
mod tests {
    use super::{LIST, check, list, origin, shown, spelled, symbols};
    use crate::sys::keys;
    #[test]
    fn defaults_are_unique_and_valid() {
        for s in list() {
            assert_eq!(check(s.id, &origin(s)), Ok(()), "{}", s.id);
        }
        assert!(LIST.len() - list().count() <= 1);
    }
    #[test]
    fn refuses_plain_reserved_and_taken_keys() {
        assert!(check("new", "g").is_err());
        assert!(check("new", &keys("cmd-q")).is_err());
        assert!(check("new", &keys("cmd-1")).is_err());
        assert!(check("new", &keys("cmd-k")).is_err());
        assert!(check("new", &keys("cmd-shift-n")).is_ok());
        assert_eq!(symbols("cmd-shift-g"), "⇧ ⌘ G");
        assert_eq!(symbols("cmd-alt-g"), "⌥ ⌘ G");
        let windows = shown(&keys("cmd-shift-g")) == "Ctrl+Maj+G";
        assert_eq!(windows, cfg!(windows));
    }
    #[test]
    fn mac_symbols_are_spelled_for_windows() {
        for (mac, windows) in [
            ("Projets  ⌘ B", "Projets  Ctrl+B"),
            ("⌘1", "Ctrl+1"),
            ("⌥⌘↑ ↓", "Ctrl+Alt+↑ ↓"),
            ("Réglages  ⌘ ,", "Réglages  Ctrl+,"),
            ("⇧ ↵ pour une ligne", "Maj+Entrée pour une ligne"),
            (
                "⌘ P   Fichier     ⇧ ⌘ F   Texte",
                "Ctrl+P   Fichier     Ctrl+Maj+F   Texte",
            ),
            ("avec ⌘P pour voir", "avec Ctrl+P pour voir"),
            ("Accueil", "Accueil"),
        ] {
            assert_eq!(spelled(mac), windows);
        }
    }
}
