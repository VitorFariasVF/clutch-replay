; Instalador do Clutch Replay (Inno Setup 6).
; Gerar: cargo build --release  e depois  ISCC.exe installer\clutch-replay.iss
; Instala só para o usuário atual, sem pedir administrador. Não toca nos clips nem na configuração.
#define App "Clutch Replay"
#define Ver "0.5.5"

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
; Prévias da página "Tema inicial": só existem durante a instalação.
Source: "..\assets\temas\tema-rack-audio.bmp"; Flags: dontcopy
Source: "..\assets\temas\tema-rack-claro.bmp"; Flags: dontcopy
Source: "..\assets\temas\tema-grafite-azul.bmp"; Flags: dontcopy
Source: "..\assets\temas\tema-neve-azul.bmp"; Flags: dontcopy
Source: "..\assets\temas\tema-floresta.bmp"; Flags: dontcopy
Source: "..\assets\temas\tema-ambar.bmp"; Flags: dontcopy
Source: "..\assets\temas\tema-alto-contraste-escuro.bmp"; Flags: dontcopy
Source: "..\assets\temas\tema-alto-contraste-claro.bmp"; Flags: dontcopy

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

[Code]
// Página "Tema inicial": lista dos temas com uma prévia ao lado. Só aparece na primeira instalação,
// não na atualização (que já tem configuração) nem na instalação silenciosa.
var
  ThemePage: TInputOptionWizardPage;
  Preview: TBitmapImage;

function ThemeId(I: Integer): String;
begin
  case I of
    1: Result := 'rack-claro';
    2: Result := 'grafite-azul';
    3: Result := 'neve-azul';
    4: Result := 'floresta';
    5: Result := 'ambar';
    6: Result := 'alto-contraste-escuro';
    7: Result := 'alto-contraste-claro';
  else
    Result := 'rack-audio';
  end;
end;

function ConfigPath: String;
begin
  Result := ExpandConstant('{userappdata}\clutch-replay\config.toml');
end;

procedure ShowPreview;
var
  F: String;
begin
  F := 'tema-' + ThemeId(ThemePage.CheckListBox.ItemIndex) + '.bmp';
  ExtractTemporaryFile(F);
  Preview.Bitmap.LoadFromFile(ExpandConstant('{tmp}\' + F));
end;

procedure ThemeClick(Sender: TObject);
begin
  ShowPreview;
end;

procedure InitializeWizard;
begin
  ThemePage := CreateInputOptionPage(wpSelectTasks, 'Tema inicial', 'Escolha o visual do Clutch Replay',
    'Você pode trocar depois, no botão de tema do app ou em Configurações.', True, False);
  ThemePage.Add('Rack de áudio (padrão)');
  ThemePage.Add('Rack claro');
  ThemePage.Add('Grafite azul');
  ThemePage.Add('Neve azul');
  ThemePage.Add('Floresta');
  ThemePage.Add('Âmbar');
  ThemePage.Add('Alto contraste escuro');
  ThemePage.Add('Alto contraste claro');
  ThemePage.Values[0] := True;
  ThemePage.CheckListBox.Width := ScaleX(150);
  ThemePage.CheckListBox.OnClick := @ThemeClick;
  ThemePage.CheckListBox.OnClickCheck := @ThemeClick;
  Preview := TBitmapImage.Create(ThemePage);
  Preview.Parent := ThemePage.Surface;
  Preview.Left := ThemePage.CheckListBox.Width + ScaleX(12);
  Preview.Top := 0;
  Preview.Width := ThemePage.SurfaceWidth - Preview.Left;
  Preview.Height := Preview.Width * 5 div 8;
  Preview.Stretch := True;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if CurPageID = ThemePage.ID then
    ShowPreview;
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := (PageID = ThemePage.ID) and (WizardSilent or FileExists(ConfigPath));
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  // Só grava o tema quando ainda não há configuração: atualizar não muda o tema de quem já escolheu.
  if (CurStep = ssPostInstall) and (not WizardSilent) and (not FileExists(ConfigPath)) then
  begin
    ForceDirectories(ExtractFileDir(ConfigPath));
    SaveStringToFile(ConfigPath, 'theme = "' + ThemeId(ThemePage.CheckListBox.ItemIndex) + '"' + #13#10, False);
  end;
end;
