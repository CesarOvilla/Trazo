#!/bin/sh
# Cambia la resolución de la pantalla (virtual) de la PC, dentro de la sesión iniciada.
#   ./resolucion.sh 1920 1080 [hercios]
. "$(dirname "$0")/comun.sh"
W="${1:?ancho}"; H="${2:?alto}"; HZ="${3:-60}"
case "$W$H$HZ" in *[!0-9]*) echo "Solo números" >&2; exit 2;; esac
{ printf '$w=%s; $h=%s; $hz=%s\n' "$W" "$H" "$HZ"; cat <<'PS'
$dir="$env:USERPROFILE\trazo-herramientas"
$g=@'
param($w,$h,$hz)
Add-Type @"
using System; using System.Runtime.InteropServices;
public class R {
 [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)] public struct DM { [MarshalAs(UnmanagedType.ByValTStr,SizeConst=32)] public string n; public short a,b,sz,ex; public int f; public int px,py,o,fo; public short c,d,y,t,co; [MarshalAs(UnmanagedType.ByValTStr,SizeConst=32)] public string fn; public short lp; public int bpp,w,h,fl,hz; public int i1,i2,i3,i4,i5,i6,i7,i8; }
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern bool EnumDisplaySettingsW(string n,int i,ref DM d);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern int ChangeDisplaySettingsW(ref DM d,int f);
 public static string Set(int w,int h,int hz){ var m=new DM(); m.sz=(short)Marshal.SizeOf(m); EnumDisplaySettingsW(null,-1,ref m); m.w=w;m.h=h;m.hz=hz;m.f=0x580000; int r=ChangeDisplaySettingsW(ref m,1); EnumDisplaySettingsW(null,-1,ref m); return "resultado "+r+" -> "+m.w+"x"+m.h+"@"+m.hz; }
}
"@
[R]::Set($w,$h,$hz) | Set-Content "$env:USERPROFILE\trazo-herramientas\resolucion.txt" -Encoding UTF8
'@
Set-Content "$dir\resolucion.ps1" $g -Encoding UTF8; Remove-Item "$dir\resolucion.txt" -EA SilentlyContinue
schtasks /create /tn TrazoResolucion /tr "powershell -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File $dir\resolucion.ps1 $w $h $hz" /sc once /st 23:59 /ru $env:USERNAME /it /f 2>&1 | Out-Null
schtasks /run /tn TrazoResolucion | Out-Null
for($i=0;$i -lt 30;$i++){Start-Sleep -Milliseconds 500; if(Test-Path "$dir\resolucion.txt"){break}}; Start-Sleep 1
Get-Content "$dir\resolucion.txt"; schtasks /delete /tn TrazoResolucion /f | Out-Null
PS
} | "$(dirname "$0")/ps.sh"
