#!/bin/bash
# Compile la version stable et l'installe dans /Applications.
# L'app ouverte n'est jamais fermée : elle continue sur l'ancienne version
# jusqu'à ce que tu la quittes. L'ancienne est gardée dans dist/precedente/.
set -euo pipefail
cd "$(dirname "$0")/.."

name="Unharnessed Perso"
id="local.unharnessed.desktop.perso"
target="${UH_INSTALL_DIR:-/Applications}"
dest="$target/$name.app"
keep="dist/precedente"

[[ -d $target && -w $target ]] || { echo "Dossier non modifiable : $target" >&2; exit 1; }
if [[ -e $dest || -L $dest ]]; then
  if [[ -L $dest || $(plutil -extract CFBundleIdentifier raw "$dest/Contents/Info.plist" 2>/dev/null) != "$id" ]]; then
    echo "Ce n'est pas Unharnessed Perso, je n'y touche pas : $dest" >&2
    exit 1
  fi
fi

bash bundle.sh
version=$(sed -n 's/^version *= *"\([0-9.]*\)"$/\1/p' Cargo.toml)

work=$(mktemp -d "$target/.unharnessed-perso.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
ditto "dist/$version/$name.app" "$work/$name.app"
codesign --verify --deep --strict "$work/$name.app"

running=
if [[ -e $dest ]]; then
  if /usr/sbin/lsof -t "$dest/Contents/MacOS/$name" >/dev/null 2>&1; then running=1; fi
  mkdir -p "$keep"
  rm -rf -- "${keep:?}/$name.app"
  mv "$dest" "$keep/$name.app"
fi
if ! mv "$work/$name.app" "$dest"; then
  if [[ -e "$keep/$name.app" && ! -e $dest ]]; then mv "$keep/$name.app" "$dest"; fi
  echo "Installation échouée, version précédente remise en place." >&2
  exit 1
fi

echo "Version $version installée : $dest"
if [[ -n $running ]]; then
  echo "L'app est ouverte : attends la fin des agents, quitte-la (⌘Q), puis relance-la."
fi
