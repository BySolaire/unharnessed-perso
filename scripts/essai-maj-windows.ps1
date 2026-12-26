# Une ancienne version se met à jour, sur un PC de test : refus des fichiers
# falsifiés, installation à la fermeture, puis avec le bouton, et place de la
# fenêtre qui se rouvre.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
if ($env:CI -ne 'true') { throw 'Réservé à une machine de test.' }
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$root = (Get-Location).Path
$new = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([\d.]+)"$' | Select-Object -First 1).Matches[0].Groups[1].Value
$old = '0.9.0'
$feed = Join-Path $env:RUNNER_TEMP 'maj'; $state = Join-Path $env:RUNNER_TEMP 'espace-maj'
New-Item -ItemType Directory -Force $feed, essai | Out-Null
$place = Join-Path $env:LOCALAPPDATA 'Programs\Unharnessed Perso'
$exe = Join-Path $place 'Unharnessed Perso.exe'
$fresh = (Get-Item "dist\$new\*-setup.exe").FullName
$key = cargo run -q --example signer -- cle (Join-Path $feed 'essai.key')
cargo run -q --example signer -- cle (Join-Path $feed 'autre.key') | Out-Null

$env:UH_UPDATE_FEED = 'http://127.0.0.1:8123/releases.json'
$env:UH_UPDATE_FILES = 'http://127.0.0.1:8123'
$env:UH_UPDATE_KEY = $key
$env:UH_FEATURES = 'update-test'
$text = [IO.File]::ReadAllText("$root\Cargo.toml")
[IO.File]::WriteAllText("$root\Cargo.toml", $text.Replace("version=`"$new`"", "version=`"$old`""))
cargo update -q --offline -p atelier-perso
./bundle.ps1
git checkout -q Cargo.toml Cargo.lock
$before = (Get-Item "dist\$old\*-setup.exe").FullName
$server = Start-Process python -ArgumentList '-m', 'http.server', '8123', '--bind', '127.0.0.1', '--directory', $feed -PassThru -WindowStyle Hidden
$env:UH_PERSO_STATE_DIR = $state

Add-Type -Namespace Essai -Name Ecran -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] public struct Area { public int Left, Top, Right, Bottom; }
[StructLayout(LayoutKind.Sequential)] public struct Spot { public int X, Y; }
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Spot spot);
[DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr window, uint kind);
[DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Area area);
// Sur neuf points de la fenêtre, combien la montrent vraiment.
public static int Seen(IntPtr window) {
  Area a; GetWindowRect(window, out a);
  int seen = 0;
  for (int i = 0; i < 9; i++) {
    Spot s;
    s.X = a.Left + (a.Right - a.Left) * (i % 3 + 1) / 4;
    s.Y = a.Top + (a.Bottom - a.Top) * (i / 3 + 1) / 4;
    if (GetAncestor(WindowFromPoint(s), 2) == window) seen++;
  }
  return seen;
}
'@

function Capture([string]$Name) {
  $area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $shot = New-Object System.Drawing.Bitmap $area.Width, $area.Height
  [System.Drawing.Graphics]::FromImage($shot).CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
  $shot.Save("$root\essai\$Name.png")
}
function Fail([string]$Why) {
  Capture 'maj-echec'
  Get-ChildItem "$state\updates" -Recurse -ErrorAction SilentlyContinue | ForEach-Object { Write-Host $_.FullName $_.Length }
  throw "ÉCHEC : $Why"
}
function Until([int]$Seconds, [scriptblock]$Test) {
  for ($i = 0; $i -lt $Seconds; $i++) { if (& $Test) { return $true }; Start-Sleep -Seconds 1 }
  $false
}
function Shown { (Get-Item $exe).VersionInfo.ProductVersion }
function Running { Get-Process 'Unharnessed Perso' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe } }
function Setup { Get-Process | Where-Object { $_.Name -like '*-setup*' } }
function Begin {
  Running | Stop-Process -Force
  Start-Sleep -Seconds 2
  if (Test-Path $state) { Remove-Item $state -Recurse -Force }
  New-Item -ItemType Directory $state | Out-Null
  New-Item -ItemType File (Join-Path $state 'glacier-v2.seen') | Out-Null
  Start-Process $before '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -Wait
  if ((Shown) -ne $old) { Fail "ancienne version non installée : $(Shown)" }
  Start-Process $exe
  if (-not (Until 15 { (Running).MainWindowHandle -gt 0 })) { Fail 'l''ancienne version ne s''ouvre pas' }
}
function Ready { Test-Path "$state\updates\$new\$(Split-Path $fresh -Leaf)" }
function Leave {
  [void](Running).CloseMainWindow()
  if (-not (Until 20 { -not (Running) })) { Fail 'l''app ne se ferme pas' }
}
function Send([string]$Keys, [int]$Wait = 1) {
  [void](New-Object -ComObject WScript.Shell).AppActivate((Running).Id)
  Start-Sleep -Milliseconds 300
  [System.Windows.Forms.SendKeys]::SendWait($Keys)
  Start-Sleep -Seconds $Wait
}

# L'app s'est-elle rouverte devant la fenêtre plein écran, ou derrière ? Rend vrai si
# elle a aussi le clavier.
function Place([string]$When, [string]$Name, [bool]$Front) {
  Start-Sleep -Seconds 4
  Capture $Name
  $window = (Running).MainWindowHandle
  $seen = [Essai.Ecran]::Seen($window)
  $typing = [Essai.Ecran]::GetForegroundWindow() -eq $window
  Write-Host "$When : visible sur $seen points sur 9, clavier $typing"
  if ($seen -ne $(if ($Front) { 9 } else { 0 })) { Fail "$When : fenêtre à la mauvaise place" }
  $typing
}
# Quelqu'un se sert d'une autre app quand l'installateur rouvre celle-ci.
function Elsewhere([string]$Reopen) {
  Running | Stop-Process -Force
  Start-Sleep -Seconds 2
  if (-not (New-Object -ComObject WScript.Shell).AppActivate($other.Id)) { Fail 'la fenêtre plein écran a disparu' }
  Start-Sleep -Milliseconds 300
  [System.Windows.Forms.SendKeys]::SendWait('a')
  Start-Process $fresh '/SILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/UPDATE=1', "/REOPEN=$Reopen"
  if (-not (Until 90 { (Running).MainWindowHandle -gt 0 -and -not (Setup) })) { Fail 'l''app ne se rouvre pas' }
}

foreach ($kind in 'fausse-cle', 'falsifie') {
  python scripts/essai-maj.py $feed $new $fresh windows-x64 $kind
  Begin
  Start-Sleep -Seconds 14
  if (Ready) { Fail "$kind acceptée" }
  Leave
  Start-Sleep -Seconds 6
  if ((Setup) -or (Shown) -ne $old) { Fail "$kind installée" }
  Write-Host "OK : $kind refusée"
}
python scripts/essai-maj.py $feed $new $fresh windows-x64 bon
Begin
if (-not (Until 60 { Ready })) { Fail 'mise à jour non préparée' }
Start-Sleep -Seconds 3
Capture 'maj-1-bouton'
Leave
if (-not (Until 90 { (Shown) -eq $new -and -not (Setup) })) { Fail 'rien à la fermeture' }
Start-Sleep -Seconds 3
if (Running) { Fail 'l''app s''est rouverte seule' }
Write-Host 'OK : installée à la fermeture'

$other = Start-Process notepad -WindowStyle Maximized -PassThru
Start-Sleep -Seconds 3
Begin
if (-not (Until 60 { Ready })) { Fail 'mise à jour non préparée' }
Start-Sleep -Seconds 3
Send '^k'
Send 'vers la'
$start = Get-Date
Send '{ENTER}' 0
Start-Sleep -Seconds 3
Capture 'maj-2-pendant'
if (-not (Until 90 { Test-Path "$state\updates\started-$new" })) { Fail 'la nouvelle version ne se rouvre pas' }
Write-Host "OK : bouton, rouverte en $([int]((Get-Date) - $start).TotalSeconds) s"
if (-not (Place 'Après le bouton' 'maj-3-rouverte' $true)) { Fail 'devant, mais sans le clavier' }
if ((Shown) -ne $new) { Fail 'la nouvelle version n''est pas installée' }
Write-Host 'OK : devant les autres fenêtres, prête à écrire'

# La 2.15.0 et les précédentes ne cèdent pas leur place : Windows peut refuser le clavier.
Elsewhere 1
[void](Place 'Sans l''accord de Windows' 'maj-4-devant' $true)
Write-Host 'OK : devant, même sans l''accord de Windows'
Elsewhere 2
if (Place 'Une autre app utilisée avant la fermeture' 'maj-5-derriere' $false) { Fail 'le clavier a été pris' }
Write-Host 'OK : ne recouvre pas ce qui est utilisé'

# Quelqu'un rouvre l'app pendant qu'elle s'installe à la fermeture.
Begin
if (-not (Until 60 { Ready })) { Fail 'mise à jour non préparée' }
Start-Sleep -Seconds 3
Leave
if (-not (Until 10 { Setup })) { Fail 'l''installation ne commence pas' }
Start-Process $exe
if (-not (Until 90 { (Shown) -eq $new -and (Running) -and -not (Setup) })) { Fail 'rouverte à la main : l''app ne revient pas' }
Start-Sleep -Seconds 3
if (@(Running).Count -ne 1) { Fail 'l''app est ouverte deux fois' }
if ([Essai.Ecran]::Seen((Running).MainWindowHandle) -ne 9) { Fail 'rouverte à la main : l''app est cachée' }
Write-Host 'OK : rouverte à la main pendant l''installation'
Running | Stop-Process -Force
Stop-Process -Id $server.Id, $other.Id
Remove-Item "dist\$old" -Recurse -Force
