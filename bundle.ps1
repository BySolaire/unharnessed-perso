# Compile l'app et prépare le ZIP pour Windows dans dist\<version>\.
# Il faut Rust, les outils C++ de Visual Studio et le SDK Windows.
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
cargo build --locked --release --target $target
if ($LASTEXITCODE -ne 0) { throw 'La compilation a échoué' }

$name = "Unharnessed-Perso-$version-windows-x64"
$out = Join-Path 'dist' $version
$work = Join-Path $out '.pack'
$app = Join-Path $work 'Unharnessed Perso'
if (Test-Path $work) { Remove-Item $work -Recurse -Force }
New-Item -ItemType Directory -Force -Path (Join-Path $app 'Licences') | Out-Null
Copy-Item "target\$target\release\atelier-perso.exe" (Join-Path $app 'Unharnessed Perso.exe')
Copy-Item LICENSE, LICENSE-GPUI, assets\LICENSE-*, assets\OFL.txt (Join-Path $app 'Licences')
$zip = Join-Path $out "$name.zip"
Compress-Archive -Path $app -DestinationPath $zip -Force
$hash = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLowerInvariant()
[IO.File]::WriteAllText((Join-Path (Get-Location) "$zip.sha256"), "$hash  $name.zip`n")
Remove-Item $work -Recurse -Force
Write-Host "$zip"
