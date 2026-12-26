; Instalador de Trazo. Se compila en Windows: ISCC /DVersion=0.1.0 instalador\trazo.iss
#ifndef Version
  #error Falta /DVersion
#endif
[Setup]
AppId={{6E0B6C1B-3C0B-4B8E-9C55-7A2F1D4E8A10}
AppName=Trazo
AppVersion={#Version}
AppPublisher=Trazo
DefaultDirName={localappdata}\Programs\Trazo
DisableProgramGroupPage=yes
DisableDirPage=yes
; Por usuario: no pide permisos de administrador.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputDir=..\dist
OutputBaseFilename=Instalar-Trazo-{#Version}
SetupIconFile=..\crates\app\assets\icono.ico
UninstallDisplayIcon={app}\Trazo.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; Cerrar a la fuerza podría cortar un guardado: se pide cerrar la app.
CloseApplications=yes
; Al actualizarse sola, que no se crucen dos instaladores.
SetupMutex=TrazoInstalador
[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
[Files]
Source: "..\target\release\trazo.exe"; DestDir: "{app}"; DestName: "Trazo.exe"; Flags: ignoreversion
Source: "..\target\release\examples\sonda.exe"; DestDir: "{app}"; DestName: "ProbarTableta.exe"; Flags: ignoreversion
Source: "..\crates\app\assets\fuentes\*.txt"; DestDir: "{app}\licencias"; Flags: ignoreversion skipifsourcedoesntexist
[Icons]
Name: "{autoprograms}\Trazo"; Filename: "{app}\Trazo.exe"
Name: "{autodesktop}\Trazo"; Filename: "{app}\Trazo.exe"
[Run]
Filename: "{app}\Trazo.exe"; Description: "Abrir Trazo"; Flags: nowait postinstall skipifsilent
; «Actualizar» dentro de la app: instala en silencio y la vuelve a abrir.
Filename: "{app}\Trazo.exe"; Flags: nowait; Check: Reabrir
[Code]
function Reabrir: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:ABRIR|0}') = '1');
end;
