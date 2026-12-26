#!/bin/sh
# Trae una captura del escritorio de la PC. Se toma dentro de la sesión iniciada (tarea
# programada interactiva): por SSH no hay escritorio que capturar.
#
#   herramientas/windows/captura.sh <destino.png> [proceso]
#
# Con un proceso (por ejemplo `trazo`) recorta a su ventana principal.
DESTINO="${1:?Falta el archivo de destino (.png)}"; PROCESO="$2"
. "$(dirname "$0")/comun.sh"
sed "s/PROCESO_PEDIDO/$PROCESO/" <<'PS' | "$AQUI/ps.sh"
$dir = "$env:USERPROFILE\trazo-herramientas"
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$guion = @'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class Marco {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT r, int n);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
"@
[Marco]::SetProcessDPIAware() | Out-Null
$rect = [System.Windows.Forms.SystemInformation]::VirtualScreen
$proceso = 'PROCESO_PEDIDO'
if ($proceso) {
    $app = Get-Process $proceso -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
    if ($app) {
        $m = New-Object Marco+RECT
        if ([Marco]::DwmGetWindowAttribute($app.MainWindowHandle, 9, [ref]$m, 16) -eq 0) {
            $rect = New-Object System.Drawing.Rectangle $m.L, $m.T, ($m.R - $m.L), ($m.B - $m.T)
        }
    }
}
$imagen = New-Object System.Drawing.Bitmap $rect.Width, $rect.Height
[System.Drawing.Graphics]::FromImage($imagen).CopyFromScreen($rect.Location, [System.Drawing.Point]::Empty, $rect.Size)
$imagen.Save("$env:USERPROFILE\trazo-herramientas\pantalla.tmp", [System.Drawing.Imaging.ImageFormat]::Png)
$imagen.Dispose()
# Se renombra al final para que nadie lea una imagen a medio escribir.
Move-Item -Force "$env:USERPROFILE\trazo-herramientas\pantalla.tmp" "$env:USERPROFILE\trazo-herramientas\pantalla.png"
'@
Set-Content -Path "$dir\captura.ps1" -Value $guion -Encoding UTF8
Remove-Item "$dir\pantalla.png" -ErrorAction SilentlyContinue
$accion = "conhost.exe --headless powershell -NoProfile -ExecutionPolicy Bypass -File $dir\captura.ps1"
schtasks /create /tn TrazoCaptura /tr $accion /sc once /st 23:59 /ru $env:USERNAME /it /f 2>&1 | Out-Null
schtasks /run /tn TrazoCaptura | Out-Null
for ($i = 0; $i -lt 30; $i++) { Start-Sleep -Milliseconds 500; if (Test-Path "$dir\pantalla.png") { break } }
schtasks /delete /tn TrazoCaptura /f | Out-Null
if (-not (Test-Path "$dir\pantalla.png")) { 'NO SE PUDO CAPTURAR: no hay sesion iniciada o esta bloqueada' }
PS
win_ssh 'type %USERPROFILE%\trazo-herramientas\pantalla.png' > "$DESTINO" 2>/dev/null
[ -s "$DESTINO" ] && echo "guardada en $DESTINO" || { rm -f "$DESTINO"; echo "no llegó ninguna imagen" >&2; exit 1; }
