# Ouvre l'app du ZIP, parcourt ses écrans au clavier et garde des captures dans essai\.
# Pour une machine de test : l'espace utilisé est temporaire.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
if (Test-Path essai) { Remove-Item essai -Recurse -Force }
$zip = Get-ChildItem dist -Recurse -Filter *.zip | Select-Object -First 1
Expand-Archive $zip.FullName -DestinationPath essai
$space = Join-Path ([IO.Path]::GetTempPath()) "uh-essai-$PID"
New-Item -ItemType Directory -Force $space | Out-Null
$env:UH_PERSO_STATE_DIR = $space

function Capture([string]$Name) {
  $area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $shot = New-Object System.Drawing.Bitmap $area.Width, $area.Height
  [System.Drawing.Graphics]::FromImage($shot).CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
  $shot.Save((Join-Path (Get-Location) "essai\$Name.png"))
}
function Start-App {
  $app = Start-Process 'essai\Unharnessed Perso\Unharnessed Perso.exe' -PassThru
  Start-Sleep -Seconds 8
  Assert-Open $app
  $app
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

$app = Start-App
Capture '1-accueil'
Stop-Process -Id $app.Id
Start-Sleep -Seconds 1

# La visite est faite : l'app ouvre directement l'espace de travail.
New-Item -ItemType File (Join-Path $space 'glacier-v2.seen') | Out-Null
$app = Start-App
Capture '2-espace'
Send $app '^k'
Capture '3-commandes'
Send $app '{ESC}'
Send $app '^n' 15
Capture '4-fil'
Send $app '^t' 8
Send $app 'echo "bonjour $PWD"{ENTER}' 3
Capture '5-terminal'
Send $app '^t'
Send $app '^,' 4
Capture '6-reglages'
Stop-Process -Id $app.Id
Remove-Item 'essai\Unharnessed Perso' -Recurse -Force
