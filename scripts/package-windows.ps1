# Empaqueta inexotty-<versión>-windows-x64.zip con su .sha256 y, si hay Inno Setup (iscc), el instalador.
# Requiere Zig 0.15.2 en el PATH.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(\d+\.\d+)\.\d+"$' | Select-Object -First 1).Matches.Groups[1].Value
if (-not $version) { throw 'no se encontró la versión' }
cargo build --release --locked -p tty-app
if ($LASTEXITCODE) { throw 'falló cargo build' }
$out = 'target\dist'; $name = "inexotty-$version-windows-x64"; $stage = "$out\$name"
Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item target\release\inexotty.exe, packaging\shell-integration.ps1, THIRD_PARTY.md, LICENSE $stage
Compress-Archive -Path $stage -DestinationPath "$out\$name.zip" -Force
$hash = (Get-FileHash "$out\$name.zip" -Algorithm SHA256).Hash.ToLower()
"$hash  $name.zip" | Set-Content -Encoding ascii "$out\$name.zip.sha256"
if (Get-Command iscc -ErrorAction SilentlyContinue) {
  iscc "/DAppVersion=$version" packaging\windows\inexotty.iss
  $setup = "iNexoTTY-$version-windows-x64-setup.exe"
  "$((Get-FileHash "$out\$setup" -Algorithm SHA256).Hash.ToLower())  $setup" | Set-Content -Encoding ascii "$out\$setup.sha256"
}
Write-Host "listo: $out\$name.zip"
