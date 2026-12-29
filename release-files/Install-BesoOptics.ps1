param(
    [string]$RunnerDir = "",
    [ValidateSet("", "1", "2", "3", "4")]
    [string]$Reticle = "",
    [switch]$NoClearGlass,
    [switch]$NoRealBrands,
    [switch]$Uninstall,
    [switch]$NonInteractive
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
$Presets = Join-Path $Root "presets"

Write-Host ""
Write-Host "  ==============================================" -ForegroundColor Cyan
Write-Host "    BesoOptics v2.2.0 - 3D Optic CLI Installer" -ForegroundColor White
Write-Host "  ==============================================" -ForegroundColor Cyan
Write-Host "  Tip: Run BesoOptics.exe for the full interactive studio (1:1 Holo/PNG/RGB/Scale)." -ForegroundColor DarkGray
Write-Host ""

if ([string]::IsNullOrWhiteSpace($RunnerDir)) {
    $candidates = @(
        (Join-Path $env:LOCALAPPDATA "VODKA"),
        (Join-Path $env:LOCALAPPDATA "Programs\VODKA"),
        "D:\Games\Tequila",
        "C:\Games\Tequila",
        (Join-Path $env:LOCALAPPDATA "Tequila"),
        (Join-Path $env:LOCALAPPDATA "Victory"),
        (Join-Path $env:LOCALAPPDATA "larp"),
        (Join-Path $env:LOCALAPPDATA "darner")
    )
    foreach ($c in $candidates) {
        if ((Test-Path (Join-Path $c "mods")) -or (Test-Path (Join-Path $c "plugins"))) {
            $RunnerDir = $c
            break
        }
    }
}

if ([string]::IsNullOrWhiteSpace($RunnerDir) -or -not (Test-Path $RunnerDir)) {
    if ($NonInteractive) {
        Write-Host "[Error] Runner directory not found. Pass -RunnerDir <path>." -ForegroundColor Red
        exit 1
    }
    $RunnerDir = Read-Host "Enter your GTA VI runner folder (e.g. C:\Users\You\AppData\Local\VODKA)"
    $RunnerDir = $RunnerDir.Trim('"').Trim()
}

if (-not (Test-Path $RunnerDir)) {
    Write-Host "[Error] Folder not found: $RunnerDir" -ForegroundColor Red
    exit 1
}

$targetDir = Join-Path $RunnerDir "mods\textures\custom-optics"

if ($Uninstall) {
    if (Test-Path $targetDir) {
        Remove-Item $targetDir -Recurse -Force
        Write-Host "[OK] Uninstalled BesoOptics -> removed $targetDir" -ForegroundColor Green
    } else {
        Write-Host "[Info] BesoOptics is not currently installed at $targetDir." -ForegroundColor Yellow
    }
    exit 0
}

$reticleMap = @{
    "1" = @{ Dir = "01_Tactical_MilDot";  Label = "Tactical Mil-Dot (Illuminated Red 1-MOA Center Dot)" }
    "2" = @{ Dir = "02_ACOG_BDC_Chevron"; Label = "ACOG TA31 BDC Chevron (Illuminated Red Chevron + Drop Ladder)" }
    "3" = @{ Dir = "03_LPVO_Razor_Holo";  Label = "LPVO Razor Holo (Segmented CQB Ring + Emerald Center Dot)" }
    "4" = @{ Dir = "04_Clean_Precision";  Label = "Clean Precision (Ultra-Thin Unobstructed Sniper Crosshair)" }
}

if ([string]::IsNullOrWhiteSpace($Reticle)) {
    if ($NonInteractive) {
        $Reticle = "1"
    } else {
        Write-Host "  Target runner: $RunnerDir" -ForegroundColor Gray
        Write-Host ""
        Write-Host "  Choose your 3D Scope Reticle:" -ForegroundColor White
        Write-Host "    [1] Tactical Mil-Dot    - Tapered posts, mil-dots + red 1-MOA dot (Default)"
        Write-Host "    [2] ACOG BDC Chevron    - Open-top illuminated red chevron + 400/600m drop bars"
        Write-Host "    [3] LPVO Razor Holo     - Segmented CQB horseshoe ring + emerald center dot"
        Write-Host "    [4] Clean Precision     - Ultra-thin sniper crosshair, zero clutter"
        Write-Host "    [U] Uninstall           - Remove mod and restore vanilla optics"
        Write-Host ""
        $pick = (Read-Host "  Select [1-4, or U] (default 1)").Trim().ToUpperInvariant()
        if ($pick -eq "U") {
            if (Test-Path $targetDir) {
                Remove-Item $targetDir -Recurse -Force
                Write-Host "[OK] Uninstalled BesoOptics." -ForegroundColor Green
            } else {
                Write-Host "[Info] Nothing to uninstall." -ForegroundColor Yellow
            }
            exit 0
        }
        if (-not $reticleMap.ContainsKey($pick)) { $pick = "1" }
        $Reticle = $pick
    }
}

$installGlass = -not $NoClearGlass
$installBrands = -not $NoRealBrands

if (-not $NonInteractive -and -not $NoClearGlass -and -not $NoRealBrands) {
    $g = (Read-Host "  Install Crystal-Clear Scope Glass (removes vanilla lens dirt/frost)? [Y/n]").Trim().ToLowerInvariant()
    if ($g -eq "n" -or $g -eq "no") { $installGlass = $false }
    $b = (Read-Host "  Install Real-Brand 3D Optic Housings (EOTech Holo + Vortex Scope/Dot)? [Y/n]").Trim().ToLowerInvariant()
    if ($b -eq "n" -or $b -eq "no") { $installBrands = $false }
}

if (Test-Path $targetDir) {
    Remove-Item $targetDir -Recurse -Force
}
New-Item -ItemType Directory -Path $targetDir -Force | Out-Null

$chosen = $reticleMap[$Reticle]
$reticleSrc = Join-Path $Presets ("reticles\" + $chosen.Dir + "\scope_reticle_custom.dgtex")
if (-not (Test-Path $reticleSrc)) {
    Write-Host "[Error] Missing preset file: $reticleSrc" -ForegroundColor Red
    exit 1
}
Copy-Item $reticleSrc (Join-Path $targetDir "scope_reticle_custom.dgtex") -Force
Write-Host ""
Write-Host "[OK] Reticle: $($chosen.Label)" -ForegroundColor Green

if ($installGlass) {
    Copy-Item (Join-Path $Presets "optional_clear_glass\scope_glass_crystal_clear.dgtex") (Join-Path $targetDir "scope_glass_crystal_clear.dgtex") -Force
    Write-Host "[OK] Glass:   Crystal-Clear Scope Glass" -ForegroundColor Green
}

if ($installBrands) {
    Get-ChildItem (Join-Path $Presets "optional_real_brands") -Filter "*.dgtex" | ForEach-Object {
        Copy-Item $_.FullName (Join-Path $targetDir $_.Name) -Force
    }
    Write-Host "[OK] Brands:  Real-Brand 3D Optic Housings (EOTech Holo, Vortex Scope & Reflex)" -ForegroundColor Green
}

$hasTexLoader = (Test-Path (Join-Path $RunnerDir "plugins\vise-textures.asi")) -or
                (Test-Path (Join-Path $RunnerDir "plugins\texswap.asi")) -or
                (Test-Path (Join-Path $RunnerDir "mods\texswap.asi"))
if (-not $hasTexLoader) {
    Write-Host ""
    Write-Host "[Note] vise-textures.asi / texswap.asi was not found in $RunnerDir." -ForegroundColor Yellow
    Write-Host "       Install VISE: https://github.com/letilav0/VISE (includes vise-textures.asi) so GTA VI loads mods\textures\*.dgtex." -ForegroundColor Yellow
}

Write-Host ""
Write-Host "Installed to: $targetDir" -ForegroundColor Cyan
Write-Host "Restart GTA VI to see your new 3D optics in-game!" -ForegroundColor White
