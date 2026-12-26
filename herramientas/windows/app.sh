#!/bin/sh
# Lanza un programa en la sesión de escritorio de la PC, espera a que termine e imprime su
# salida. Una ventana abierta desde SSH no aparece en el escritorio; por eso va en una
# tarea programada interactiva (la sesión debe estar iniciada y sin bloquear).
#
#   herramientas/windows/app.sh <segundos> <programa> [argumentos…]
#   herramientas/windows/app.sh 60 'target\debug\examples\sonda.exe' ink
#   TRAZO_VARIABLES='RUST_LOG=info OTRA=1' herramientas/windows/app.sh 60 'target\debug\trazo.exe'
#
# La ruta es relativa a %USERPROFILE%\trazo. Si se agota el tiempo, cierra el programa.
# Sale con 0 solo si el programa terminó con 0.
SEGUNDOS="${1:?Faltan los segundos de espera}"; PROGRAMA="${2:?Falta el programa}"; shift 2
. "$(dirname "$0")/comun.sh"
VARIABLES=""
for par in $TRAZO_VARIABLES; do VARIABLES="${VARIABLES}set \"${par}\"
"; done
SALIDA="$({
cat <<PS
\$dir = "\$env:USERPROFILE\\trazo-herramientas"
New-Item -ItemType Directory -Force -Path \$dir | Out-Null
\$cmd = @"
@echo off
cd /d \$env:USERPROFILE\\trazo
${VARIABLES}"${PROGRAMA}" $* > "\$dir\\app.txt" 2>&1
>> "\$dir\\app.txt" echo salida=%ERRORLEVEL%
echo FIN_DE_LA_APP>> "\$dir\\app.txt"
"@
Set-Content -Path "\$dir\\lanzar.cmd" -Value \$cmd -Encoding Oem
Remove-Item "\$dir\\app.txt" -ErrorAction SilentlyContinue
# conhost --headless: sin él, la terminal de Windows 11 deja una ventana encima de la app.
\$accion = "conhost.exe --headless cmd /c \$dir\\lanzar.cmd"
schtasks /create /tn TrazoApp /tr \$accion /sc once /st 23:59 /ru \$env:USERNAME /it /f 2>&1 | Out-Null
schtasks /run /tn TrazoApp | Out-Null
\$listo = \$false
for (\$i = 0; \$i -lt (${SEGUNDOS} * 2); \$i++) {
  Start-Sleep -Milliseconds 500
  if ((Get-Content "\$dir\\app.txt" -Raw -ErrorAction SilentlyContinue) -match 'FIN_DE_LA_APP') { \$listo = \$true; break }
}
if (-not \$listo) {
  'NO TERMINO EN EL TIEMPO DADO: se cierra'
  \$ruta = Join-Path "\$env:USERPROFILE\\trazo" '${PROGRAMA}'
  Get-Process | Where-Object { \$_.Path -eq \$ruta } | Stop-Process -Force
  Start-Sleep -Milliseconds 500
}
schtasks /delete /tn TrazoApp /f | Out-Null
if (Test-Path "\$dir\\app.txt") { Get-Content "\$dir\\app.txt" -Encoding UTF8 } else { 'SIN SALIDA: no arranco (¿sesion cerrada o bloqueada?)' }
PS
} | "$AQUI/ps.sh")"
printf '%s\n' "$SALIDA" | grep -v '^FIN_DE_LA_APP'
case "$SALIDA" in *"NO TERMINO EN EL TIEMPO"*) exit 1;; *"salida=0"*) exit 0;; *) exit 1;; esac
