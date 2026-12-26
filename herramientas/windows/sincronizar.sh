#!/bin/sh
# Copia a %USERPROFILE%\trazo los archivos del proyecto que cambiaron desde la última
# copia (los que git conoce o no ignora, así que nunca target) y borra allí los que ya no
# existen aquí. Para volver a copiarlo todo: borrar target/windows.
set -e
. "$(dirname "$0")/comun.sh"
cd "$RAIZ"
ESTADO="$RAIZ/target/windows/$TRAZO_WIN"
mkdir -p "$ESTADO"
if ! mkdir "$ESTADO/ocupado" 2>/dev/null; then
  echo "otra copia está en curso (si no es así: rmdir '$ESTADO/ocupado')" >&2; exit 1
fi
trap 'rmdir "$ESTADO/ocupado"' EXIT
git -c core.quotePath=false ls-files -co --exclude-standard | sort -u \
  | while IFS= read -r f; do [ -f "$f" ] && printf '%s\n' "$f"; done > "$ESTADO/lista.txt" || true
tr '\n' '\0' < "$ESTADO/lista.txt" | xargs -0 shasum -a 256 | LC_ALL=C sort > "$ESTADO/huellas.nuevas"
touch "$ESTADO/huellas.txt"
LC_ALL=C comm -13 "$ESTADO/huellas.txt" "$ESTADO/huellas.nuevas" | cut -c67- > "$ESTADO/cambiados.txt"
cut -c67- "$ESTADO/huellas.nuevas" | LC_ALL=C sort > "$ESTADO/ahora.txt"
cut -c67- "$ESTADO/huellas.txt" | LC_ALL=C sort | LC_ALL=C comm -23 - "$ESTADO/ahora.txt" > "$ESTADO/borrados.txt"
if [ -s "$ESTADO/cambiados.txt" ]; then
  win_ssh 'if not exist %USERPROFILE%\trazo mkdir %USERPROFILE%\trazo'
  # `tar -m`: hora de la PC, porque cargo decide qué recompilar por la hora de los archivos.
  COPYFILE_DISABLE=1 tar --no-xattrs --no-mac-metadata -cf - -T "$ESTADO/cambiados.txt" \
    | win_ssh 'tar -xmf - -C %USERPROFILE%\trazo'
fi
if [ -s "$ESTADO/borrados.txt" ]; then
  { printf '%s\n' 'Set-Location -LiteralPath "$env:USERPROFILE\trazo" -ErrorAction Stop'
    sed "s/'/''/g; s/.*/Remove-Item -LiteralPath '&' -Force -ErrorAction SilentlyContinue/" "$ESTADO/borrados.txt"
  } | "$AQUI/ps.sh"
fi
mv "$ESTADO/huellas.nuevas" "$ESTADO/huellas.txt"
echo "copiados: $(wc -l < "$ESTADO/cambiados.txt" | tr -d ' ') · borrados: $(wc -l < "$ESTADO/borrados.txt" | tr -d ' ')"
