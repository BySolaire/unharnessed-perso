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
pub fn key(s: &Shortcut) -> String {
    theme::current()
        .keys
        .get(s.id)
        .filter(|k| Keystroke::parse(k).is_ok())
        .cloned()
        .unwrap_or_else(|| s.key.into())
}
pub fn bind(cx: &mut App) {
    cx.bind_keys(LIST.iter().filter_map(|s| binding(s.id, &key(s))));
}
/// `cmd-shift-g` as shown in menus: `⇧ ⌘ G`.
pub fn shown(key: &str) -> String {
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
    if custom.is_empty() {
        return None;
    }
    LIST.iter()
        .filter(|s| custom.contains_key(s.id))
        .find_map(|s| {
            let head = text.strip_suffix(&shown(s.key))?;
            // `⌘ G` is also the end of `⇧ ⌘ G`, another shortcut.
            let longer = ["⇧ ", "⌥ ", "⌃ "].iter().any(|m| head.ends_with(m));
            (!longer).then(|| format!("{head}{}", shown(&key(s))))
        })
}
pub fn check(id: &str, key: &str) -> Result<(), String> {
    let k = Keystroke::parse(key).map_err(|_| "Raccourci non reconnu.".to_owned())?;
    if !k.modifiers.platform && !k.modifiers.control {
        return Err("Ajoute ⌘ ou ⌃ : une touche seule sert à écrire.".into());
    }
    let digit = k.key.len() == 1 && k.key.bytes().all(|b| b.is_ascii_digit());
    if RESERVED.contains(&key) || digit && k.modifiers.platform {
        return Err(format!("{} est réservé.", shown(key)));
    }
    match LIST.iter().find(|s| s.id != id && self::key(s) == key) {
        Some(s) => Err(format!("{} sert déjà à « {} ».", shown(key), s.label)),
        None => Ok(()),
    }
}
#[cfg(test)]
mod tests {
    use super::{LIST, check, shown};
    #[test]
    fn defaults_are_unique_and_valid() {
        for s in LIST {
            assert_eq!(check(s.id, s.key), Ok(()), "{}", s.id);
        }
    }
    #[test]
    fn refuses_plain_reserved_and_taken_keys() {
        assert!(check("new", "g").is_err());
        assert!(check("new", "cmd-q").is_err());
        assert!(check("new", "cmd-1").is_err());
        assert!(check("new", "cmd-k").is_err());
        assert!(check("new", "cmd-shift-n").is_ok());
        assert_eq!(shown("cmd-shift-g"), "⇧ ⌘ G");
        assert_eq!(shown("cmd-alt-g"), "⌥ ⌘ G");
    }
}
