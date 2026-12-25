# Installe l'app comme le ferait quelqu'un qui n'a rien d'autre, parcourt le premier
# lancement au clavier, garde des captures dans essai\, puis désinstalle.
# Pour une machine de test : le dossier %USERPROFILE%\.unharnessed\perso est effacé.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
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

$setup = Get-ChildItem dist -Recurse -Filter *-setup.exe | Select-Object -First 1
$done = Start-Process $setup.FullName '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -Wait -PassThru
if ($done.ExitCode -ne 0) { throw "Installation : code $($done.ExitCode)" }
$app = Start-Process (Join-Path $home_ 'Unharnessed Perso.exe') -PassThru
$start = Get-Date
Start-Sleep -Seconds 6
Assert-Open $app
Capture '01-bienvenue'
Send $app '{RIGHT}' 3
Capture '02-compte'
Send $app '{RIGHT}'
Capture '03-projet'
Send $app '{RIGHT}'
Capture '04-pret'
Send $app '{ENTER}' 8
Capture '05-premier-fil'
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
$written = Get-ChildItem $home_ -Recurse -Directory -Filter __pycache__
if ($written) { throw "Python a écrit dans l'app : $($written[0].FullName)" }
[void]$app.CloseMainWindow()
if (-not $app.WaitForExit(20000)) { Capture '11-fermeture'; throw 'L''app ne se ferme pas' }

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
