#!/bin/bash
# Prépare le moteur embarqué dans le dossier donné : bash scripts/engine.sh <dossier>
# Rien n'est utilisé sans correspondre à l'empreinte de packaging/engine.txt.
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$1
system=macos-arm64
keep=target/engine
mkdir -p "$keep"
rm -rf -- "${dest:?}"
grep "^$system " packaging/engine.txt | while read -r _ name hash url; do
  file="$keep/$hash-${url##*/}"
  if ! echo "$hash  $file" | shasum -a 256 -c --status 2>/dev/null; then
    curl -fL --proto '=https' --retry 3 -sS -o "$file.part" "$url"
    echo "$hash  $file.part" | shasum -a 256 -c --status || { echo "Empreinte inattendue : $url" >&2; exit 1; }
    mv -f "$file.part" "$file"
  fi
  mkdir -p "$dest/$name"
  tar -xzf "$file" -C "$dest/$name" --strip-components 1
done
rm -f -- "$dest/uv/uvx"
cp assets/LICENSE-uv "$dest/uv/LICENSE"
"$dest/cli/unharnessed" --version >/dev/null
"$dest/uv/uv" --version >/dev/null
