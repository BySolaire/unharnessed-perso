; Un seul fichier à ouvrir : l'app, le CLI et uv, pour l'utilisateur courant et
; sans droits administrateur. Compilé par bundle.ps1.
#ifndef AppVersion
  #error AppVersion manque
#endif
[Setup]
AppId={{6B0C2E0E-5B7B-4B0B-9C57-0B4C7C0E8F13}
AppName=Unharnessed Perso
AppVersion={#AppVersion}
AppPublisher=BySolaire
AppPublisherURL=https://github.com/BySolaire/unharnessed-perso
DefaultDirName={localappdata}\Programs\Unharnessed Perso
DefaultGroupName=Unharnessed Perso
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
DisableWelcomePage=yes
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
WizardStyle=modern
SetupIconFile={#Icon}
UninstallDisplayIcon={app}\Unharnessed Perso.exe
UninstallDisplayName=Unharnessed Perso
Compression=lzma2/max
SolidCompression=yes
SourceDir={#Source}
OutputDir={#Output}
OutputBaseFilename={#Name}

[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"

[Tasks]
Name: "bureau"; Description: "Créer un raccourci sur le Bureau"

[InstallDelete]
; Une version précédente du moteur ne doit pas se mélanger à la nouvelle.
Type: filesandordirs; Name: "{app}\engine"

[Files]
Source: "*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{autoprograms}\Unharnessed Perso"; Filename: "{app}\Unharnessed Perso.exe"
Name: "{autodesktop}\Unharnessed Perso"; Filename: "{app}\Unharnessed Perso.exe"; Tasks: bureau

[Run]
Filename: "{app}\Unharnessed Perso.exe"; Description: "Ouvrir Unharnessed Perso"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: filesandordirs; Name: "{app}\engine"
; Son Python, qui se reconstruit. Les conversations et les comptes restent.
Type: filesandordirs; Name: "{%USERPROFILE}\.unharnessed\perso"
