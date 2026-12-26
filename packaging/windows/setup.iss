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
SetupMutex=UnharnessedPersoSetup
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
Filename: "{app}\Unharnessed Perso.exe"; Parameters: "--installed"; Description: "Ouvrir Unharnessed Perso"; Flags: nowait postinstall skipifsilent
Filename: "{app}\Unharnessed Perso.exe"; Parameters: "{code:Opening}"; Flags: nowait skipifnotsilent; Check: Reopen

[UninstallDelete]
Type: filesandordirs; Name: "{app}\engine"
; Son Python, qui se reconstruit. Les conversations et les comptes restent.
Type: filesandordirs; Name: "{%USERPROFILE}\.unharnessed\perso"

[Code]
var
  Installed: Boolean;

function Flag: String;
begin
  Result := AddBackslash(GetTempDir) + 'uh-perso-reopen';
end;

function Reopen: Boolean;
begin
  Result := (ExpandConstant('{param:REOPEN|0}') <> '0') or FileExists(Flag);
end;

{ L'app se rouvre devant, sauf si une autre était utilisée quand elle s'est fermée.
  Rouverte à la main pendant l'installation, elle vient toujours devant. }
function Opening(Param: String): String;
begin
  Result := '--installed';
  if (ExpandConstant('{param:REOPEN|0}') = '2') and not FileExists(Flag) then
    Result := Result + ' --behind';
end;

function Free(const Name: String): Boolean;
var
  Stream: TFileStream;
begin
  Result := True;
  if FileExists(Name) then
    try
      Stream := TFileStream.Create(Name, fmOpenReadWrite or fmShareExclusive);
      Stream.Free;
    except
      Result := False;
    end;
end;

{ Lancé par l'app elle-même : rien n'est touché avant qu'elle soit fermée, avec
  son moteur. Sinon l'ancienne version reste entière. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  I: Integer;
begin
  Result := '';
  if ExpandConstant('{param:UPDATE|0}') <> '1' then
    exit;
  for I := 1 to 200 do
  begin
    if not CheckForMutexes('UnharnessedPersoApp')
      and Free(ExpandConstant('{app}\Unharnessed Perso.exe'))
      and Free(ExpandConstant('{app}\engine\cli\unharnessed.exe'))
      and Free(ExpandConstant('{app}\engine\uv\uv.exe')) then
      exit;
    Sleep(200);
  end;
  Result := 'Unharnessed Perso est encore ouvert.';
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    Installed := True;
  if CurStep = ssDone then
    DeleteFile(Flag);
end;

procedure DeinitializeSetup;
var
  Code: Integer;
  How: String;
begin
  if (not Installed) and (ExpandConstant('{param:UPDATE|0}') = '1') and Reopen then
  begin
    How := Opening('');
    DeleteFile(Flag);
    Exec(ExpandConstant('{localappdata}\Programs\Unharnessed Perso\Unharnessed Perso.exe'), How, '', SW_SHOWNORMAL, ewNoWait, Code);
  end;
end;
