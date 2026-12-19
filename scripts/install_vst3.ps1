<#
.SYNOPSIS
Installs the built RynthVX VST3 and ARA2 bundles into C:\Program Files\Common Files\VST3.
Run from an elevated (Administrator) PowerShell prompt after building release VST3 bundles.
#>
param(
    [string]$SourceDir = (Join-Path (Split-Path $PSScriptRoot -Parent) "target\vst3"),
    [string]$DestDir = "$env:CommonProgramFiles\VST3"
)

$ErrorActionPreference = "Stop"

$bundles = @("RynthVX Plugin.vst3", "RynthVX ARA.vst3")
foreach ($bundle in $bundles) {
    $src = Join-Path $SourceDir $bundle
    if (-not (Test-Path $src)) {
        throw "Missing built VST3 bundle: $src. Build release workspace and stage target\vst3 first."
    }
    $dst = Join-Path $DestDir $bundle
    if (Test-Path $dst) {
        Remove-Item -Path $dst -Recurse -Force
    }
    Copy-Item -Path $src -Destination $dst -Recurse -Force
    Write-Host "Installed $bundle -> $dst"
}
