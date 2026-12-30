; Per-user installer. Compiled by package.ps1, which passes AppVersion and SourceDir.

[Setup]
; Identifies the app across versions: never change it.
AppId={{6F1C2B7E-3A94-4D58-9C1E-8B5A2D7F4E31}
AppName=Anotio
AppVersion={#AppVersion}
AppPublisher=Mario Serrano
AppPublisherURL=https://github.com/marioser/anotio
AppSupportURL=https://github.com/marioser/anotio/issues
VersionInfoVersion={#AppVersion}
PrivilegesRequired=lowest
; %LOCALAPPDATA%\Programs\Anotio. No choice of folder, so it can never be the one with the recordings.
DefaultDirName={autopf}\Anotio
DisableDirPage=yes
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
LicenseFile={#SourceDir}\LICENSE
SetupIconFile=..\..\assets\anotio.ico
UninstallDisplayIcon={app}\Anotio.exe
; Closed even if it does not answer. An interrupted recording is recovered at the next start.
CloseApplications=force
RestartApplications=no
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
OutputDir=..\..\dist
OutputBaseFilename=Anotio-{#AppVersion}-windows-x64-setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[CustomMessages]
en.WebView2Missing=Anotio needs the Microsoft Edge WebView2 Runtime, which is not installed on this computer.%n%nOpen Microsoft's download page now?
es.WebView2Missing=Anotio necesita Microsoft Edge WebView2 Runtime, que no está instalado en este equipo.%n%n¿Abrir ahora la página de descarga de Microsoft?

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Anotio"; Filename: "{app}\Anotio.exe"
Name: "{autodesktop}\Anotio"; Filename: "{app}\Anotio.exe"; Tasks: desktopicon

[Registry]
; The app writes this value itself to start with the session; only the uninstaller touches it here.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Anotio"; Flags: dontcreatekey uninsdeletevalue

[Run]
Filename: "{app}\Anotio.exe"; Description: "{cm:LaunchProgram,Anotio}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; The uninstaller cannot delete a running .exe.
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM Anotio.exe"; Flags: runhidden; RunOnceId: "CloseAnotio"

; No [UninstallDelete]: recordings and settings in %LOCALAPPDATA%\Anotio stay.

[Code]
function HasRuntime(Root: Integer; Path: String): Boolean;
var
  Version: String;
begin
  Result := RegQueryStringValue(Root, Path + '\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Version)
    and (Version <> '') and (Version <> '0.0.0.0');
end;

function InitializeSetup: Boolean;
var
  Code: Integer;
begin
  Result := True;
  if not HasRuntime(HKLM32, 'SOFTWARE') and not HasRuntime(HKCU, 'Software') then
    if SuppressibleMsgBox(CustomMessage('WebView2Missing'), mbConfirmation, MB_YESNO, IDNO) = IDYES then
      ShellExec('open', 'https://developer.microsoft.com/microsoft-edge/webview2/', '', '', SW_SHOWNORMAL, ewNoWait, Code);
end;
