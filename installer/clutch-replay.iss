; Instalador do Clutch Replay (Inno Setup 6).
; Gerar: cargo build --release  e depois  ISCC.exe installer\clutch-replay.iss
; Instala só para o usuário atual, sem pedir administrador. Não toca nos clips nem na configuração.
#define App "Clutch Replay"
#define Ver "0.3.7"

[Setup]
AppId={{7B0E4C1A-5D3F-4B7E-9C61-2A8F0D5E1C94}
AppName={#App}
AppVersion={#Ver}
DefaultDirName={localappdata}\Programs\{#App}
DefaultGroupName={#App}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
OutputDir=..\target\installer
OutputBaseFilename=ClutchReplay-Setup-{#Ver}
Compression=lzma2
SolidCompression=yes
LicenseFile=..\LICENSE
UninstallDisplayIcon={app}\clutch-replay.ico
SetupIconFile=..\assets\clutch-replay.ico
CloseApplications=force
; Mesma trava do app: pede para encerrar antes de instalar ou desinstalar.
AppMutex=ClutchReplaySingleInstance

[Languages]
Name: "pt"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
Name: "desktopicon"; Description: "Criar atalho na área de trabalho"; Flags: unchecked
Name: "autostart"; Description: "Iniciar com o Windows (em segundo plano)"; Flags: unchecked

[Files]
Source: "..\target\release\clutch-replay.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"
Source: "..\assets\clutch-replay.ico"; DestDir: "{app}"

[Icons]
Name: "{group}\{#App}"; Filename: "{app}\clutch-replay.exe"; Parameters: "--config"; IconFilename: "{app}\clutch-replay.ico"
Name: "{autodesktop}\{#App}"; Filename: "{app}\clutch-replay.exe"; Parameters: "--config"; IconFilename: "{app}\clutch-replay.ico"; Tasks: desktopicon

[Registry]
; Mesmo valor que o botão "Iniciar com o Windows" da tela usa; a desinstalação remove.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "ClutchReplay"; ValueData: """{app}\clutch-replay.exe"" --background"; Tasks: autostart
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueName: "ClutchReplay"; ValueType: none; Flags: uninsdeletevalue

[Run]
Filename: "{app}\clutch-replay.exe"; Parameters: "--config"; Description: "Abrir o {#App}"; Flags: nowait postinstall skipifsilent
; Atualização pelo próprio app (instalação silenciosa): reabre ao terminar.
; /appargs=--background (atualização com jogo aberto) reabre só na bandeja.
Filename: "{app}\clutch-replay.exe"; Parameters: "{param:appargs|}"; Flags: nowait; Check: WizardSilent
