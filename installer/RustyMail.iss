; Inno Setup script for RustyMail.
; Produces a single RustyMail-Setup-<arch>.exe that installs the release
; binary, adds a Start Menu entry, and registers an uninstaller.
; Works on Windows 7 (Inno Setup 6+ supports Win7 as an install target).

#define MyAppName "RustyMail"
#define MyAppVersion "0.0.0" ; overridden by CI via /DMyAppVersion
#define MyAppPublisher "RustyMail"
#define MyAppExeName "rustymail.exe"

[Setup]
; Unique AppId so upgrades/uninstalls resolve to the same app.
AppId={{A1B2C3D4-5E6F-4708-89AB-0C1D2E3F4001}}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
; OutputBaseFileName includes the arch so 32/64-bit installers don't collide.
OutputBaseFilename=RustyMail-Setup-{#MyAppArch}
DefaultDirName={commonpf}\{#MyAppName}
DefaultGroupName={#MyAppName}
; Win7-compatible UI.
MinVersion=6.1
; The installer ships a 32-bit binary, which runs on 32- AND 64-bit Windows.
; Allow both so the i686 build covers "Win7 32-bit or higher" (incl. x64).
ArchitecturesAllowed=x86 x64
; On 64-bit Windows, still install the 32-bit app into the native (x86) path.
ArchitecturesInstallIn64BitMode=x86
OutputDir=..\installer-out
UninstallDisplayIcon={app}\{#MyAppExeName}
; Let it run per-user on legacy systems.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog

[Files]
; CI renames the cargo output to RustyMail-<arch>.exe in the repo root before
; invoking ISCC, so package from there rather than the raw target dir.
Source: "..\RustyMail-{#MyAppArch}.exe"; DestDir: "{app}"; DestName: "{#MyAppExeName}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Tasks]
Name: desktopicon; Description: "Create a &desktop icon"; GroupDescription: "Additional icons:"

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Launch {#MyAppName}"; Flags: nowait postinstall skipifsilent
