; YT Music (ytm_webview) installer. Build with scripts\build-installer.ps1, which passes
; AppVersion from Cargo.toml. Installs for the current user only: no administrator needed.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#define AppName "YT Music"
#define AppExe "ytm_webview.exe"
#define Root ".."

[Setup]
AppId={{8F3C2A51-6D4E-4B7A-9C1F-2E5D7A0B4C63}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=ytm_webview (personal build)
DefaultDirName={autopf}\{#AppName}
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir={#Root}\dist
OutputBaseFilename=YTMusic-Setup-{#AppVersion}
SetupIconFile={#Root}\assets\icon.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=force
RestartApplications=no

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
es.WebView2Install=Instalando el componente WebView2 de Microsoft...
en.WebView2Install=Installing Microsoft's WebView2 component...
es.WebView2Missing=No se pudo instalar WebView2 de Microsoft, que YT Music necesita.%n%nInstálalo desde https://developer.microsoft.com/microsoft-edge/webview2/ y vuelve a abrir YT Music.
en.WebView2Missing=Microsoft WebView2, which YT Music needs, couldn't be installed.%n%nInstall it from https://developer.microsoft.com/microsoft-edge/webview2/ and open YT Music again.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#Root}\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
; Microsoft's signed Evergreen bootstrapper, used only where WebView2 is missing
Source: "MicrosoftEdgeWebview2Setup.exe"; DestDir: "{tmp}"; Flags: deleteafterinstall; Check: NeedsWebView2

[InstallDelete]
; left by the earlier script-based install (scripts\install.ps1)
Type: files; Name: "{app}\uninstall.ps1"

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; Comment: "YouTube Music en una ventana ligera"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{tmp}\MicrosoftEdgeWebview2Setup.exe"; Parameters: "/silent /install"; StatusMsg: "{cm:WebView2Install}"; Flags: waituntilterminated; Check: NeedsWebView2
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
; the app's own updater runs this silently with /UPDATE: start the new version afterwards
Filename: "{app}\{#AppExe}"; Flags: nowait; Check: IsAppUpdate

[Code]
function IsAppUpdate: Boolean;
begin
  Result := WizardSilent and (Pos('/UPDATE', UpperCase(GetCmdTail)) > 0);
end;

const
  WebView2Key = 'Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';

function HasVersion(Root: Integer; Key: String): Boolean;
var
  V: String;
begin
  Result := RegQueryStringValue(Root, Key, 'pv', V) and (V <> '') and (V <> '0.0.0.0');
end;

{ WebView2 Runtime installed machine-wide (either registry view) or for this user }
function HasWebView2(): Boolean;
begin
  Result := HasVersion(HKLM, 'SOFTWARE\WOW6432Node\' + WebView2Key)
    or HasVersion(HKLM, 'SOFTWARE\' + WebView2Key)
    or HasVersion(HKCU, 'Software\' + WebView2Key);
end;

function NeedsWebView2(): Boolean;
begin
  Result := not HasWebView2();
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
  begin
    { the entry the script-based install made; this installer's own replaces it }
    RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\YTMusicWebView');
    if not HasWebView2() then
      MsgBox(ExpandConstant('{cm:WebView2Missing}'), mbError, MB_OK);
  end;
end;
