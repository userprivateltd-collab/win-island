$ErrorActionPreference = 'Stop'

$root = $PSScriptRoot
Push-Location $root
try {
    Write-Host 'Building win_island (release)...' -ForegroundColor Cyan
    cargo build --release --offline
    if ($LASTEXITCODE -ne 0) { throw "win_island build failed ($LASTEXITCODE)" }

    Copy-Item -Path (Join-Path $root 'Cargo.lock') -Destination (Join-Path $root 'installer\Cargo.lock') -Force

    Write-Host 'Building win_island_setup installer (release)...' -ForegroundColor Cyan
    Push-Location (Join-Path $root 'installer')
    try {
        cargo build --release --offline
        if ($LASTEXITCODE -ne 0) { throw "win_island_setup build failed ($LASTEXITCODE)" }
    } finally {
        Pop-Location
    }

    $srcSetup = Join-Path $root 'installer\target\release\win_island_setup.exe'
    $dstSetup = Join-Path $root 'win_island_setup.exe'
    Copy-Item -Path $srcSetup -Destination $dstSetup -Force

    $sizeMb = [math]::Round((Get-Item $dstSetup).Length / 1MB, 2)
    Write-Host "Created standalone setup executable: $dstSetup ($sizeMb MB)" -ForegroundColor Green
} finally {
    Pop-Location
}
