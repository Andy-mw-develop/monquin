# Compila MONQUIN en modo producción y genera el instalador en dist\.
# Uso (desde la carpeta del proyecto):
#   powershell -ExecutionPolicy Bypass -File installer\compilar.ps1
$ErrorActionPreference = 'Stop'
$raiz = Split-Path -Parent $PSScriptRoot
Set-Location $raiz
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"

# Versión tomada de Cargo.toml del workspace
$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
Write-Host "== MONQUIN $version ==" -ForegroundColor Cyan

Write-Host "1/3 Tests..." -ForegroundColor Cyan
cargo test -p monquin-core --quiet
if ($LASTEXITCODE -ne 0) { throw "Los tests fallaron" }
cargo test -p monquin-desktop --quiet
if ($LASTEXITCODE -ne 0) { throw "Los tests fallaron" }

Write-Host "2/3 Compilando monquin.exe (release)..." -ForegroundColor Cyan
cargo build -p monquin-desktop --release
if ($LASTEXITCODE -ne 0) { throw "La compilación falló" }

Write-Host "3/3 Generando instalador..." -ForegroundColor Cyan
$iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe") |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "No se encontró Inno Setup (winget install JRSoftware.InnoSetup)" }
& $iscc /Q "/DAppVersion=$version" "installer\monquin.iss"
if ($LASTEXITCODE -ne 0) { throw "Inno Setup falló" }

$setup = Get-Item "dist\MONQUIN-Setup-$version.exe"
Write-Host ("Listo: {0} ({1:N1} MB)" -f $setup.FullName, ($setup.Length / 1MB)) -ForegroundColor Green
