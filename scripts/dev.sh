#!/bin/bash
# Compile et lance la version de dev, avec un espace séparé de la version stable.
set -euo pipefail
cd "$(dirname "$0")/.."
export UH_PERSO_STATE_DIR="${UH_DEV_STATE_DIR:-$HOME/.uh-perso-dev}"
echo "Espace de dev : $UH_PERSO_STATE_DIR"
# Sans --locked : Cargo.lock suit un changement de version dans Cargo.toml.
exec cargo run "$@"
