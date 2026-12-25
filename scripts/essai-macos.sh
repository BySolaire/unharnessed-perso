#!/bin/bash
# Installe l'app depuis le DMG sur un Mac de test, sans CLI ni uv, et garde des
# captures du premier lancement dans essai/. Jamais sur un Mac qui sert vraiment.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ ${CI:-} == true ]] || { echo "Réservé à une machine de test." >&2; exit 1; }
rm -rf essai; mkdir essai
app="/Applications/Unharnessed Perso.app"
venv="$HOME/.unharnessed/perso/kernel-venv"
for name in uv unharnessed; do echo "$name déjà présent : $(command -v $name || echo non)"; done
dmg=$(ls dist/*/*.dmg | head -1)
mount=$(hdiutil attach -nobrowse -readonly "$dmg" | sed -n 's|.*\(/Volumes/.*\)|\1|p')
ditto "$mount/Unharnessed Perso.app" "$app"
hdiutil detach -quiet "$mount"
codesign --verify --deep --strict "$app"
# Comme après un téléchargement : tout est marqué, et l'app seule a été acceptée.
now=$(printf %x "$(date +%s)")
xattr -rw com.apple.quarantine "0181;$now;Safari;" "$app"
xattr -w com.apple.quarantine "01c1;$now;Safari;" "$app"
export UH_PERSO_STATE_DIR="$(mktemp -d)"
press() { osascript -e "tell application \"System Events\" to key code $1" 2>&1 || true; sleep "${2:-2}"; }
shot() { screencapture -x "essai/$1.png" || true; }
open --env UH_PERSO_STATE_DIR="$UH_PERSO_STATE_DIR" "$app"
sleep 9
pgrep -f "Unharnessed Perso.app/Contents/MacOS" >/dev/null || { shot 01-bloque; echo "L'app ne s'est pas ouverte" >&2; exit 1; }
shot 01-bienvenue
press 124 3; shot 02-compte
press 124; shot 03-projet
press 124; shot 04-pret
press 36 8; shot 05-premier-fil
for ((i = 0; i < 140; i++)); do [[ -f $venv/.bootstrap-version ]] && break; sleep 3; done
sleep 4; shot 06-python
"$venv/bin/python" -c 'import rlm, numpy, pandas; print("moteur Python utilisable")'
codesign --verify --deep --strict "$app"
osascript -e 'tell application "Unharnessed Perso" to quit' || true
