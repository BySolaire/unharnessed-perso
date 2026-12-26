#!/bin/bash
# Publie la version de Cargo.toml à partir des fichiers fabriqués et essayés par
# GitHub, après les avoir signés avec la clé de ce Mac.
#   bash scripts/publier.sh <notes.md> [branche]
# La clé est dans .signature/update.key, ou à l'adresse donnée par UH_SIGNING_KEY.
# Sans elle, aucune app installée n'acceptera une mise à jour : garde une copie.
set -euo pipefail
cd "$(dirname "$0")/.."
notes=$1 branch=${2:-main}
repo=BySolaire/unharnessed-perso
key=${UH_SIGNING_KEY:-.signature/update.key}
version=$(sed -n 's/^version *= *"\([0-9.]*\)"$/\1/p' Cargo.toml)
[[ -f $key ]] || { echo "Clé de signature absente : $key" >&2; exit 1; }
[[ -f $notes ]] || { echo "Notes absentes : $notes" >&2; exit 1; }
sha=$(gh api "repos/$repo/branches/$branch" --jq .commit.sha)
there=$(gh api "repos/$repo/contents/Cargo.toml?ref=$sha" --jq .content | base64 -d | sed -n 's/^version *= *"\([0-9.]*\)"$/\1/p')
[[ $there == "$version" ]] || { echo "La branche $branch est en $there, pas en $version" >&2; exit 1; }
if gh release view "v$version" -R "$repo" >/dev/null 2>&1; then echo "La $version est déjà publiée" >&2; exit 1; fi

work=$(mktemp -d); trap 'rm -rf -- "$work"' EXIT
# Le travail qui a fabriqué les fichiers doit avoir tout réussi. Un autre du même
# essai peut manquer : GitHub n'a pas toujours une deuxième machine à prêter.
take() { # <workflow> <travail> <artefact>
  local run passed
  run=$(gh run list -R "$repo" --workflow "$1" --commit "$sha" --limit 1 --json databaseId --jq '.[0].databaseId')
  [[ $run =~ ^[0-9]+$ ]] || { echo "Pas d'essai de $1 pour ${sha:0:8}" >&2; exit 1; }
  passed=$(gh run view "$run" -R "$repo" --json jobs --jq ".jobs[] | select(.name == \"$2\") | .conclusion")
  [[ $passed == success ]] || { echo "« $2 » n'a pas réussi dans $1 : ${passed:-en cours}" >&2; exit 1; }
  if gh run view "$run" -R "$repo" --json jobs --jq '.jobs[].conclusion' | grep -q failure; then
    echo "Un essai de $1 a échoué" >&2; exit 1
  fi
  gh run download "$run" -R "$repo" -n "$3" -D "$work/$3"
  cp "$work/$3/dist/$version"/Unharnessed-Perso-"$version"-* "$work/"
}
take macos.yml "app (xcode-27)" Unharnessed-Perso-xcode-27
take windows.yml app Unharnessed-Perso-windows-x64
base="Unharnessed-Perso-$version"
mac="$base-macos-arm64" win="$base-windows-x64-setup.exe"
(cd "$work" && shasum -a 256 -c "$mac.zip.sha256" "$mac.dmg.sha256" "$win.sha256")

python3 - "$version" "$work" "$mac.zip" "$win" <<'EOF'
import hashlib, json, pathlib, sys
version, work, mac, win = sys.argv[1:]
work = pathlib.Path(work)
def package(name):
    data = (work / name).read_bytes()
    return {"name": name, "size": len(data), "sha256": hashlib.sha256(data).hexdigest()}
news = pathlib.Path("packaging/nouveautes.txt").read_text(encoding="utf-8").splitlines()
manifest = {"version": version, "notes": [n for n in news if n.strip()][:6],
            "files": {"macos-arm64": package(mac), "windows-x64": package(win)}}
(work / "update.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=1), encoding="utf-8")
EOF
public=$(cargo run -q --example signer -- signer "$key" "$work/update.json")
[[ $public == "$(cat packaging/update.pub)" ]] || { echo "Cette clé n'est pas celle que l'app attend" >&2; exit 1; }

# En brouillon jusqu'au dernier fichier : aucune app ne voit une version incomplète.
gh release create "v$version" -R "$repo" --draft --prerelease --target "$sha" \
  --title "Unharnessed Perso $version" --notes-file "$notes" \
  "$work/$win" "$work/$mac.dmg" "$work/$mac.zip" "$work/$win.sha256" "$work/$mac.dmg.sha256" \
  "$work/update.json" "$work/update.json.sig" >/dev/null
gh release edit "v$version" -R "$repo" --draft=false
