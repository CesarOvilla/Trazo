#!/bin/sh
# Ejecuta cargo en la PC, dentro del proyecto.
#   herramientas/windows/cargo.sh test -p trazo-input
. "$(dirname "$0")/comun.sh"
win_ssh "cd /d %USERPROFILE%\\trazo && set CARGO_TERM_COLOR=never&& cargo $*"
