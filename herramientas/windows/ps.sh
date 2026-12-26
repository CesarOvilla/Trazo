#!/bin/sh
# Ejecuta en la PC el PowerShell que llega por la entrada estándar, como un solo guion.
#   echo '$env:COMPUTERNAME' | herramientas/windows/ps.sh
. "$(dirname "$0")/comun.sh"
win_ssh 'powershell -NoProfile -ExecutionPolicy Bypass -Command "[Console]::InputEncoding=[Text.Encoding]::UTF8; [Console]::OutputEncoding=[Text.Encoding]::UTF8; [Console]::In.ReadToEnd() | Invoke-Expression"'
