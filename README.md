# Unharnessed Perso

Application macOS native (Rust et GPUI) pour l’agent [Unharnessed](https://github.com/unharnessed-agent/Unharnessed) : conversations, fichiers, terminal et revue Git au même endroit.

**Projet personnel et non officiel**, sans affiliation avec Unharnessed. Préversion de test. Ce dépôt sert au téléchargement et ne contient pas le code source.

## [Télécharger la dernière version](https://github.com/BySolaire/unharnessed-perso/releases)

**Il te faut** un Mac Apple Silicon et le CLI Unharnessed installé. Testée sur macOS 27.2.

## Installation

1. Ouvre le ZIP et glisse l’app dans **Applications**.
2. Essaie de l’ouvrir. macOS la bloque, car elle n’est pas notariée par Apple.
3. Va dans **Réglages Système → Confidentialité et sécurité**, puis clique sur **Ouvrir quand même**.
4. Ouvre un dossier de projet avec **⌘O**, ou écris sans projet avec **Nouveau fil**. Si le CLI n’est pas détecté, clique sur **Configurer le CLI**.

## À savoir

- Le CLI exécute ses commandes sans demander d’autorisation, avec tes droits. Ouvre uniquement des projets de confiance. Tu peux limiter ce qu’un agent modifie à côté du réglage d’effort : **Lecture seule** ou **Projet**.
- L’app utilise les sessions et réglages habituels du CLI. N’ouvre pas la même session ailleurs en même temps.
- Les brouillons sont enregistrés en clair sur ton Mac.

Un problème ou une idée ? [Ouvre une issue](https://github.com/BySolaire/unharnessed-perso/issues).
