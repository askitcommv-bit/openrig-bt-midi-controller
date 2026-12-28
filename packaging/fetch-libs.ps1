# Fetches the libraries and models the APK needs (`Libraries` in android\app.psd1) into
# .build\android-libs, each checked against its SHA-256. What's there already is kept.
#
#   powershell -ExecutionPolicy Bypass -File packaging\fetch-libs.ps1

$ErrorActionPreference = "Stop"
. (Join-Path $PSScriptRoot "android-libs.ps1")
$appDir = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$cfg = Import-PowerShellDataFile (Join-Path $appDir "android\app.psd1")
New-Item -ItemType Directory -Force $AndroidLibsDir | Out-Null
foreach ($lib in Get-AndroidLibs -AppDir $appDir -Lists $cfg.Libraries) {
    if (Test-AndroidLib $lib) { Write-Host "Have $($lib.File)"; continue }
    Write-Host "Fetching $($lib.File) from $($lib.Url)"
    $part = "$($lib.Path).part"
    Invoke-WebRequest -Uri $lib.Url -OutFile $part -UseBasicParsing
    $got = (Get-FileHash $part -Algorithm SHA256).Hash
    if ($got -ne $lib.Sha256) { Remove-Item $part; throw "$($lib.File): checksum $got, expected $($lib.Sha256)" }
    Move-Item -Force $part $lib.Path
}
