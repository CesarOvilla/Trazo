#!/bin/sh
# Saca una versión: compila en la PC con Windows, firma el instalador y lo sube a GitHub.
# Las copias instaladas la descargan solas la próxima vez que se abran.
#
#   1. Subir `version` en Cargo.toml y hacer commit.
#   2. herramientas/publicar.sh "Qué cambió, en una o dos frases."
#
# La clave está en ~/.config/trazo/firma.clave (o TRAZO_FIRMA) y no se sube. Si se pierde,
# las copias instaladas ya no aceptarán versiones nuevas: hay que guardar un respaldo.
set -e
NOTAS="${1:?Falta decir qué cambió}"
cd "$(dirname "$0")/.."
CLAVE="${TRAZO_FIRMA:-$HOME/.config/trazo/firma.clave}"
[ -f "$CLAVE" ] || { echo "Falta la clave para firmar: $CLAVE" >&2; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "Hay cambios sin commit." >&2; exit 1; }
[ "$(git branch --show-current)" = main ] || { echo "Las versiones salen de main." >&2; exit 1; }
V="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
if git ls-remote --exit-code --tags origin "v$V" >/dev/null; then
  echo "La versión $V ya existe: sube el número en Cargo.toml." >&2
  exit 1
fi
herramientas/windows/empaquetar.sh
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}" cargo run -q -p trazo --example firmar -- \
  "$CLAVE" "$V" "dist/Instalar-Trazo-$V.exe" dist/version.json
# Cargo.lock pudo quedar atrás del número de versión.
[ -z "$(git status --porcelain)" ] || { echo "La compilación cambió archivos: revísalos y haz commit." >&2; exit 1; }
git push origin main
git tag "v$V"
git push origin "v$V"
# Los dos archivos se suben antes de que la versión sea visible.
gh release create "v$V" --repo CesarOvilla/Trazo --verify-tag --title "Trazo $V" --notes "$NOTAS" \
  "dist/Instalar-Trazo-$V.exe" dist/version.json
