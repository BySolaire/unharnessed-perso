# Installe l'app comme le ferait quelqu'un qui n'a rien d'autre, parcourt le premier
# lancement au clavier, garde des captures dans essai\, puis désinstalle.
# Pour une machine de test : le dossier %USERPROFILE%\.unharnessed\perso est effacé.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public struct Cadre { public int Gauche, Haut, Droite, Bas; }
public static class Souris {
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Cadre frame);
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr window);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint action, int x, int y, uint data, UIntPtr extra);
}
'@
if (Test-Path essai) { Remove-Item essai -Recurse -Force }
New-Item -ItemType Directory essai | Out-Null
foreach ($name in 'uv', 'unharnessed') {
  $seen = Get-Command $name -ErrorAction SilentlyContinue
  Write-Host "$name déjà présent : $([bool]$seen)"
}
$space = Join-Path ([IO.Path]::GetTempPath()) "uh-essai-$PID"
New-Item -ItemType Directory -Force $space | Out-Null
$env:UH_PERSO_STATE_DIR = $space
$home_ = Join-Path $env:LOCALAPPDATA 'Programs\Unharnessed Perso'
$python = Join-Path $env:USERPROFILE '.unharnessed\perso\kernel-venv\Scripts\python.exe'

function Capture([string]$Name) {
  $area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $shot = New-Object System.Drawing.Bitmap $area.Width, $area.Height
  [System.Drawing.Graphics]::FromImage($shot).CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
  $shot.Save((Join-Path (Get-Location) "essai\$Name.png"))
}
function Assert-Open($App) {
  $App.Refresh()
  if ($App.HasExited) { throw "L'app s'est fermée, code $($App.ExitCode)" }
  if ($App.MainWindowHandle -eq 0) { throw "L'app n'a pas de fenêtre" }
}
function Send($App, [string]$Keys, [int]$Wait = 2) {
  [void](New-Object -ComObject WScript.Shell).AppActivate($App.Id)
  Start-Sleep -Milliseconds 300
  [System.Windows.Forms.SendKeys]::SendWait($Keys)
  Start-Sleep -Seconds $Wait
  Assert-Open $App
}
# La fenêtre est retenue une fois pour toutes : sous la souris, la bulle d'aide d'un
# bouton passerait pour elle.
function Frame {
  $frame = New-Object Cadre
  [void][Souris]::GetWindowRect($window, [ref]$frame)
  $frame
}
# Comme une main : la souris arrive, appuie, avance peu à peu, puis relâche.
function Drag([int]$X, [int]$Y, [int]$Dx = 0, [int]$Dy = 0) {
  foreach ($near in 2, 0) { [void][Souris]::SetCursorPos($X + $near, $Y); Start-Sleep -Milliseconds 150 }
  [Souris]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
  Start-Sleep -Milliseconds 150
  if ($Dx -or $Dy) {
    foreach ($i in 1..10) { [void][Souris]::SetCursorPos($X + $Dx * $i / 10, $Y + $Dy * $i / 10); Start-Sleep -Milliseconds 40 }
  }
  [Souris]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
  Start-Sleep -Milliseconds 800
}
# La barre de titre à la souris : déplacer, étirer par le haut, agrandir et revenir.
# Autour de la page, Windows compte 8 pixels de bord invisible.
function Test-Titlebar([string]$Page, [int]$Shift) {
  $a = Frame
  $x = [int](($a.Gauche + $a.Droite) / 2)
  Drag $x ($a.Haut + 24) $Shift 20
  $b = Frame
  if ([math]::Abs($b.Gauche - $a.Gauche - $Shift) -gt 6 -or [math]::Abs($b.Haut - $a.Haut - 20) -gt 6) {
    Capture "souris-$Page"; throw "$Page : la fenêtre ne se déplace pas ($($a.Gauche),$($a.Haut) puis $($b.Gauche),$($b.Haut))"
  }
  Drag ($x + $Shift) ($b.Haut + 2) 0 -20
  $c = Frame
  if ([math]::Abs($b.Haut - $c.Haut - 20) -gt 6 -or $c.Bas -ne $b.Bas) {
    Capture "souris-$Page"; throw "$Page : le bord du haut n'étire pas la fenêtre"
  }
  Drag ($c.Droite - 8 - 69) ($c.Haut + 24)
  if (-not [Souris]::IsZoomed($window)) { Capture "souris-$Page"; throw "$Page : Agrandir ne répond pas" }
  $d = Frame
  Drag ($d.Droite - 8 - 69) ($d.Haut + 8 + 24)
  if ([Souris]::IsZoomed($window)) { Capture "souris-$Page"; throw "$Page : la fenêtre ne reprend pas sa taille" }
  Write-Host "$Page : fenêtre déplacée, étirée, agrandie et rendue à la souris"
}

$setup = Get-ChildItem dist -Recurse -Filter *-setup.exe | Select-Object -First 1
$done = Start-Process $setup.FullName '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -Wait -PassThru
if ($done.ExitCode -ne 0) { throw "Installation : code $($done.ExitCode)" }
$app = Start-Process (Join-Path $home_ 'Unharnessed Perso.exe') -PassThru
$start = Get-Date
Start-Sleep -Seconds 6
Assert-Open $app
$window = $app.MainWindowHandle
Capture '01-bienvenue'
Test-Titlebar 'Accueil' -60
Send $app '{RIGHT}' 3
Capture '02-compte'
Send $app '{RIGHT}'
Capture '03-projet'
Send $app '{RIGHT}'
Capture '04-pret'
Send $app '{ENTER}' 8
Capture '05-premier-fil'
$loaded = Get-Process unharnessed -Module -ErrorAction SilentlyContinue |
  Where-Object ModuleName -eq 'vcruntime140.dll' | Select-Object -ExpandProperty FileName -Unique
Write-Host "Bibliothèque Visual C++ du moteur : $($loaded -join ', ')"
if (-not $loaded -or ($loaded -notlike "$home_\*")) { throw 'Le moteur ne prend pas la bibliothèque livrée avec l''app' }
Test-Titlebar 'Fil' 60
Send $app 'Bonjour{ENTER}' 3
Capture '06-sans-compte'
Send $app '{ENTER}'
Capture '07-retour-au-fil'
Send $app '^t' 6
Send $app 'echo "bonjour $PWD"{ENTER}' 3
Capture '08-terminal'
Send $app 'exit{ENTER}' 3
Send $app '^t'
Send $app '^,' 3
Capture '09-reglages'
Send $app '{ESC}'
while (-not (Test-Path (Join-Path $env:USERPROFILE '.unharnessed\perso\kernel-venv\.bootstrap-version'))) {
  if (((Get-Date) - $start).TotalSeconds -gt 420) { Capture '10-python-absent'; throw 'Python n''a pas été préparé' }
  Start-Sleep -Seconds 3
}
Write-Host "Python prêt en $([int]((Get-Date) - $start).TotalSeconds) s"
Start-Sleep -Seconds 5
Capture '10-python-pret'
& $python -c 'import rlm, numpy, pandas; print("moteur Python utilisable")'
if ($LASTEXITCODE -ne 0) { throw 'Le Python préparé ne fonctionne pas' }
& $python scripts\essai-kernel.py (Join-Path $home_ 'engine\cli\unharnessed.exe')
if ($LASTEXITCODE -ne 0) { throw 'Le kernel ne fait pas tourner de cellule' }
$written = Get-ChildItem $home_ -Recurse -Directory -Filter __pycache__
if ($written) { throw "Python a écrit dans l'app : $($written[0].FullName)" }
$last = Frame
Drag ($last.Droite - 8 - 23) ($last.Haut + 24)
if (-not $app.WaitForExit(20000)) { Capture '11-fermeture'; throw 'La croix ne ferme pas l''app' }

# Le désinstallateur rend la main avant d'avoir fini.
$gone = Start-Process (Join-Path $home_ 'unins000.exe') '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -Wait -PassThru
if ($gone.ExitCode -ne 0) { throw "Désinstallation : code $($gone.ExitCode)" }
$venv = Join-Path $env:USERPROFILE '.unharnessed\perso'
$end = (Get-Date).AddSeconds(90)
while (((Test-Path $home_) -or (Test-Path $venv)) -and (Get-Date) -lt $end) { Start-Sleep -Seconds 2 }
foreach ($left in $home_, $venv) {
  if (Test-Path $left) {
    Get-ChildItem $left -Recurse -File | Select-Object -First 10 | ForEach-Object { Write-Host "Reste : $($_.FullName)" }
    throw "La désinstallation a laissé $left"
  }
}
if (-not (Test-Path (Join-Path $env:USERPROFILE '.unharnessed'))) { throw 'Les données du CLI ont disparu' }
Write-Host 'Désinstallation propre'
