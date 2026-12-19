<#
.SYNOPSIS
Packages compiled release or debug DLLs into standard Windows .vst3 bundle directories under target\vst3\.
#>
param(
    [ValidateSet("release", "debug")]
    [string]$Profile = "release"
)

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path $PSScriptRoot -Parent
$binDir = Join-Path $repoRoot "target\$Profile"
$outRoot = Join-Path $repoRoot "target\vst3"

function Write-Bundle {
    param(
        [string]$DllName,
        [string]$BundleName,
        [string]$ModuleName,
        [string]$FactoryClassesJson
    )

    $srcDll = Join-Path $binDir $DllName
    if (-not (Test-Path $srcDll)) {
        throw "Built binary not found: $srcDll. Run 'cargo build --$Profile' first."
    }

    $bundleRoot = Join-Path $outRoot $BundleName
    $archDir = Join-Path $bundleRoot "Contents\x86_64-win"
    $resDir = Join-Path $bundleRoot "Contents\Resources"
    New-Item -ItemType Directory -Force -Path $archDir | Out-Null
    New-Item -ItemType Directory -Force -Path $resDir | Out-Null

    $targetVst3 = Join-Path $archDir $BundleName
    Copy-Item -Path $srcDll -Destination $targetVst3 -Force

    $desktopIni = @"
[.ShellClassInfo]
IconResource=$BundleName,0
"@
    Set-Content -Path (Join-Path $bundleRoot "desktop.ini") -Value $desktopIni -Encoding ASCII

    $moduleInfo = @"
{
  "Name": "$ModuleName",
  "Version": "1.0.0",
  "Factory Info": {
    "Vendor": "RynthV",
    "URL": "https://github.com/rynthv",
    "E-Mail": "support@rynthv.local",
    "Flags": {
      "Unicode": true,
      "Classes Discardable": false,
      "Component Non Discardable": false
    }
  },
  "Classes": $FactoryClassesJson
}
"@
    Set-Content -Path (Join-Path $resDir "moduleinfo.json") -Value $moduleInfo -Encoding UTF8
    Write-Host "Packaged $targetVst3"
}

$pluginClasses = @'
[
    {
      "CID": "52594E54485650318F1A4B2C90010001",
      "Category": "Audio Module Class",
      "Name": "RynthVX Plugin",
      "Vendor": "RynthV",
      "Version": "1.0.0",
      "SDKVersion": "VST 3.7.9",
      "Sub Categories": ["Instrument", "Synth"]
    },
    {
      "CID": "52594E54485643318F1A4B2C90010002",
      "Category": "Component Controller Class",
      "Name": "RynthVX Plugin Controller",
      "Vendor": "RynthV",
      "Version": "1.0.0",
      "SDKVersion": "VST 3.7.9"
    },
    {
      "CID": "52594E5448564D318F1A4B2C90010003",
      "Category": "Plugin Compatibility Class",
      "Name": "RynthVX Plugin Compatibility",
      "Vendor": "RynthV",
      "Version": "1.0.0",
      "SDKVersion": "VST 3.7.9"
    }
  ]
'@

$araClasses = @'
[
    {
      "CID": "52594E54485641319E2B5C3DA0010001",
      "Category": "Audio Module Class",
      "Name": "RynthVX ARA",
      "Vendor": "RynthV",
      "Version": "1.0.0",
      "SDKVersion": "VST 3.7.9",
      "Sub Categories": ["Fx", "Tools"]
    },
    {
      "CID": "52594E54485641329E2B5C3DA0010002",
      "Category": "Component Controller Class",
      "Name": "RynthVX ARA Controller",
      "Vendor": "RynthV",
      "Version": "1.0.0",
      "SDKVersion": "VST 3.7.9"
    },
    {
      "CID": "52594E54485641339E2B5C3DA0010003",
      "Category": "ARA Main Factory Class",
      "Name": "RynthVX ARA Main Factory",
      "Vendor": "RynthV",
      "Version": "1.0.0",
      "SDKVersion": "VST 3.7.9"
    },
    {
      "CID": "52594E54485641349E2B5C3DA0010004",
      "Category": "Plugin Compatibility Class",
      "Name": "RynthVX ARA Compatibility",
      "Vendor": "RynthV",
      "Version": "1.0.0",
      "SDKVersion": "VST 3.7.9"
    }
  ]
'@

Write-Bundle -DllName "rynthv_plugin_vst3.dll" -BundleName "RynthVX Plugin.vst3" -ModuleName "RynthVX Plugin" -FactoryClassesJson $pluginClasses
Write-Bundle -DllName "rynthv_ara_vst3.dll" -BundleName "RynthVX ARA.vst3" -ModuleName "RynthVX ARA" -FactoryClassesJson $araClasses
