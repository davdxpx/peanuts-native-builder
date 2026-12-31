[Setup]
; fixed: the name Inno Setup used as the id before, so an update finds installs made so far
AppId=Peanuts Native Builder
AppName=Peanuts Native Builder
AppVersion={#MyAppVersion}
DefaultDirName={localappdata}\PeanutsNativeBuilder
DefaultGroupName=Peanuts Native Builder
OutputDir=..\dist
OutputBaseFilename=PeanutsBuilder-Setup
Compression=lzma2/fast
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\launcher\PeanutsBuilder.ico
UninstallDisplayIcon={app}\PeanutsBuilder.exe
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; the setup's version in its file properties, as the program carries its own
VersionInfoVersion={#MyAppVersion}
#ifdef SignedUninstallerDir
; code signing (docs/specs/signing.md): the uninstaller comes signed from SignPath, from this folder. A first run writes it
; there unsigned and stops (.github/scripts/unsigned_uninstaller.ps1); the run after it was signed takes it. Without
; /DSignedUninstallerDir the script is as before and nothing is signed
SignedUninstaller=yes
SignedUninstallerDir={#SignedUninstallerDir}
#endif

[InstallDelete]
; 1.2's Python builder (env, gui, upstream) and the program's own folders, so nothing of an older version stays
Type: filesandordirs; Name: "{app}\upstream"
Type: filesandordirs; Name: "{app}\gui"
Type: filesandordirs; Name: "{app}\tools"
Type: filesandordirs; Name: "{app}\env"
Type: filesandordirs; Name: "{app}\qml"
Type: filesandordirs; Name: "{app}\plugins"

[Files]
Source: "..\dist\PeanutsBuilder\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Icons]
Name: "{group}\Peanuts Native Builder"; Filename: "{app}\PeanutsBuilder.exe"
Name: "{autodesktop}\Peanuts Native Builder"; Filename: "{app}\PeanutsBuilder.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\PeanutsBuilder.exe"; Description: "Launch Peanuts Native Builder"; Flags: nowait postinstall skipifsilent
; an update from the builder installs silently and starts the builder again
Filename: "{app}\PeanutsBuilder.exe"; Flags: nowait; Check: WizardSilent
