; Instalador de MONQUIN (Inno Setup 6).
; Se compila con installer\compilar.ps1, que también construye el .exe.

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

[Setup]
AppId={{8F3C2A51-6B7E-4D8A-9C1F-2E5B7A9D4C13}
AppName=MONQUIN
AppVersion={#AppVersion}
AppVerName=MONQUIN {#AppVersion}
AppPublisher=MONQUIN
VersionInfoVersion={#AppVersion}
VersionInfoDescription=Instalador de MONQUIN
DefaultDirName={autopf}\MONQUIN
DefaultGroupName=MONQUIN
DisableProgramGroupPage=yes
OutputDir=..\dist
OutputBaseFilename=MONQUIN-Setup-{#AppVersion}
#ifexist "..\marca\propia\icono.ico"
SetupIconFile=..\marca\propia\icono.ico
#else
SetupIconFile=..\crates\desktop\ui\icono.ico
#endif
UninstallDisplayIcon={app}\monquin.exe
UninstallDisplayName=MONQUIN
Compression=lzma2/max
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
WizardStyle=modern
MinVersion=10.0
CloseApplications=yes

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Dirs]
; Configuración y tickets: escribibles por todos los usuarios del PC.
; No se borran al desinstalar (contienen la configuración de la base de datos).
Name: "{commonappdata}\MONQUIN"; Permissions: users-modify; Flags: uninsneveruninstall
Name: "{commonappdata}\MONQUIN\tickets"; Permissions: users-modify; Flags: uninsneveruninstall

[Files]
Source: "..\target\release\monquin.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\MONQUIN"; Filename: "{app}\monquin.exe"; WorkingDir: "{app}"
Name: "{group}\Carpeta de tickets"; Filename: "{commonappdata}\MONQUIN\tickets"
Name: "{group}\{cm:UninstallProgram,MONQUIN}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\MONQUIN"; Filename: "{app}\monquin.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\monquin.exe"; Description: "{cm:LaunchProgram,MONQUIN}"; Flags: nowait postinstall skipifsilent

[Code]
// Aviso si PostgreSQL no parece estar instalado en este PC.
function InitializeSetup(): Boolean;
begin
  Result := True;
  if not RegKeyExists(HKLM, 'SOFTWARE\PostgreSQL\Installations') then
    MsgBox('No se ha encontrado PostgreSQL en este equipo.' #13#10#13#10 +
           'MONQUIN necesita PostgreSQL para guardar los datos. Si la base de datos ' +
           'está en otro equipo de la red puedes continuar; si no, instala PostgreSQL ' +
           '(https://www.postgresql.org/download/windows/) antes de abrir MONQUIN.',
           mbInformation, MB_OK);
end;
