# Compile l'app et prépare l'installateur et le ZIP pour Windows dans dist\<version>\.
# Il faut Rust, les outils C++ de Visual Studio, le SDK Windows et Inno Setup 6.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$target = 'x86_64-pc-windows-msvc'
$found = Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"(\d+\.\d+\.\d+)"$' | Select-Object -First 1
if (-not $found) { throw 'Version introuvable dans Cargo.toml' }
$version = $found.Matches[0].Groups[1].Value

# GPUI compile ses shaders avec fxc.exe, livré avec le SDK Windows.
if (-not $env:GPUI_FXC_PATH) {
  $fxc = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\fxc.exe" -ErrorAction SilentlyContinue |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
  if (-not $fxc) { throw 'fxc.exe introuvable : installe le SDK Windows' }
  $env:GPUI_FXC_PATH = $fxc.FullName
}
$features = if ($env:UH_FEATURES) { @('--features', $env:UH_FEATURES) } else { @() }
cargo build --locked --release --target $target @features
if ($LASTEXITCODE -ne 0) { throw 'La compilation a échoué' }

$name = "Unharnessed-Perso-$version-windows-x64"
$out = Join-Path 'dist' $version
$work = Join-Path $out '.pack'
$app = Join-Path $work 'Unharnessed Perso'
if (Test-Path $work) { Remove-Item $work -Recurse -Force }
New-Item -ItemType Directory -Force -Path (Join-Path $app 'Licences') | Out-Null
Copy-Item "target\$target\release\atelier-perso.exe" (Join-Path $app 'Unharnessed Perso.exe')
Copy-Item LICENSE, LICENSE-GPUI, assets\LICENSE-*, assets\OFL.txt (Join-Path $app 'Licences')

# Le CLI et uv, pour n'avoir rien d'autre à installer. Seules les archives qui
# correspondent à packaging\engine.txt sont utilisées.
$keep = 'target\engine'
New-Item -ItemType Directory -Force -Path $keep | Out-Null
$ProgressPreference = 'SilentlyContinue'
foreach ($line in Select-String -Path packaging\engine.txt -Pattern '^windows-x64 ') {
  $null, $part, $expected, $url = $line.Line -split ' '
  $file = Join-Path $keep "$expected-$($url.Split('/')[-1])"
  if (-not (Test-Path $file)) { Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $file }
  if ((Get-FileHash -Algorithm SHA256 $file).Hash -ne $expected) {
    Remove-Item $file
    throw "Empreinte inattendue : $url"
  }
  $dest = Join-Path $app "engine\$part"
  New-Item -ItemType Directory -Force -Path $dest | Out-Null
  $strip = if ($part -eq 'cli') { 1 } else { 0 }
  & "$env:SystemRoot\System32\tar.exe" -xf $file -C $dest --strip-components $strip
  if ($LASTEXITCODE -ne 0) { throw "Archive illisible : $file" }
}
Remove-Item (Join-Path $app 'engine\uv\uvx.exe'), (Join-Path $app 'engine\uv\uvw.exe')
Copy-Item assets\LICENSE-uv (Join-Path $app 'engine\uv\LICENSE')

# Le CLI demande la bibliothèque Visual C++, absente d'un Windows neuf : sans elle, il
# ne démarre pas. Elle va à côté de lui, comme Microsoft le prévoit.
$cli = Join-Path $app 'engine\cli\unharnessed.exe'
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
function Newest([string]$Path) {
  $found = Get-Item "$vs\VC\$Path" -ErrorAction SilentlyContinue | Sort-Object FullName | Select-Object -Last 1
  if (-not $found) { throw "Absent des outils C++ de Visual Studio : $Path" }
  $found.FullName
}
$dumpbin = Newest 'Tools\MSVC\*\bin\Hostx64\x64\dumpbin.exe'
$runtime = Newest 'Redist\MSVC\14.*\x64\Microsoft.VC*.CRT'
foreach ($line in & $dumpbin /nologo /dependents $cli | Select-String '^\s+((vcruntime|msvcp|concrt)\w*\.dll)\s*$') {
  $dll = $line.Matches[0].Groups[1].Value
  Copy-Item (Join-Path $runtime $dll) (Split-Path $cli)
  Write-Host "Livré avec le CLI : $dll"
}
& $cli --version
if ($LASTEXITCODE -ne 0) { throw 'Le CLI embarqué ne démarre pas' }

$iscc = @("${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe", "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") |
  Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 introuvable : https://jrsoftware.org/isdl.php' }
$root = (Get-Location).Path
& $iscc /Qp "/DAppVersion=$version" "/DSource=$(Join-Path $root $app)" "/DOutput=$(Join-Path $root $out)" "/DName=$name-setup" "/DIcon=$root\packaging\windows\app.ico" packaging\windows\setup.iss
if ($LASTEXITCODE -ne 0) { throw "L'installateur n'a pas pu être créé" }

$zip = Join-Path $out "$name.zip"
Compress-Archive -Path $app -DestinationPath $zip -Force
foreach ($file in "$name-setup.exe", "$name.zip") {
  $hash = (Get-FileHash -Algorithm SHA256 (Join-Path $out $file)).Hash.ToLowerInvariant()
  [IO.File]::WriteAllText((Join-Path $root "$out\$file.sha256"), "$hash  $file`n")
}
Remove-Item $work -Recurse -Force
Get-ChildItem $out | ForEach-Object { Write-Host "$($_.Name)  $([math]::Round($_.Length / 1MB, 1)) Mo" }
