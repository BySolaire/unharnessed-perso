//! Local setup. Checking a path never launches the executable.
use super::*;
use std::path::Path;
#[cfg(windows)]
fn executable(p: &Path) -> bool {
    p.is_absolute() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) && p.is_file()
}
#[cfg(unix)]
fn executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.is_absolute()
        && p.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}
fn config() -> Option<PathBuf> {
    workspace::directory().map(|p| p.join("desktop-cli.json"))
}
pub fn binary() -> Option<PathBuf> {
    if let Some(bin) = std::env::var_os("UNHARNESSED_BIN").map(PathBuf::from) {
        return executable(&bin).then_some(bin);
    }
    if let Some(p) = config().filter(|p| {
        p.symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() < 8192)
    }) && let Ok(raw) = std::fs::read(p)
        && let Ok(bin) = serde_json::from_slice::<PathBuf>(&raw)
    {
        if executable(&bin) {
            return Some(bin);
        }
        // Never another CLI of this computer than the one that was chosen.
        return engine::cli();
    }
    engine::cli().or_else(|| find(sys::CLI))
}
/// Whether the user chose a CLI instead of the one of the app.
pub fn chosen() -> bool {
    engine::cli().is_some() && !engine::used()
}
fn forget() -> std::io::Result<()> {
    match config().map(std::fs::remove_file) {
        Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
/// Usual install folders, then PATH. A Finder launch has a very short PATH.
pub fn find(name: &str) -> Option<PathBuf> {
    let mut paths = sys::tools();
    if let Some(p) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&p))
    }
    paths
        .into_iter()
        .map(|p| p.join(name))
        .find(|p| executable(p))
}
fn named(p: &Path) -> bool {
    p.file_name().is_some_and(|n| {
        if sys::WINDOWS {
            n.eq_ignore_ascii_case(sys::CLI)
        } else {
            n == sys::CLI
        }
    })
}
fn remember(p: &Path) -> Result<(), String> {
    if !executable(p) || !named(p) {
        return Err(format!("Choisis un exécutable nommé {}.", sys::CLI));
    }
    let file = config().ok_or("Dossier indisponible")?;
    workspace::atomic(&file, &serde_json::to_vec(p).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}
impl Desk {
    /// Back to the CLI of the app, or look for one again when it has none.
    pub fn detect_cli(&mut self, cx: &mut Context<Self>) {
        self.setup_note = None;
        if chosen()
            && let Err(e) = forget()
        {
            self.setup_note = Some(format!("Choix non modifié · {e}"));
        }
        self.cli = binary();
        engine::prepare();
        cx.notify()
    }
    pub fn select_cli(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.choosing {
            return;
        }
        if std::env::var_os("UNHARNESSED_BIN").is_some() || !self.store.writable() {
            self.setup_note =
                Some("UNHARNESSED_BIN prioritaire ou espace en lecture seule.".into());
            cx.notify();
            return;
        }
        self.choosing = true;
        let response = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choisir le CLI".into()),
        });
        cx.spawn_in(w,async move|desk,cx|{let res=response.await;let _=desk.update_in(cx,|s,w,cx|{s.choosing=false;cx.notify();let Ok(Ok(Some(files)))=res else{return};let Some(p)=files.first().cloned()else{return};
            if !executable(&p)||!named(&p){s.setup_note=Some(format!("Sélectionne le fichier exécutable {}.",sys::CLI));return}
            let answer=w.prompt(PromptLevel::Warning,"Utiliser cet exécutable de confiance ?",Some(&format!("{}\nLe CLI pourra lire et modifier les projets ouverts. Les sessions déjà lancées ne changent pas.",p.display())),&[PromptButton::cancel("Annuler"),PromptButton::new("Utiliser")],cx);
            cx.spawn(async move|desk,cx|{if answer.await==Ok(1){let _=desk.update(cx,|s,cx|{s.setup_note=Some(remember(&p).err().unwrap_or_else(||"CLI enregistré pour les prochaines sessions.".into()));s.cli=binary();cx.notify()});}}).detach();
        });}).detach()
    }
    pub fn guide(&self, cx: &mut Context<Self>) -> Div {
        let cli = self.cli.clone();
        let mut panel=ui::popover().w(px(554.)).p_5().gap_3()
            .child(row().gap_2().child(ui::brand(23.)).child(div().flex_1()).child(label(concat!("Perso · ",env!("CARGO_PKG_VERSION")))).child(ui::action("close","Fermer").on_click(cx.listener(|s,_,w,cx|s.close_overlay(w,cx)))))
            .child(div().text_size(px(23.)).child("Préparer ton espace de travail"))
            .child(label(if engine::used(){"01   ·   MOTEUR INCLUS"}else{"01   ·   CLI UNHARNESSED"}).text_color(rgb(ICE)))
            .child(label(if engine::used(){"Fourni et mis à jour avec l’app.".into()}else{cli.as_ref().map(|p|p.display().to_string()).unwrap_or_else(||"CLI non détecté · installe-le puis sélectionne l’exécutable.".into())}).truncate())
            .child(row().gap_1().child(icon_btn("Choisir le CLI…","term",ICE).on_click(cx.listener(|s,_,w,cx|s.select_cli(w,cx)))).child(btn(if chosen(){"Utiliser celui de l’app"}else{"Détecter"}).on_click(cx.listener(|s,_,_,cx|s.detect_cli(cx)))).when(!engine::used(),|d|d.child(btn("Site officiel ↗").on_click(|_,_,cx|cx.open_url("https://unharnessed.dev/fr")))))
            .when_some(self.setup_note.clone(),|d,t|d.child(label(t).text_color(rgb(ICE))))
            .when_some(engine::notice(),|d,(text,failed)|d.child(row().gap_2().child(label(text).flex_1().text_color(rgb(if failed{look::DANGER}else{ICE}))).when(failed,|d|d.child(btn("Réessayer").on_click(|_,_,_|engine::prepare())))))
            .child(label("02   ·   FOURNISSEURS").text_color(rgb(ICE)))
            .child(row().child(label("Les identifiants sont gérés par le CLI.").flex_1()).when(cli.is_some(),|d|d.child(icon_btn("Réglages","adjust",ICE).on_click(cx.listener(|s,_,w,cx|s.toggle_settings(w,cx))))))
            .child(label("03   ·   PROJET DE CONFIANCE").text_color(rgb(ICE)))
            .child(label("L’agent et le terminal peuvent modifier les fichiers et exécuter des commandes. Pour isoler deux tâches, crée un worktree par branche."))
            .child(row().gap_2().child(label(shortcuts::hint("⌘ P   Fichier     ⇧ ⌘ F   Texte     ⇧ ⌘ M   Agents")).flex_1()).when(cli.is_some(),|d|d.child(icon_btn("Ouvrir un projet","folder",ICE).on_click(cx.listener(|s,_,w,cx|{s.close_overlay(w,cx);s.open(&OpenProject,w,cx)})))));
        if cfg!(feature = "sparkle") {
            panel =
                panel.child(btn("Vérifier les mises à jour…").on_click(|_, _, _| check_updates()))
        }
        col()
            .absolute()
            .inset_0()
            .size_full()
            .justify_center()
            .items_center()
            .occlude()
            .bg(rgba(0x00000088))
            .child(motion::appear(panel, "guide-in", 170, 6.))
    }
}
#[cfg(feature = "sparkle")]
unsafe extern "C" {
    fn uh_start();
    fn uh_check();
}
pub fn updates() {
    #[cfg(feature = "sparkle")]
    unsafe {
        uh_start()
    }
}
fn check_updates() {
    #[cfg(feature = "sparkle")]
    unsafe {
        uh_check()
    }
}
