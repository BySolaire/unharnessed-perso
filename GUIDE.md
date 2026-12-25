# Guide d’Unharnessed Perso et historique de Glacier

[Retour à la présentation](README.md) · [Installation](README.md#compilation-locale) · [Raccourcis](#raccourcis-et-saisie) · [Distribution](#distribution-macos)

## 2.14.0 · Mises à jour intégrées

- **En arrière-plan** : l’app regarde les versions publiées sur GitHub peu après son ouverture, puis toutes les cinq heures. Elle télécharge et vérifie la nouvelle sans rien interrompre.
- **Mettre à jour**, en bas de la barre latérale, apparaît seulement quand tout est prêt. Au clic, l’app se ferme et se rouvre avec tes onglets et brouillons. Si un agent travaille, elle attend la fin de son tour ; un deuxième clic annule. Un fichier non enregistré ou un terminal ouvert donne lieu à la question habituelle. Aussi dans **⌘K**.
- **Sans clic**, elle s’installe quand tu quittes l’app, sans la rouvrir.
- **Signature** : une version n’est acceptée que si elle porte la signature du projet et correspond exactement à ce qui a été signé. Une version plus ancienne n’est jamais proposée.
- **En cas d’échec** : sur Mac, après un clic sur **Mettre à jour**, l’ancienne version revient si la nouvelle ne s’ouvre pas. Une version qui a échoué n’est plus installée seule : le bouton mène à sa page.
- **Limites** : les fils se rouvrent en veille, avec **Reprendre**. Il faut que l’app soit dans **Applications**, ou installée avec le `Setup.exe` ; sinon le bouton ouvre la page de téléchargement. macOS peut redemander l’accès au micro après une mise à jour.
- **Vie privée** : GitHub voit la demande et ton adresse IP, sans identifiant. Pour l’arrêter : **Réglages → Général → Mises à jour**.

## 2.13.0 · Tout inclus et premier lancement

- **Moteur inclus** : l’app contient le CLI Unharnessed 0.0.11 et `uv`. Ils sont mis à jour avec elle. Un CLI choisi dans **⌘K → Guide** garde la priorité ; **Utiliser celui de l’app** revient en arrière.
- **Python** : préparé une fois, au premier lancement, dans `~/.unharnessed/perso/`. Il est séparé de celui d’un CLI installé à part, pour que deux versions ne se reconstruisent pas l’une l’autre. Comptes, sessions et réglages restent communs. L’avancement s’affiche en bas à gauche ; en cas d’échec, **Réessayer** est dans le guide.
- **Accueil** en quatre étapes : bienvenue, compte, projet, prêt. Un clic sur un compte ouvre sa page de connexion, puis l’app revient seule. **Commencer** ouvre un fil prêt à écrire.
- **Sans compte** : le fil propose **Connecter un compte** à la place du modèle. Un message envoyé trop tôt reste dans la zone de rédaction.
- **Git absent** : la carte du projet propose de l’installer. Rouvre l’app ensuite.
- **Désinstaller sous Windows** retire l’app et son Python. Les conversations et les comptes restent dans `~/.unharnessed`.

## Windows (préversion)

Même app et mêmes données de session que sur macOS. Ce qui change :

- **Accès de l’agent** : **Accès complet** uniquement. Les deux autres reposent sur le bac à sable de macOS. Un fil réglé sur un accès limité refuse de démarrer plutôt que de tourner sans limite.
- **Raccourcis** : **Ctrl** remplace **⌘**. Exceptions : **Alt+← / Alt+→** pour la page précédente ou suivante, **Ctrl+T** pour le terminal, **Ctrl+Page préc. / Page suiv.** pour changer de conversation, **Ctrl+Y** pour rétablir. Sur un AZERTY, les onglets 1 à 9 répondent sans Maj. Tout le reste se change dans les réglages.
- **Terminal** : PowerShell 7 s’il est installé, sinon celui de Windows. Quand il a le focus, **Ctrl** avec une lettre va au shell (**Ctrl+C** interrompt) ; **Ctrl+V** colle et **Ctrl+T** masque le terminal.
- **Dictée** : le micro ouvre la saisie vocale de Windows (**Win+H**). L’app n’entend rien elle-même.
- **Apparence** : rendu mat, sans Liquid Glass. L’app suit les réglages Windows « Effets d’animation » et « Effets de transparence ».
- **Fichiers** : les liens symboliques et les jonctions dans un projet ne s’ouvrent pas dans l’éditeur de l’app.

Compiler sur un PC demande Rust, les outils C++ de Visual Studio et le SDK Windows. Avec Inno Setup 6, `./bundle.ps1` produit l’installateur et le ZIP dans `dist/`. Le workflow `.github/workflows/windows.yml` teste l’app, l’installe et parcourt le premier lancement sur une machine Windows de GitHub, sans rien publier.

## 2.12.0 · Liens et code ouvert

- **Liens** : une adresse `http` ou `https` est reconnue dans les réponses, dans tes messages et dans la zone de rédaction, même sans mise en forme. Elle prend la couleur d’accent. Le logo remplace `https://` à l’écran ; ce que tu envoies ou copies garde l’adresse complète. Les blocs de code ne changent pas.
- **Ouvrir** : un clic dans le fil ; l’infobulle montre l’adresse complète. Dans la zone de rédaction, clique sur le logo ou **⌘-clic** sur l’adresse. Un clic simple place le curseur.
- **Logos** : ceux des sites courants sont dans l’app. Pour les autres, l’app demande le sien au site, une fois, sans cookie ni service tiers, puis le garde 30 jours dans `sites/`. **Le site voit donc une visite depuis ton adresse IP dès que son lien s’affiche**, même sans clic. Les adresses locales, les adresses IP et les réseaux privés courants (`.local`, `.lan`, `.internal`…) ne sont jamais contactés. Un globe remplace un logo introuvable.
- Dans une colonne de tableau centrée ou alignée à droite, le lien est coloré et cliquable, mais sans logo.
- **Code ouvert** : licence MIT, sur [GitHub](https://github.com/BySolaire/unharnessed-perso).

## 2.11.0 · Accès de l’agent

Le CLI 0.0.10 n’a pas de réglage d’accès et ne demande jamais d’autorisation. L’app lance donc l’agent dans le bac à sable de macOS (`sandbox-exec`), qui s’applique aussi à toutes les commandes qu’il démarre.

- **Lecture seule** : aucune écriture dans tes fichiers, projet compris. Une compilation échoue donc si elle écrit dans le projet.
- **Projet** : écriture dans le dossier du fil et les données Git de son dépôt. Les caches de paquets (Cargo, npm, `~/.cache`, `~/Library/Caches`) restent ouverts pour que les compilations fonctionnent.
- **Accès complet** : aucune limite. C’est le réglage par défaut et celui des fils existants.
- Les dossiers temporaires et `~/.unharnessed` (sessions et réglages du CLI) restent modifiables dans tous les cas. La lecture des fichiers et le réseau ne sont pas limités : c’est un garde-fou contre les erreurs, pas une protection contre un programme malveillant.
- L’accès est propre à chaque fil et vaut pour tous ses rôles. Un nouveau fil reprend le dernier choisi. Le terminal de l’app n’est pas concerné.
- Changer d’accès redémarre l’agent sur la même session, à la fin du tour en cours s’il travaille. La conversation est conservée ; ses tâches de fond s’arrêtent.

## 2.10.0 · Projets et discussions

- **Barre latérale** : **Nouveau fil**, puis les projets avec leurs fils, puis les discussions. Un clic sur un projet ou sur **Discussions** replie la section. Les projets récents sans fil ouvert suivent les autres ; un clic y démarre un fil.
- **Fil sans projet** : le **+** de **Discussions**, **Sans projet** sur l’accueil, « Nouveau fil sans projet » dans **⌘K**, ou **⌘N** depuis l’accueil ou une discussion. L’agent travaille alors dans le dossier `discussions/` de l’espace Perso, commun à toutes les discussions. Ce n’est pas un bac à sable : il peut toujours agir ailleurs.
- **Logos** : la famille de modèles qui a répondu dans le fil. S’il y en a eu plusieurs, les deux dernières, la plus récente devant. Pour les anciens fils, elles sont lues dans le fichier de session.
- **À droite d’un fil** : point orange s’il t’attend, orbe s’il travaille, point bleu s’il y a du nouveau, marque-page pour un favori. L’infobulle donne la commande ou la question en attente.
- **Outils** : tout marquer comme lu, trier par état (À toi, Au repos, En cours, comme en 2.9.0), ouvrir un projet.

## 2.9.0 · Une seule pastille

- **La pastille**, au-dessus de la zone de rédaction, remplace les bandeaux empilés. Elle montre une chose à la fois, la plus urgente d’abord : autorisation, erreur, limite d’usage, question, connexion perdue, travail en cours, file. Un clic la déplie : étape, commande en cours, redirections et messages en attente.
- **Autorisation** : **Refuser** ou **Autoriser**, ou écris un message pour refuser et rediriger l’agent. Elle n’apparaît que si le CLI la demande ; la version 0.0.10 ne le fait pas.
- **Question** : l’app demande aux agents de terminer par un bloc de choix quand ils ne peuvent pas continuer sans toi. Clique sur un choix, tape son chiffre quand la zone de rédaction est vide, ou écris une autre réponse. Sur un clavier où les chiffres demandent Maj (AZERTY), la touche affichée est **⇧ 1**.
- **Limite d’usage** : si le fournisseur donne l’heure de retour, **Reprendre au retour** relance l’agent à ce moment-là, tant que l’app reste ouverte. Sans heure donnée, l’app n’en invente pas et propose **Réessayer**.
- **Dictée** : le micro écrit pendant que tu parles, sans rien envoyer. Les derniers mots peuvent encore changer. macOS demande l’accès au micro et à la reconnaissance vocale la première fois. Indisponible dans la version de dev.
- **Barre latérale par statut** : À toi, En cours, Au repos. Sous le titre, la commande ou la question qui t’attend.
- **Carte du projet** : branche, changements, terminal et contexte. Elle s’affiche à côté du fil s’il y a la place, sinon avec l’anneau de la barre de titre. Session et semaine des abonnements n’y sont pas : le CLI ne les fournit pas.
- **Ouvrir à côté** (**⇧⌘B**) : une lettre par outil. Les outils Git ne sont proposés que dans un dépôt.
- **Réglages** : à côté des conversations, avec une recherche.

## 2.8.1 · Finitions de la zone de rédaction

- Un seul bouton plein à la fois : la flèche s’il y a un message à envoyer, sinon le carré d’arrêt pendant un tour. Quand un agent travaille, la file est à gauche de la flèche, dans la même pastille.
- L’anneau du contexte devient ambre au-delà de 85 %.
- Le fond animé de l’accueil et des chats vides descend jusqu’en bas du panneau.

## 2.8.0 · Redirection et captures

- **Rediriger** : pendant un tour, **Entrée** ou la flèche donne le message à l’agent sans l’interrompre. Il apparaît au-dessus de la zone de rédaction, puis dans le fil quand l’agent le lit, à sa prochaine étape. Un outil déjà lancé se termine d’abord. Si le tour finit avant la lecture, le message passe en tête de la file.
- **Mettre en file** : **⌘Entrée** ou l’icône de file, à gauche de la flèche. L’éclair d’un message en attente l’envoie tout de suite à l’agent. Un message adressé à un autre rôle attend toujours son tour.
- La file garde les images et les fichiers, y compris après un redémarrage. Un fichier est lu au moment de l’envoi ; s’il manque ou dépasse la limite, la file se met en pause avec la raison.
- Les images envoyées sont affichées au-dessus du texte. Un clic les agrandit : ←/→ pour passer de l’une à l’autre, Échap pour fermer, **Ouvrir dans Aperçu** pour l’original. Elles reviennent aussi à la réouverture d’une conversation ; les autres fichiers joints n’y sont pas affichés, car le CLI ne les renvoie pas.
- L’app garde une copie privée des images dans `pictures/`, pendant 60 jours : supprimer la capture d’origine ne la fait pas disparaître du fil.

## 2.7.1 · Défilement

- La molette fait défiler le fil sur toute sa largeur, y compris dans les marges à côté du texte.

## 2.7.0 · Tout passe par Unharnessed

L’app n’utilise que le CLI Unharnessed. Les versions 2.5 et 2.6 pilotaient aussi Claude Code, Codex, `agy` et Grok : ces connexions sont retirées, avec les réglages qui n’existaient que chez eux (Ultracode, mode rapide, accès au projet, usage des abonnements).

### Choisir un modèle

- Le bouton à droite de la zone de rédaction (**⌘E**) réunit le modèle et l’effort. À gauche, les favoris puis une icône par famille : Claude, GPT, Gemini, Grok et les autres si tu les connectes. **+** ouvre **Réglages → Fournisseurs**.
- Dans une famille, la dernière version de chaque gamme vient d’abord, puis les versions précédentes. Un modèle listé deux fois par le CLI n’apparaît qu’une fois. Le tri se fonde sur le numéro de version du nom.
- La recherche porte sur toutes les familles. L’étoile ajoute un favori. **⌘1** à **⌘9** choisissent une ligne quand le panneau est ouvert. ↑/↓ parcourent la liste, Tab passe à l’effort, Entrée valide et Échap ferme.
- Choisir un modèle ici peut aussi changer le modèle par défaut du CLI. Un rôle ne le change pas.
- Un message envoyé pendant un changement part dès que l’agent est prêt. Le motif donné par un fournisseur en cas d’erreur est affiché.
- Favoris et dernier catalogue sont gardés dans `models.json`.
- Les agents reçoivent le PATH de ton shell, même si l’app est ouverte depuis le Finder.

### Plusieurs rôles dans un chat

- Un rôle est un agent Unharnessed avec son modèle et ses consignes. `@` les propose, puis les fichiers. Plusieurs rôles appelés dans un message répondent dans l’ordre, jamais en même temps. Si l’un échoue ou est arrêté, les suivants ne sont pas lancés.
- Un nom au milieu d’une phrase (« quel mot @codeur a-t-il ajouté ») ne donne pas la parole si un autre rôle est déjà appelé.
- Un rôle reçoit les messages échangés depuis sa dernière intervention : 48 000 caractères au plus, les plus récents d’abord, sans les réflexions ni les sorties d’outils.
- « Ne modifie aucun fichier » est une consigne donnée au modèle, pas une protection.
- Ces conversations sont enregistrées en clair par l’app dans `threads/`, à côté de `workspace.json`. Si une session a disparu, une nouvelle reçoit la conversation.

### Rôles, apparence et raccourcis

- Un rôle associe un nom, un modèle et des consignes (`roles.json`). Il peut suivre « le plus récent » d’une famille. Un changement s’applique aux conversations ouvertes, au prochain démarrage si l’agent travaille.
- **Apparence** (⌘7) : 7 accents, 4 fonds, taille du texte et largeur du fil. **Raccourcis** (⌘8) : 27 raccourcis modifiables, avec refus des doublons. Le tout est gardé dans `interface.json`.

### Messages

- Pendant un tour, une orbe animée change de forme selon l’étape : spirale (préparation), rubans (réflexion), globe balayé (lecture, recherche, analyse), spire (commande), sphère liquide (écriture), sphère qui se replie (condensation ou arrêt). Elle prend la couleur de la famille du modèle, et devient ambre et immobile quand il attend ton accord. Les étapes d’outils sont reconnues à leur titre ; un outil inconnu utilise la spire. L’animation continue si une autre app a le focus. Elle s’arrête quand la fenêtre est cachée ou avec « Réduire les animations » de macOS.
- Tableaux, liens web et texte barré sont affichés. Seuls les liens `http` et `https` sont cliquables.
- **⌘V** colle une image ou des fichiers copiés dans le Finder ; tu peux aussi les déposer dans la fenêtre. Un texte copié avec son image, depuis un tableur par exemple, est collé comme texte. Limite : 6 fichiers et 16 Mio par envoi. Les images collées sont gardées 7 jours dans `pasted/`.

## 2.4.0 · Essentiel

- **⌘B** replie la barre latérale. Glisse les onglets pour les réordonner. **Ctrl-Tab** et **Ctrl-⇧-Tab** changent d’onglet ; **⌘[** et **⌘]** parcourent l’historique de navigation. Clic droit ou Ctrl-clic pour les actions de conversation.
- **⌘L** cible le brouillon. **⇧Entrée** ajoute une ligne. Le champ grandit jusqu’à six lignes visibles (quatre en compact), puis défile. **Entrée** dans le brouillon conserve le comportement d’envoi de Perso.
- **⌘J** ouvre ou ferme l’inspection en lecture seule quand une source est disponible. La vue peut présenter la première proposition de diff ACP compatible, un fichier du dernier tour ou une entrée d’outil. Le titre indique la source. À partir de 888 points de largeur de lecture, un extrait du fil reste visible. **← / →** changent de vue quand le comparateur a le focus. **Échap** revient au fil.
- L’aperçu est borné (160 Kio par version, 1 000 lignes, 480 caractères par ligne). Il ne décrit pas nécessairement toute l’opération. Vérifie la demande avant de décider. **⇧⌘J** cible d’abord Refuser ; **Tab** change de bouton et **Entrée** valide le bouton ciblé. **Échap** quitte le choix sans répondre. Consulter le code ne donne aucune autorisation.
- **⌥⌘G** alterne verre et mat ; **⇧⌘G** reste la revue Git. Le verre AppKit nécessite macOS 26 ou ultérieur et reste interne à la fenêtre. La réduction de transparence impose le rendu opaque. **⇧⌘P** suspend ou reprend le fond ASCII.

## 2.3.0 · Recherche et favoris

- **⌘F** ouvre la recherche des conversations de l’espace local. La loupe à côté de « Perso » fait la même chose. Le bouton **⌘** de la barre de titre et **⌘K** restent dédiés à la palette de commandes. **⇧⌘F** cherche toujours dans les fichiers du projet, et **⌘F** garde sa fonction dans les réglages.
- Avec une requête vide, les favoris passent en tête, sans lecture des sessions. Tape un titre, un nom de projet, des mots d’une question ou d’une réponse. La casse et les accents français usuels sont ignorés. Les mots absents du titre et du projet doivent figurer dans **un même message**. Exemple : `Halo bleu glacier`.
- Un résultat par conversation, classé par pertinence (titre, puis contenu). À pertinence égale, les favoris sont prioritaires. Le meilleur passage est retenu, le plus récent en cas d’égalité. **↑/↓** ou **Tab/⇧Tab** pour parcourir, **Entrée** pour choisir, **Échap** pour fermer. La croix efface la recherche.
- **⌘D** ou le marque-page à droite ajoute ou retire la conversation sélectionnée. Hors recherche, **⌘D** agit sur la conversation courante. **Favoris** reprend les épingles existantes, sans nouvelle liste à synchroniser. L’archivage masque la conversation dans les deux filtres, sans supprimer son statut de favori.
- Une conversation chargée défile jusqu’au message et le signale pendant trois secondes. Pour une conversation **en veille**, l’ouverture affiche l’extrait, sans lancer l’agent. **Reprendre** ou Entrée sur cet écran lance ensuite le CLI et tente de retrouver le passage lors de la relecture. Le passage peut avoir changé. Ni le brouillon ni la file en pause ne sont envoyés automatiquement.

### Portée et limites

La recherche porte uniquement sur les conversations non archivées connues de cet espace. Elle ne parcourt ni le dossier du projet ni le catalogue complet du CLI. Pour une session plus ancienne, passe par l’historique du projet. Les brouillons, réflexions, sorties d’outils et pièces jointes non textuelles ne sont pas recherchés. Les extraits sont temporaires et la recherche n’enregistre pas d’index ni de requête dans `workspace.json`.

La recherche en arrière-plan démarre après 100 ms sans saisie. Elle peut être annulée. Les messages chargés sont échantillonnés à partir des plus récents par conversation (50 000 entrées et 16 Mio au total). En veille, les messages texte proviennent des fichiers JSONL référencés par les sessions, après contrôle de l’identifiant et du projet. Les sorties d’outils sont sautées sans être décodées : une longue session reste donc accessible. Limites : 50 000 lignes par fichier, 1 Gio parcouru et 128 Mio décodés par recherche, 32 Mio par enregistrement (images comprises), 1 Mio de texte par message. Une source manquante, invalide ou hors limite peut donner des **résultats partiels**. Une requête accepte jusqu’à 24 mots et 512 octets ; seuls les 60 premiers résultats sont affichés. Ajoute un mot ou sélectionne **Favoris** pour affiner.

## 2.2.0 · Unharnessed Perso

- **⌘W** masque la vue. **⇧⌘T** rouvre la dernière vue masquée. **Rouvrir** est également disponible dans l’accueil et **⌘K** si au moins un onglet est masqué. Le bouton de l’accueil affiche le titre quand la place le permet et l’infobulle indique le projet.
- Les 20 dernières fermetures sont mémorisées dans `workspace.json` par index de conversation et position dans la barre. Seules les vues sont mémorisées, sans dupliquer les conversations ni leur contenu. Une réouverture normale ou un archivage retire l’entrée correspondante.
- Les agents en cours continuent. Après redémarrage, la réouverture ne lance pas le CLI : **Reprendre** ou Entrée sur la vue en veille reste une action distincte. La file en pause ne redémarre pas toute seule.
- Cette copie utilise son propre dossier de préférences, son icône et l’identifiant `local.unharnessed.desktop.perso`. Le CLI externe, ses réglages et ses sessions restent partagés par défaut. Aucun import automatique depuis Desktop.

## 2.1.2 · Saisie, navigation et activité

- La zone de rédaction grandit avec les lignes visibles. Les pièces jointes longues gardent leur extension ; le survol donne le chemin complet. Le titre laisse la place aux suggestions et aux menus.
- Les sélecteurs de modèle et d’effort s’ouvrent près du bouton utilisé. La coche indique la valeur active et le fond de ligne indique le choix à valider. ↑/↓ parcourent la liste, Entrée valide et Échap annule. Les catalogues longs s’ouvrent à la hauteur du choix actif.
- Une réponse peut contenir des listes imbriquées, des cases, des citations, des titres et du code. Copier un bloc conserve le texte du bloc, y compris son éventuel saut de ligne final.
- Mission Control regroupe les conversations, les demandes d’autorisation et les informations fournies par le CLI. La présentation s’adapte quand la liste est vide. Dans les réglages, ⌘1 à ⌘5 changent de section.
- Les versions 2.1.x de Desktop partagent leur espace `Atelier`. La copie Perso utilise un espace distinct.

## Repères des versions précédentes

### 2.1.1 · Glacier — fond ASCII interactif
- À l’accueil, dans une conversation vide ou sur un onglet en veille, le fond reprend les vagues ASCII de [unharnessed.dev/fr](https://unharnessed.dev/fr). Les caractères gris ondulent et le bleu glacier suit la souris. Calcul local en Rust et dessin GPUI, sans navigateur, réseau, ni accès global aux événements de souris. Le texte reste dégagé au centre. Le décor s’efface au premier message.
- Le bouton Pause / Lecture du rail arrête ou reprend l’animation. La préférence est mémorisée et indépendante de l’ancienne teinte du paysage. « Réduire les animations » de macOS a priorité et fige le fond. Le fond est aussi suspendu quand la fenêtre est inactive.

### 2.1 · Glacier
- Les onglets, le classement par statut ou par projet et le brouillon de l’accueil sont conservés dans le fichier d’espace existant. Les onglets restaurés restent en veille. ⌘W masque un onglet sans archiver la conversation, arrêter l’agent ni vider le brouillon. ⌘B replie la liste sans masquer le rail.
- À l’accueil, écris avant de choisir un projet. Entrée propose les projets récents (↑/↓, Entrée, Échap) ou le sélecteur de dossiers. Avec un brouillon, choisir un dossier ouvre une **nouvelle** conversation et y transfère le texte sans l’envoyer. Sélectionner une conversation existante ne modifie pas son brouillon. N’ouvre que des dossiers de confiance : l’ouverture peut démarrer le CLI.
- Dans la conversation, les actions sous la réponse copient le texte, ouvrent la page des branches Git (sans création automatique) ou épinglent la conversation. L’heure de fin n’est affichée que pour un tour exécuté dans cette fenêtre. Le suivi s’appuie sur les événements réels du CLI ; la liste d’étapes nécessite des mises à jour ACP `plan` et ne simule pas de progression. Cliquer sur la durée déplie les actions.
- Flou de fenêtre natif et prise en compte des réglages d’accessibilité macOS. Pour forcer le mode opaque : `UH_REDUCE_TRANSPARENCY=1`.

### 2.0 · Glacier
- Parcours natif GPUI en six étapes au premier démarrage (hors lecture seule et récupération). ← / → : parcourir ; Entrée : action affichée, y compris « Ouvrir le projet » à la dernière étape ; Échap : passer et retrouver l’espace précédent. Revoir via l’accueil ou ⌘K → Glacier quand aucun tour ni revue bloquante n’est en cours. Seule la fin de la visite est indiquée par `glacier-v2.seen` dans le dossier d’état, sans conserver les choix intermédiaires.
- Détection du chemin du CLI sans exécution ; « Configurer les fournisseurs » lance un agent de réglages sans `session/new`. Une famille de modèles est une suggestion, pas une inscription, une preuve de disponibilité ni un changement du CLI. Après ouverture d’un projet avec une famille choisie, confirmer le modèle disponible surligné dans le sélecteur. La coche désigne le modèle actif. Une validation peut aussi modifier le réglage du CLI. La démonstration de revue est fictive, sans écriture.
- La visite guidée utilise les illustrations locales dans `assets/glacier`. L’accueil utilise désormais le champ ASCII interactif depuis la 2.1.1.
- Les demandes de catalogues ACP attendent la réponse d’initialisation. La disposition et les brouillons restent au format de la v1.7. La v2 n’ajoute ni notarisation ni service réseau de mise à jour par défaut.

⌘O : projet de confiance uniquement (le CLI peut lire et modifier le dossier et exécuter des commandes selon sa configuration). ⌘N : session supplémentaire dans le même dossier, sans isolation Git. Entrée : envoyer. Les demandes de permission ACP explicites ne proposent qu’une autorisation ponctuelle ou un refus. Cela ne constitue pas un bac à sable : le CLI peut agir sans demande ACP. Historique : liste et reprise des sessions enregistrées par le CLI dans le projet courant. Le texte des brouillons de conversation est sauvegardé localement, pas les pièces jointes ni les modifications non enregistrées de fichiers. Git : statut et diff par fichier, index et répertoire de travail distincts.

`cargo test --locked` exécute les tests locaux. Les tests marqués `ignored` appellent un vrai CLI : utiliser uniquement un environnement de test isolé. Éditeur adapté de GPUI examples/input.rs, Zed Industries (LICENSE-GPUI).

Interface : logo d’Unharnessed sous licence MIT (assets/LICENSE-Unharnessed), instances statiques dérivées d’Overused Grotesk, renommées Atelier Grotesk (assets/OFL.txt). Les dossiers récents restent dans le répertoire de préférences Atelier pour la compatibilité.

### 1.3 → 1.7 · parcours de travail

- **Revue · ⇧⌘G** : Dernier tour → Unifié ou Côte à côte, ⌥⌘↑ et ⌥⌘↓ pour passer d’un bloc à l’autre, y compris entre fichiers. Les statistiques concernent le tour initial, pas le diff Git actuel. « Ce bloc ⇄ » bascule entre un bloc et les blocs encore en attente du fichier. Les décisions déjà prises restent intactes. Les versions sont comparées en mémoire avec `similar` (licence embarquée). Les comparaisons limitées (délai de calcul, plus de 300 blocs, 1 200 lignes modifiées, lignes trop longues…) n’autorisent pas de restauration.
- Cliquer une ligne ± pour l’annoter, Entrée pour valider, puis **Joindre au brouillon**. Les commentaires non joints sont en mémoire uniquement. La file est mise en pause. Le brouillon conserve le texte précédent et ajoute le chemin, la version, les numéros et les extraits. Vérifier les données sensibles avant l’envoi : le brouillon est enregistré en clair et aucun envoi à l’agent n’a lieu lors de la jonction.
- **Workspace** : ⌘P recherche un fichier, ⇧⌘F du texte sur disque (pas les éditions non sauvegardées), Entrée ouvre le résultat à la ligne indiquée. Recherche bornée à 100 résultats, 10 000 chemins, environ 2 s et 32 Mio lus. Respect de l’inventaire Git si disponible, sinon parcours local limité. Glisser les onglets pour les réordonner. Avec deux fichiers ouverts, utiliser les commandes en bas de l’éditeur pour le partage, la minicarte et la navigation. Panneau étroit : partage haut/bas, minicarte masquée aux plus petites largeurs. Les onglets sont relus sur disque à l’activation d’une conversation restaurée.
- **Mission Control · ⇧⌘M** : retrouver les sessions, l’état, les demandes d’autorisation ponctuelles, le contexte et le coût si fournis par le CLI. Ce ne sont pas des totaux de facturation. Les notifications macOS sont optionnelles pour la session, via `osascript`, selon les autorisations du système. « Nouveau worktree » prépare une branche et un dossier isolé ; ouvrir ensuite le dossier depuis Branches. Deux conversations dans le même chemin partagent les mêmes fichiers.
- **Git → Dépôt** : Graphe affiche jusqu’à 60 commits. Indexer ou désindexer un fichier texte suivi ou un bloc de modification exige confirmation et revalidation du diff. Ces actions utilisent `git apply --cached` et ne modifient pas le fichier de travail. Pas de staging des non-suivis, binaires ou diffs tronqués. « Commit IA » ajoute une demande au brouillon, sans créer de commit ; seul l’envoi explicite interroge le modèle. Pour une origine github.com reconnue, « PR ↗ » et « + PR ↗ » ouvrent respectivement la liste et la comparaison dans le navigateur, où terminer la création. Aucun push automatique. Branches permet aussi de créer un worktree depuis une branche locale disponible.
- **Configuration** : guide sur l’accueil et via ⌘K → Guide. L’exécutable doit être de confiance. Priorité : `UNHARNESSED_BIN` absolu, sélection locale dans `desktop-cli.json`, puis détection dans les chemins habituels. Les nouvelles sessions utilisent la nouvelle sélection. La détection vérifie la présence et les droits d’exécution, pas la compatibilité ACP.

### Distribution macOS

`bash bundle.sh` produit dans `dist/2.8.1/` l’app, le ZIP, le DMG avec raccourci Applications et les deux empreintes SHA-256. Par défaut : compilation locale, signature ad hoc, aucun flux de mises à jour, pas de publication. Vérification depuis ce dossier : `shasum -a 256 -c *.sha256`.

La version Perso est signée ad hoc et non notarisée. Le script de compilation refuse `UH_PUBLIC_RELEASE=1` et `UH_UPDATER=1`. Aucun envoi à Apple.

### Micro-interactions · 1.2.0
- Survol, pression et sélection : fonds animés sous les libellés, sur des cibles fixes. Repère mobile dans les réglages et le panneau Fichiers/Git/Kernel. Interrupteurs animés à réception du changement, sans anticiper la réponse du CLI.
- Composer : focus, envoi, contexte et menus de modèle/effort. Rotation des chevrons, confirmation de copie, apparition du terminal, de l’activité et du retour aux messages récents. Le défilement natif et la virtualisation du fil ne sont pas remplacés par des animations.
- Les transitions de valeurs suivent le temps écoulé et repartent de leur position courante (95 à 260 ms), sans boucle permanente. Pour passer directement à l’état final : Réglages Système → Accessibilité → Affichage → Réduire les animations, ou `UH_REDUCE_MOTION=1` au lancement.

### Iconographie · 1.1.0
- Les commandes, la navigation et les réglages utilisent [Rune Icons](https://www.runeicons.com/icons). Outline au repos, Duotone sur 26 commandes et états, Fill pour les actions principales, Pixelated sur l’accueil et certains états vides, Glass pour l’historique vide. Les symboles spécialisés sans équivalent (file, effort, etc.) gardent leur dessin.
- Transition réversible de 150 ms au survol ou à la sélection. Aucun rafraîchissement continu propre aux icônes ; état final immédiat si la fenêtre est inactive, si macOS réduit les animations ou avec `UH_REDUCE_MOTION=1`.
- Catalogue compilé dans `src/rune.rs`, SVG dans `assets/rune/`. Attribution, sources et licence Apache 2.0 : `assets/LICENSE-Rune`, incluse dans l’application. Pas de code du site Rune.

### Marques et fichiers (1.0.1)
Les marques des fournisseurs et des services MCP, les icônes de modèles, de skills et de fichiers sont embarquées. Les logos identifient les services, pas leur état d’authentification. Un modèle reconnu affiche sa famille ; le nom du fournisseur reste dans le catalogue et le menu du composer. Un service inconnu utilise un pictogramme générique. Aucun chemin d’image n’est lu depuis une réponse ACP. Sources et licences : `assets/LICENSE-Icons` et `assets/LICENSE-Unharnessed`.

### Version 1.0 · récupération et distribution locale
- Historique à défilement continu : liste GPUI de hauteur variable, index incrémental, groupes de 64 activités au maximum, cache Markdown borné et reprise ACP par lots de 256 événements. Le journal reste en mémoire. Les nouveaux messages suivent le bas du fil sans déplacer la lecture d’un ancien passage. Cliquer sur « Derniers messages » pour revenir à la réponse en cours.
- `workspace.json` (format 1, jusqu’à 32 Mio) conserve les brouillons de conversation, les files et la disposition des onglets, pas les brouillons de code ni les pièces jointes. Sauvegarde périodique (~650 ms, hors glissement) et vérification à la fermeture de la fenêtre ou par ⌘Q. En cas d’échec, choisir **Revenir** et corriger le problème de disque ; une autre instance détenant le verrou impose de copier son travail avant de relancer. Quitter malgré l’alerte peut perdre du travail. Une fermeture forcée peut perdre les dernières saisies.
- `workspace.previous.json` conserve la génération précédente (la première lors de l’initialisation). Si le fichier principal est absent ou son JSON tronqué, une copie valide peut le remplacer ; le fichier abîmé est d’abord conservé sous `workspace.damaged-*.json`. Les formats incompatibles ne sont pas remplacés. Tous ces fichiers sont locaux, en clair et privés (0600) ; les copies endommagées sont à gérer manuellement. Pour réinitialiser volontairement l’espace, déplacer **les deux** fichiers hors de ce dossier, application fermée.
- Après une interruption détectée, vérifier le projet et les processus avant de relancer : les actions déjà réalisées ne sont pas annulées. La file est en pause et aucune demande n’est rejouée automatiquement. Copier le brouillon ou la file depuis l’écran de reprise reste possible même si la session du CLI est introuvable.
- La distribution locale nécessite un CLI externe. Elle est signée ad hoc, sans certificat Developer ID ni notarisation Apple.

### Raccourcis et saisie
- ⌘F : rechercher une conversation ou un message. ⌘D : ajouter ou retirer des favoris.
- ⌘W : masquer un onglet ; ⇧⌘T : rouvrir le dernier onglet masqué (jusqu’à 20). ⌘K : palette de commandes.
- ⌘B : conversations ; ⇧⌘B : volet Fichiers / Git / Kernel.
- ⇧Entrée : nouvelle ligne. Les retours visuels automatiques ne changent pas le texte envoyé. ⌘Z et ⇧⌘Z : annuler et rétablir dans le brouillon.
- `@` : chemins du projet ; `/` : commandes annoncées par le CLI. Dans un menu, ↑/↓ naviguent, Tab ou Entrée valident la sélection et Échap ferme le menu. Dans une conversation, Entrée hors menu envoie le message.

### Mouvement et performances
Le décor et les indicateurs animés suivent les demandes de rafraîchissement de GPUI et se mettent en pause lorsque la fenêtre perd le focus. Les transitions des panneaux sont réversibles. La préférence macOS « Réduire les animations » est relue à chaque activation de la fenêtre. Pour forcer le mode statique : `UH_REDUCE_MOTION=1 cargo run --release`.

### Espace de travail (0.4)
- ⌘K : rechercher une conversation par titre ou projet, ou lancer une action. ↑/↓, Entrée et Échap pour naviguer, valider ou fermer. ⇧⌘[ et ⇧⌘] : changer de conversation.
- Clic droit ou … : renommer, gérer les favoris, archiver et restaurer. Les archives sont locales. Elles ne suppriment aucun fichier et ne stoppent pas de travail en cours. Les sessions plus anciennes restent accessibles via l’historique du projet.
- Faire glisser les séparateurs, double-clic pour rétablir les largeurs. Les volets se replient si la fenêtre devient étroite.
- L’application restaure la liste des conversations, le projet sélectionné, le texte non envoyé et les panneaux. Sélectionner la conversation ou appuyer sur Entrée pour relancer son CLI. Un agent en cours ne reprend pas son travail automatiquement. Le Dock macOS signale la fin d’un tour si l’application est inactive.
- Dans `~/Library/Application Support/Unharnessed Perso/workspace.json` : chemins, identifiants, titres, aperçu du premier message et brouillons en clair (permissions 0600). Ne pas y laisser de secret. `UH_PERSO_STATE_DIR` (chemin absolu) isole ces préférences et la liste des projets récents. Un verrou protège le fichier d’espace contre deux écritures concurrentes.

### Suivi et file de messages (0.5)
- La frise suit les événements ACP : étapes, appels et résultats. Cliquer sur le résumé ou sur une action pour la déplier, basculer entre entrée et sortie, agrandir ou copier. Les durées sont mesurées localement pendant la session, pas reconstituées lors d’une reprise. L’aperçu est limité à 16 000 caractères, pas la copie.
- La file de la conversation contient 12 messages maximum. Depuis la 2.8.0, Entrée redirige l’agent et ⌘Entrée ajoute à la file. Les messages en attente sont sauvegardés en clair dans le même fichier local que les brouillons. Ils partent dans l’ordre après confirmation de fin normale par le CLI, même si une autre conversation est affichée. Utiliser Pause pour suspendre la file, ou le carré pour arrêter l’agent. Édition, arrêt, incident, refus et redémarrage suspendent la file. Reprendre autorise à nouveau l’envoi. Une action en cours n’est pas automatiquement relancée.
- Cliquer sur la jauge de contexte pour les tokens, coûts et économies de cache, si le CLI les expose. Les tarifs estimés sont distingués des montants indiqués comme facturés.
- Seules les demandes explicites `session/request_permission` rattachées à un envoi actif, avec paramètres visibles et choix unique `allow_once`, peuvent être acceptées. L’app ne sélectionne jamais `allow_always`. Les autres demandes sont annulées.

### Espace de développement (0.6)
- ⇧⌘B ouvre le volet du projet. Cliquer sur un fichier agrandit le volet. L’icône de dossier à gauche des onglets ramène à la liste sans les fermer. Jusqu’à 12 fichiers par conversation ; la pastille dorée indique un brouillon. Entrée reprend l’indentation, Tab ajoute quatre espaces, ⌘Z et ⇧⌘Z annulent et rétablissent, ⌘S enregistre. « @ Mentionner » insère le chemin dans le chat, pas le texte non enregistré.
- Texte UTF-8 jusqu’à 256 Kio, retours LF ou CRLF homogènes, coloration selon le langage jusqu’à 32 000 octets. L’explorateur affiche les 1 000 premières entrées. Les éditions non enregistrées restent en mémoire : enregistrer avant de quitter. Une confirmation est demandée à la fermeture d’un onglet modifié, à la fermeture de la fenêtre ou via ⌘Q.
- Le bouton ↻ relit le fichier ouvert si l’onglet est intact. Avec des modifications locales, un conflit ne remplace pas le brouillon. Copier son texte, puis fermer et rouvrir le fichier pour repartir de la version disque. Pas de fusion ni d’écrasement forcé. Écriture par échange atomique sur les volumes macOS compatibles, comparaison du contenu avant et après échange, refus des liens et chemins traversants. En cas de course détectée pendant l’échange, vérifier la copie `.uh-*` indiquée. Cela ne verrouille pas les écritures futures du CLI.
- **Terminal** : bouton `>_` ou Ctrl + accent grave. Un zsh interactif par conversation, lancé à la demande dans le projet, avec l’environnement utilisateur (`/bin/zsh -il`). Émulation via alacritty_terminal (Apache 2.0). ↑ pour rappeler une commande, Ctrl+C pour interrompre, ⌘V pour coller, molette pour l’historique, bouton Copier pour l’écran. Masquer conserve le processus ; `exit` termine le shell. Aucune isolation : n’ouvrir que des projets de confiance.
- **Git** : choisir l’icône branche puis un fichier pour le diff unifié. « Ouvrir » mène au fichier de travail, même depuis l’index. Actualiser après une commande si le panneau était déjà ouvert. Staging explicite séparé de la revue du dernier tour. Limites : 500 entrées affichées, 512 Kio par sortie Git, 1 200 lignes et 1 200 caractères par ligne. Les fichiers non suivis sont consultables via « Ouvrir ».

### Réglages du CLI (0.7)
- ⌘, ou Réglages dans la barre latérale, sur l’accueil et dans la palette. Échap revient à la conversation ou annule l’étape de connexion. Sur l’accueil sans agent actif, un processus ACP temporaire est lancé à la demande sans session de chat. Les réglages passent par les extensions ACP du CLI (testées avec 0.0.10), pas par une réécriture directe de ses fichiers.
- Général : compaction et budget, nouvelles tentatives, bascule de fournisseur, gestion des images. La flèche de réinitialisation d’une ligne rétablit la valeur du CLI. « Nouvel agent » : créer une conversation pour appliquer ce changement, sans interrompre un tour existant.
- Fournisseurs : filtrer les connexions, ouvrir explicitement le navigateur ou transmettre au CLI une clé depuis le presse-papiers, retirer les accès enregistrés. L’app ne conserve pas les secrets dans workspace.json. Le presse-papiers n’est pas vidé automatiquement. Les accès externes sont gérés à leur source.
- Modèles : depuis une conversation, afficher le catalogue, les prix et le contexte quand le CLI les fournit. La sélection du modèle ou de l’effort peut aussi modifier les valeurs par défaut du CLI. Les modèles auxiliaire et image sont globaux.
- Serveurs MCP : services personnels et catalogue, connexion et déconnexion selon les fonctions du CLI. Consulter le catalogue peut nécessiter un accès réseau. Pas d’édition de la configuration brute des serveurs.
- Skills : recherche, activation, désactivation et création d’un squelette SKILL.md utilisateur. Les changements de skills et MCP concernent les nouveaux agents.

### Finitions et navigation (0.8)
- La conversation se centre sur les écrans larges. Les panneaux partagent une limite qui laisse au moins 448 points au chat durant leur transition. Les animations respectent Réduire les animations dans macOS (ou UH_REDUCE_MOTION=1).
- ⌘K : palette, tri par pertinence et recherche sans les accents français usuels. ↑/↓ ou ⇧Tab/Tab, Entrée, Échap pour revenir au champ précédent. ⌘L : écrire dans la conversation. ⇧⌘H : historique du projet.
- Réglages : ⌘1 à ⌘5 pour les rubriques, ⌘F dans les catalogues chargés. Échap efface d’abord la recherche active.
- Édition : double-clic pour sélectionner un mot, triple-clic pour une ligne, ⌥←/→ pour les mots, ⌘←/→ pour les lignes, ⌘↑/↓ pour le document. Ajouter ⇧ pour étendre la sélection. Le terminal garde son propre traitement du clavier.
- Éditeur : la disposition des lignes de code est réutilisée tant que le texte et la largeur en colonnes sont identiques. Cache local au document, en mémoire seulement.

### Revue et branches locales (0.9)
- ⇧⌘G, palette ou volet Git : Dépôt, Dernier tour et Branches. La revue compare les fichiers sur disque juste avant l’envoi ACP et à la réponse finale, y compris les éditions concurrentes (terminal, autre session, éditeur externe). Ce n’est pas une attribution certaine à l’agent. Capture limitée au projet Git : fichiers suivis et nouveaux non ignorés, texte UTF-8 sans NUL, 256 Kio par fichier, 8 Mio / 1 500 chemins par capture, 200 différences. La lecture des fichiers s’arrête après environ 300 ms, hors attente des commandes Git ou accès bloqué. Pas de capture rétroactive. La comparaison peut être partielle ou indisponible (notamment si HEAD change).
- La revue est locale à la conversation, remplacée à l’envoi suivant, y compris automatique. Elle n’est pas enregistrée dans workspace.json. Le diff du tour est calculé en mémoire. Conserver marque la décision sans écrire ni indexer. Rejeter exige une confirmation et restaure le texte d’avant l’envoi, pas le dernier commit. Vérifier les changements externes inclus dans le tour avant de confirmer. Le fichier doit encore contenir la version de fin corrigée des rejets déjà confirmés et ne pas avoir de brouillon en cours dans le projet. Pas de rejet automatique des créations, suppressions ou diffs tronqués ; pas de restauration de métadonnées ni de modification de l’index.
- Branches : créer depuis le commit affiché, en conservant la branche courante. Worktree : nouvelle branche dans un dossier voisin à suffixe unique, sans copier les changements locaux. Ouvrir le worktree explicitement pour y travailler. Les dossiers et branches restent après fermeture. Pas de suppression, de bascule sur place, de commit ni de push. Utiliser uniquement des dépôts de confiance, notamment pour les filtres Git. Le catalogue affiche jusqu’à 100 worktrees et 200 branches locales.
