#!/bin/bash
# Une ancienne version se met à jour, sur un Mac de test : refus des fichiers
# falsifiés, installation à la fermeture, bouton, retour en arrière.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ ${CI:-} == true ]] || { echo "Réservé à une machine de test." >&2; exit 1; }
new=$(sed -n 's/^version *= *"\([0-9.]*\)"$/\1/p' Cargo.toml)
old=0.9.0
app="/Applications/Unharnessed Perso.app"
feed=$(mktemp -d); state=$(mktemp -d); mkdir -p essai
sign() { cargo run -q --example signer -- "$@"; }
key=$(sign cle "$feed/essai.key"); sign cle "$feed/autre.key" >/dev/null
fresh=$(ls "$PWD/dist/$new"/*.zip)

export UH_UPDATE_FEED=http://127.0.0.1:8123/releases.json UH_UPDATE_FILES=http://127.0.0.1:8123 UH_UPDATE_KEY=$key
sed -i '' "s/^version=\"$new\"/version=\"$old\"/" Cargo.toml
UH_NO_DMG=1 UH_FEATURES=update-test cargo update -q --offline -p atelier-perso
UH_NO_DMG=1 UH_FEATURES=update-test bash bundle.sh
before="$PWD/dist/$old/Unharnessed Perso.app"
git checkout -q Cargo.toml Cargo.lock
python3 -m http.server 8123 --bind 127.0.0.1 --directory "$feed" >/dev/null 2>&1 & server=$!
trap 'kill $server 2>/dev/null || true' EXIT

shows() { plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist"; }
running() { pgrep -f "$app/Contents/MacOS/" >/dev/null; }
keys() { osascript -e "tell application \"System Events\" to $1"; sleep "${2:-1}"; }
wait_for() { local n=$1; shift; for ((i = 0; i < n; i++)); do "$@" && return 0; sleep 1; done; return 1; }
gone() { ! running; }
is() { [[ $(shows) == "$1" ]]; }
fail() { screencapture -x essai/maj-echec.png || true; ls -laR "$state/updates" | head -40 || true; echo "ÉCHEC : $1" >&2; exit 1; }
begin() {
  running && { pkill -f "$app/Contents/MacOS/"; wait_for 10 gone; }
  rm -rf "$app" "$state"; mkdir -p "$state"; touch "$state/glacier-v2.seen"
  ditto "$before" "$app"
  open --env UH_PERSO_STATE_DIR="$state" "$app"
  wait_for 15 running || fail "l'ancienne version ne s'ouvre pas"
}
staged() { [[ -d "$state/updates/$1/app/Unharnessed Perso.app" && ! -e "$state/updates/$1/$(basename "$2")" ]]; }
leave() { keys 'keystroke "q" using command down'; wait_for 20 gone || fail "l'app ne se ferme pas"; }

for kind in fausse-cle falsifie; do
  python3 scripts/essai-maj.py "$feed" "$new" "$fresh" macos-arm64 $kind
  begin; sleep 14
  staged "$new" "$fresh" && fail "$kind acceptée"
  leave; sleep 2
  is $old || fail "$kind installée"
  echo "OK : $kind refusée"
done

python3 scripts/essai-maj.py "$feed" "$new" "$fresh" macos-arm64 bon
begin; wait_for 60 staged "$new" "$fresh" || fail "mise à jour non préparée"
sleep 2; screencapture -x essai/maj-1-bouton.png
leave; sleep 2
is "$new" || fail "rien à la fermeture"
running && fail "l'app s'est rouverte seule"
codesign --verify --deep --strict "$app"
echo "OK : installée à la fermeture"

begin; wait_for 60 staged "$new" "$fresh" || fail "mise à jour non préparée"
sleep 2
keys 'keystroke "k" using command down'; keys 'keystroke "vers la"'; keys 'key code 36' 0
wait_for 40 is "$new" || fail "le bouton n'installe rien"
wait_for 60 test -e "$state/updates/started-$new" || fail "la nouvelle version ne se rouvre pas"
sleep 3; running || fail "la nouvelle version s'est arrêtée"
screencapture -x essai/maj-2-rouverte.png
echo "OK : bouton, fermeture et réouverture"

# Une version signée, mais qui ne démarre jamais : l'ancienne revient.
bad=$(mktemp -d); ditto "$before" "$bad/Unharnessed Perso.app"
plutil -replace CFBundleShortVersionString -string 9.9.9 "$bad/Unharnessed Perso.app/Contents/Info.plist"
echo 'int main(void){return 1;}' | cc -x c - -o "$bad/Unharnessed Perso.app/Contents/MacOS/Unharnessed Perso"
codesign -fs - "$bad/Unharnessed Perso.app"
ditto -c -k --norsrc --keepParent "$bad/Unharnessed Perso.app" "$bad/casse.zip"
python3 scripts/essai-maj.py "$feed" 9.9.9 "$bad/casse.zip" macos-arm64 bon
begin; wait_for 60 staged 9.9.9 "$bad/casse.zip" || fail "version cassée non préparée"
sleep 2
keys 'keystroke "k" using command down'; keys 'keystroke "vers la"'; keys 'key code 36' 0
wait_for 40 is 9.9.9 || fail "la version cassée n'a pas été posée"
wait_for 90 is $old || fail "pas de retour en arrière"
wait_for 20 running || fail "l'ancienne version n'est pas revenue"
wait_for 20 test -e "$state/updates/refused" || fail "la version cassée serait reproposée"
sleep 6; screencapture -x essai/maj-3-retour.png
echo "OK : retour à l'ancienne version"
pkill -f "$app/Contents/MacOS/" || true
rm -rf "dist/$old"
