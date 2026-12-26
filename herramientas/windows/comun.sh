# Lo que comparten las herramientas de esta carpeta. No se ejecuta: se carga con `.`.
# Destino y llave: variables TRAZO_WIN y TRAZO_WIN_LLAVE, o ~/.config/trazo/windows.env
# (ver README.md).
[ -f "$HOME/.config/trazo/windows.env" ] && . "$HOME/.config/trazo/windows.env"
if [ -z "$TRAZO_WIN" ]; then
  echo "Falta TRAZO_WIN=usuario@direccion (ver herramientas/windows/README.md)" >&2
  exit 2
fi
AQUI="$(cd "$(dirname "$0")" && pwd)"
RAIZ="$(cd "$AQUI/../.." && pwd)"
win_ssh() {
  ssh -o BatchMode=yes -o ConnectTimeout=10 -o ServerAliveInterval=30 \
    ${TRAZO_WIN_LLAVE:+-o IdentitiesOnly=yes -i "$TRAZO_WIN_LLAVE"} "$TRAZO_WIN" "$@"
}
