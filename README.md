# Unharnessed Perso

Application native (Rust et GPUI) pour macOS et Windows, au service de l’agent [Unharnessed](https://github.com/unharnessed-agent/Unharnessed) : conversations, fichiers, terminal, revue Git et pull requests au même endroit. Version 2.15.2 (build 40).

**Projet personnel et non officiel**, sans affiliation avec Unharnessed. Préversion de test, open source sous [licence MIT](LICENSE), comme le projet d’origine.

## Installation

Tout est inclus : l’app, le CLI Unharnessed et ce qu’il lui faut. [Télécharge la dernière version](https://github.com/BySolaire/unharnessed-perso/releases), ouvre-la, connecte ton compte et écris.

- **Mac** (Apple Silicon, testée sur macOS 27.2) : ouvre le fichier `.dmg` et glisse l’app dans **Applications**. Si macOS la bloque au premier lancement, va dans **Réglages Système → Confidentialité et sécurité**, puis clique sur **Ouvrir quand même** : l’app n’est pas notariée par Apple.
- **Windows** (préversion, Windows 10 ou 11 64 bits) : ouvre le fichier `-setup.exe`. Aucun droit administrateur n’est demandé. Si SmartScreen le bloque, clique sur **Informations complémentaires → Exécuter quand même** : l’app n’est pas signée.

Au premier lancement, l’app prépare son propre Python en arrière-plan. Il faut Internet cette fois-là, et environ 500 Mo de disque. Tu peux déjà te servir de l’app pendant ce temps.

Il te faut un compte Claude, ChatGPT, Copilot ou Grok, une clé API (Gemini, OpenRouter, Mistral…) ou un modèle local. Git est facultatif : il sert à la revue des changements, aux branches et aux pull requests.

**Mises à jour** : à partir de la 2.14.0, l’app les télécharge en arrière-plan et affiche **Mettre à jour**. Sans clic, elle les installe quand tu la quittes. Détails dans le [guide](GUIDE.md#2140--mises-à-jour-intégrées).

Le CLI exécute ses commandes sans demander d’autorisation, avec tes droits. Ouvre uniquement des projets de confiance.

Les raccourcis de cette page sont ceux du Mac. Sous Windows, **⌘** devient **Ctrl** et l’app affiche les bonnes touches. Les accès **Lecture seule** et **Projet** n’existent que sur macOS. Différences dans le [guide](GUIDE.md#windows-préversion).

Un problème ou une idée ? [Ouvre une issue](https://github.com/BySolaire/unharnessed-perso/issues).

## Accès de l’agent

À droite de l’effort : **Lecture seule**, **Projet** ou **Accès complet** (par défaut). C’est macOS qui refuse les écritures, pas une consigne donnée à l’agent. Détails et limites dans le [guide](GUIDE.md#2110--accès-de-lagent).

## Projets et discussions

**Nouveau fil** (**⌘N**) ouvre un fil dans le projet affiché, ou sans projet depuis l’accueil. Les fils sans projet sont rangés sous **Discussions**. Détails dans le [guide](GUIDE.md#2100--projets-et-discussions).

## Liens

Les adresses web s’affichent dans la couleur d’accent, avec le logo du site. Un clic les ouvre. Dans la zone de rédaction, clique sur le logo, ou **⌘-clic** sur l’adresse. Détails dans le [guide](GUIDE.md#2120--liens-et-code-ouvert).

## Une seule pastille

Travail en cours, autorisation, question, limite d’usage, erreur, connexion perdue et file s’affichent au même endroit, juste au-dessus de la zone de rédaction. Un clic déplie la pastille quand elle a plus à montrer. Pour refuser une autorisation et corriger l’agent, écris simplement ta réponse. Détails dans le [guide](GUIDE.md#290--une-seule-pastille).

## Rediriger un agent qui travaille

Pendant un tour, **Entrée** envoie le message tout de suite : l’agent le lit à sa prochaine étape, sans s’arrêter. **⌘Entrée** le garde pour après le tour. Les deux acceptent les images et les fichiers.

## Modèles et rôles

Tout passe par Unharnessed. **⌘E** ouvre ses modèles, triés par famille puis du plus récent au plus ancien.

Des rôles, chacun avec son modèle, peuvent se relayer dans un chat :

> @architecte propose un plan, puis @codeur réalise-le

## Quotas restants

Ce qu’il reste sur tes abonnements Claude, ChatGPT et Grok s’affiche en anneaux, en bas à gauche. Au survol, l’app te dit si ça tiendra jusqu’au renouvellement. Pour le savoir, elle envoie le jeton enregistré par le CLI au fournisseur concerné, et à lui seul. Détails et vie privée dans le [guide](GUIDE.md#2150--quotas-restants).

## Pull requests

Dans un projet GitHub, **Créer la PR** s’affiche au-dessus de la zone de rédaction. Une carte montre ce qui partirait, puis suit l’envoi, les conflits, les vérifications et la fusion. Rien ne part avant ton clic. Il faut `gh`, connecté. Détails et limites dans le [guide](GUIDE.md#2150--pull-requests).

## Menu d’un fil

Clic droit sur un fil, ou **…** au survol : tu peux le remettre à plus tard, le dupliquer, changer de modèle, passer la main à un rôle ou l’ouvrir dans sa propre fenêtre. Détails dans le [guide](GUIDE.md#2150--menu-des-fils).

## Suggestions et réglages

Quand l’agent a fini, ta prochaine réponse probable s’affiche en gris : **Tab** la reprend, et rien n’est envoyé sans toi. Chaque suggestion est une petite requête au modèle du fil, comptée dans ton quota. Pour les arrêter : **Réglages → Général → Rédaction**. Détails dans le [guide](GUIDE.md#2150--réponses-suggérées).

Rôles, thèmes et raccourcis se règlent avec **⌘,**. Détails et limites dans le [guide](GUIDE.md#270--tout-passe-par-unharnessed).

## Retrouver un message ou un favori

- **⌘F** ou la loupe de la barre latérale : recherche locale parmi les conversations non archivées de cet espace Perso, tous projets confondus. Par exemple, `Halo contraste` permet de combiner le nom d’un projet et un mot du message.
- **↑ / ↓** pour choisir, **Entrée** pour voir le résultat. Une conversation ouverte défile jusqu’au message. Si l’agent est en veille, tu vois l’extrait sans le démarrer. **Reprendre** est une action distincte.
- **⌘D** ajoute ou retire la conversation active ou la ligne sélectionnée dans la recherche. Les anciennes épingles sont déjà des favoris. Le filtre **Favoris** garde la requête ; un accès direct apparaît à gauche dès le premier favori visible.
- La recherche ne lance pas le CLI et ne crée pas d’index permanent. Elle lit les messages accessibles dans cet espace, pas les brouillons, les outils ni les autres sessions du CLI. Les limites et le signalement des résultats partiels sont détaillés dans le [guide](GUIDE.md).

## Essentiel

Onglets réordonnables, rédaction adaptative et inspection en lecture seule (**⌘J**). **⌥⌘G** bascule entre verre natif et mat. Voir le [guide](GUIDE.md) pour les limites de l’aperçu et les autorisations.

## Retrouver un onglet

1. Ouvre un dossier de confiance avec **⌘O**. Prépare un brouillon sans l’envoyer.
2. **⌘W** masque l’onglet sans arrêter le travail en cours. La croix d’un onglet en arrière-plan le masque sans changer la sélection.
3. **⇧⌘T** rouvre la dernière vue masquée à son ancienne position, si possible. Répète le raccourci pour remonter les 20 dernières fermetures. Tu peux aussi cliquer sur **Rouvrir** à l’accueil ou chercher « Rouvrir » avec **⌘K**.
4. Après un redémarrage, la vue rouverte reste **en veille**. Tu peux copier son brouillon ou cliquer sur **Reprendre** pour lancer le CLI. La réouverture ne crée pas de session, n’envoie pas le brouillon et ne reprend pas la file en pause.

Une conversation déjà rouverte par la barre latérale ou archivée sort de la liste des fermetures. La limite de 20 concerne uniquement le raccourci, pas tes conversations. [Guide détaillé](GUIDE.md) · [Raccourcis](GUIDE.md#raccourcis-et-saisie)

## Données et limites

- L’application utilise `~/Library/Application Support/Unharnessed Perso/` (sous Windows, `%APPDATA%\Unharnessed Perso\`) pour les onglets, les projets récents, les brouillons, la visite initiale et le chemin du CLI sélectionné. Elle ne migre pas l’espace `Atelier`. `UH_PERSO_STATE_DIR` permet de choisir un autre chemin absolu ; `UH_DESKTOP_STATE_DIR` est ignoré.
- Les sessions, fournisseurs et réglages du **CLI** restent partagés par défaut avec les autres clients. Évite de modifier la même session ou les mêmes fichiers simultanément. En accès complet, le CLI peut lire et modifier tout ce que tu peux modifier, et exécuter des commandes. Les accès **Lecture seule** et **Projet** limitent les écritures, pas la lecture ni le réseau.
- Les aperçus et les brouillons sont stockés en clair. N’y laisse pas de secrets. Les pièces jointes et les modifications de fichiers non enregistrées ne sont pas restaurées après un redémarrage.

## Compilation locale

Prérequis : macOS, Rust compatible avec l’édition 2024, Xcode avec Metal. `bundle.sh` télécharge le CLI et `uv` aux versions et empreintes de `packaging/engine.txt`. Pour utiliser un autre CLI, passe par **⌘K → Guide** ou indique son chemin absolu dans `UNHARNESSED_BIN`.

```sh
cargo fmt --check
cargo check --locked
cargo test --locked
bash bundle.sh
(cd dist/2.15.2 && shasum -a 256 -c *.sha256)
open "dist/2.15.2/Unharnessed Perso.app"
```

Si une version précédente est encore ouverte, quitte-la normalement avant de lancer la 2.15.2. Les deux utilisent le même espace Perso, protégé par un verrou.

L’app, le ZIP et le DMG sont produits dans `dist/2.15.2/`. Signature ad hoc uniquement, sans notarisation. Une version compilée ainsi se met à jour comme les autres ; la version de dev, jamais. `scripts/publier.sh` signe et publie les fichiers que GitHub a fabriqués et essayés.

Validation du build 40 : tests locaux, puis installation, premier lancement et mise à jour sur un Mac et un PC neufs (`.github/workflows`). Le build 35 a aussi passé un essai réel avec deux rôles Unharnessed (Claude et GPT) : modèle imposé, reprise de session et réglages par défaut inchangés. Il n’est jamais lancé par défaut : `cargo test live -- --ignored --nocapture`.

## Développer depuis l’app

La version stable de `/Applications` sert à travailler ; la version de dev s’ouvre dans une deuxième fenêtre.

```sh
bash scripts/dev.sh      # compile et lance la version de dev
bash scripts/install.sh  # compile et installe la version stable
```

- La version de dev garde ses onglets et brouillons dans `~/.uh-perso-dev`. Les sessions et réglages du CLI restent partagés : n’ouvre pas la même conversation dans les deux fenêtres.
- `install.sh` ne ferme pas l’app. Attends la fin des agents, quitte-la avec **⌘Q**, relance-la, puis clique sur **Reprendre**.
- La version remplacée est gardée dans `dist/precedente/`. Pour y revenir, quitte l’app et remets cette copie dans `/Applications`.

## Licence

Le code est sous [licence MIT](LICENSE). Les polices, icônes et bibliothèques gardent leur propre licence, indiquée ci-dessous. Le nom et le logo Unharnessed, comme les logos des services, appartiennent à leurs propriétaires.

Les icônes du dossier `assets/lunicons/` viennent de [Lunicons](https://lunicons.app) et ne sont pas couvertes par la licence de ce projet. Tu peux les utiliser dans ce projet et ses forks. Pour t’en servir ailleurs, il faut [une licence Lunicons](https://lunicons.app/license).

## Crédits

[Logo Unharnessed](assets/LICENSE-Unharnessed) · [GPUI et éditeur](LICENSE-GPUI) · [Atelier Grotesk, dérivée d’Overused Grotesk](assets/OFL.txt) · [Lunicons](assets/LICENSE-Lunicons) · [Logos et fichiers](assets/LICENSE-Icons) · [Alacritty](assets/LICENSE-Alacritty) · [Similar](assets/LICENSE-Similar) · [uv](assets/LICENSE-uv).
