# Builds OpenRig BT Midi's Android APK without Gradle: a NativeActivity (Rust, eframe) plus
# small Java helpers, assembled with the Android SDK's own tools.
#
#   powershell -ExecutionPolicy Bypass -File packaging\build-apk.ps1 [-Release] [-Install] [-Device <serial>]
#
# Steps: cargo-ndk (release, path remapping, 16 KB pages, stripped) -> javac --release 11 -> d8 ->
# aapt2 compile/link -> add classes.dex and uncompressed native libs with fixed timestamps ->
# zipalign -P 16 -> apksigner -> strings scan of .so and .dex for local paths ->
# dist\OpenRig-BT-MIDI-Controller-v<ver>.apk + .sha256 + builds.tsv.
#
# Signing: release key from OPENRIG_ANDROID_KEYSTORE / OPENRIG_ANDROID_KEYSTORE_PASS /
# OPENRIG_ANDROID_KEY_ALIAS / OPENRIG_ANDROID_KEY_PASS, else from git-ignored
# packaging\keystore.properties (copy packaging\keystore.properties.example). Passwords reach
# apksigner through environment variables, never command-line arguments. Without a release key,
# development builds use the SDK debug keystore; -Release refuses a debug key.

param(
    [switch]$Release,
    [switch]$Install,
    [string]$Device = "",
    # Skip Rust compile and reuse the last .so libraries (Java / resource-only changes).
    [switch]$JavaOnly
)

$ErrorActionPreference = "Stop"
$here = $PSScriptRoot
$root = (Resolve-Path (Join-Path $here "..")).Path
. (Join-Path $here "android-libs.ps1")
$cfgPath = Join-Path $root "android\app.psd1"
if (-not (Test-Path $cfgPath)) { throw "Missing $cfgPath" }
$cfg = Import-PowerShellDataFile $cfgPath
foreach ($k in @("Name", "DistName", "Package", "Crate", "LibName", "MinSdk", "TargetSdk")) {
    if (-not $cfg.ContainsKey($k)) { throw "android\app.psd1 lacks $k" }
}
function RepoPath([string]$rel) { (Resolve-Path (Join-Path $root $rel)).Path }
$onWindows = ($PSVersionTable.PSVersion.Major -lt 6) -or $IsWindows
$exe = if ($onWindows) { ".exe" } else { "" }
$bat = if ($onWindows) { ".bat" } else { "" }
$abis = if ($cfg.Abis) { @($cfg.Abis) } else { @("arm64-v8a") }

# --- Release path hygiene -----------------------------------------------------------------------
function Get-LocalPathPrefixes([string]$Workspace) {
    $userHome = [Environment]::GetFolderPath("UserProfile")
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $userHome ".cargo" }
    $rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $userHome ".rustup" }
    [ordered]@{
        $userHome   = "~"
        $cargoHome  = "cargo"
        $rustupHome = "rustup"
        (Resolve-Path $Workspace).Path.TrimEnd('\', '/') = "btmidi"
    }
}

function Set-ReleasePathRemap([string]$Workspace) {
    if ($env:RUSTFLAGS) { throw "RUSTFLAGS is set; build-apk.ps1 sets CARGO_ENCODED_RUSTFLAGS and would ignore it" }
    $flags = foreach ($p in (Get-LocalPathPrefixes $Workspace).GetEnumerator()) {
        "--remap-path-prefix=$($p.Key)=$($p.Value)"
    }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1F
}

function Assert-NoLocalPaths([string]$Binary, [string]$Workspace) {
    $text = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($Binary))
    $needles = @((Get-LocalPathPrefixes $Workspace).Keys) + @([Environment]::UserName)
    $needles = $needles | Where-Object { $_ -and $_.Length -ge 4 } |
        ForEach-Object { $_; $_.Replace('\', '/') } | Select-Object -Unique
    $hits = foreach ($n in $needles) {
        $i = $text.IndexOf($n, [StringComparison]::OrdinalIgnoreCase)
        if ($i -ge 0) {
            "  '$n' e.g. ...$($text.Substring([Math]::Max(0, $i - 20), [Math]::Min(100, $text.Length - [Math]::Max(0, $i - 20))) -replace '[^\x20-\x7e]', '.')..."
        }
    }
    if ($hits) { throw "Refusing to package ${Binary}: it contains local paths:`n$($hits -join "`n")" }
    Write-Host "No local paths in $(Split-Path -Leaf $Binary)"
}

# --- Android SDK / NDK discovery ----------------------------------------------------------------
function Find-Sdk {
    foreach ($c in @($env:ANDROID_HOME, $env:ANDROID_SDK_ROOT, (Join-Path ([Environment]::GetFolderPath("LocalApplicationData")) "Android\Sdk"), (Join-Path $HOME "Android/Sdk"), (Join-Path $HOME "Library/Android/sdk"))) {
        if ($c -and (Test-Path (Join-Path $c "platforms"))) { return (Resolve-Path $c).Path }
    }
    throw "Android SDK not found: set ANDROID_HOME"
}
function Newest([string]$dir, [string]$filter = "*") {
    Get-ChildItem $dir -Directory -Filter $filter | Where-Object { $_.Name -match '^\d+(\.\d+)*$' -or $_.Name -match '^android-\d+$' } |
        Sort-Object { [version](($_.Name -replace '^android-', '') + $(if ($_.Name -match '^android-') { '.0' } else { '' })) } |
        Select-Object -Last 1
}
$sdk = Find-Sdk
$buildTools = (Newest (Join-Path $sdk "build-tools")).FullName
$platform = Join-Path $sdk "platforms\android-$($cfg.TargetSdk)"
if (-not (Test-Path $platform)) { $platform = (Newest (Join-Path $sdk "platforms") "android-*").FullName }
$androidJar = Join-Path $platform "android.jar"
if (-not $env:ANDROID_NDK_HOME) {
    $ndk = Get-ChildItem (Join-Path $sdk "ndk") -Directory | Where-Object { $_.Name -match '^(\d+)\.' -and [int]$Matches[1] -ge 26 } |
        Sort-Object { [version]$_.Name } | Select-Object -Last 1
    if (-not $ndk) { throw "No NDK r26+ under $sdk\ndk: install one or set ANDROID_NDK_HOME" }
    $env:ANDROID_NDK_HOME = $ndk.FullName
}
$aapt2 = Join-Path $buildTools "aapt2$exe"
$d8 = Join-Path $buildTools "d8$bat"
$zipalign = Join-Path $buildTools "zipalign$exe"
$apksigner = Join-Path $buildTools "apksigner$bat"
foreach ($t in @($aapt2, $d8, $zipalign, $apksigner, $androidJar)) { if (-not (Test-Path $t)) { throw "Missing $t" } }
Write-Host "SDK $sdk | build-tools $(Split-Path -Leaf $buildTools) | $(Split-Path -Leaf $platform) | NDK $(Split-Path -Leaf $env:ANDROID_NDK_HOME)"

# --- Signing key --------------------------------------------------------------------------------
function Read-Properties([string]$path) {
    $p = @{}
    foreach ($line in Get-Content $path) {
        if ($line -match '^\s*([^#=\s][^=]*?)\s*=\s*(.*)$') { $p[$Matches[1]] = $Matches[2] }
    }
    $p
}
$key = $null
if ($env:OPENRIG_ANDROID_KEYSTORE) {
    $key = @{ Store = $env:OPENRIG_ANDROID_KEYSTORE; StorePass = $env:OPENRIG_ANDROID_KEYSTORE_PASS; Alias = $env:OPENRIG_ANDROID_KEY_ALIAS
        KeyPass = $(if ($env:OPENRIG_ANDROID_KEY_PASS) { $env:OPENRIG_ANDROID_KEY_PASS } else { $env:OPENRIG_ANDROID_KEYSTORE_PASS }); From = "environment" }
} else {
    $propsPath = Join-Path $here "keystore.properties"
    if (Test-Path $propsPath) {
        $p = Read-Properties $propsPath
        $store = $p["storeFile"]
        if ($store -and -not [IO.Path]::IsPathRooted($store)) { $store = Join-Path $here $store }
        $key = @{ Store = $store; StorePass = $p["storePassword"]; Alias = $p["keyAlias"]
            KeyPass = $(if ($p["keyPassword"]) { $p["keyPassword"] } else { $p["storePassword"] }); From = "keystore.properties" }
    }
}
if ($key) {
    foreach ($f in @("Store", "StorePass", "Alias")) { if (-not $key[$f]) { throw "Release key from $($key.From) lacks $f" } }
    if (-not (Test-Path $key.Store)) { throw "Release keystore not found (from $($key.From))" }
    Write-Host "Signing with the release key (alias $($key.Alias), from $($key.From))"
} elseif ($Release) {
    throw "-Release requires a release key: set OPENRIG_ANDROID_KEYSTORE* or create packaging\keystore.properties (see packaging\keystore.properties.example)."
} else {
    $debugKs = Join-Path $HOME ".android/debug.keystore"
    if (-not (Test-Path $debugKs)) {
        New-Item -ItemType Directory -Force (Split-Path $debugKs) | Out-Null
        & keytool -genkeypair -keystore $debugKs -storepass android -keypass android -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US"
        if ($LASTEXITCODE -ne 0) { throw "keytool failed" }
    }
    $key = @{ Store = $debugKs; StorePass = "android"; KeyPass = "android"; Alias = "androiddebugkey"; From = "debug" }
    Write-Host "No release key: signing with SDK debug key (development build, installable via adb)"
}

# --- Version ------------------------------------------------------------------------------------
$cargoToml = Join-Path $root "Cargo.toml"
$version = (Select-String -Path $cargoToml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches.Groups[1].Value
if (-not $version) { throw "No version in $cargoToml" }
$dist = Join-Path $root "dist"
New-Item -ItemType Directory -Force $dist | Out-Null
$ledger = Join-Path $dist "builds.tsv"
$build = 0
if ($version -notmatch '^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$') { throw "Version $version is not MAJOR.MINOR.PATCH[-prerelease]" }
$major, $minor, $patch, $prerelease = [int]$Matches[1], [int]$Matches[2], [int]$Matches[3], $Matches[4]
if ($minor -gt 99 -or $patch -gt 99) { throw "versionCode supports MINOR/PATCH <= 99 ($version)" }
$baseCode = $major * 10000000 + $minor * 100000 + $patch * 1000
if ($prerelease) {
    if ($prerelease -match '^t(\d+)$' -and [int]$Matches[1] -lt 100) {
        $versionCode = $baseCode - 1000 + ([int]$Matches[1] * 10)
    } else {
        $versionCode = $baseCode - 1
    }
} else {
    $versionCode = $baseCode
}
$versionName = $version
$out = Join-Path $dist "$($cfg.DistName)-v$versionName.apk"
if (Test-Path $out) { throw "Refusing to overwrite existing $out (bump version in $cargoToml first)" }

$commit = ""
try { $commit = (git -C $root rev-parse --short=10 HEAD 2>$null) } catch { }
if ($LASTEXITCODE -eq 0 -and $commit) {
    $dirty = git -C $root status --porcelain 2>$null
    if ($dirty) { $commit += "-dirty" }
} else { $commit = "unknown" }
$global:LASTEXITCODE = 0
Write-Host "Building $($cfg.Name) $versionName (versionCode $versionCode, commit $commit)"

# --- Native library -----------------------------------------------------------------------------
$stage = Join-Path $root "target\android-stage\$($cfg.Crate)"
$libDir = Join-Path $stage "lib"
if ($JavaOnly) {
    if (-not (Test-Path $libDir)) { throw "-JavaOnly requires an earlier full build" }
    Get-ChildItem $stage -Exclude "lib" | Remove-Item -Recurse -Force
} else {
    if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
    New-Item -ItemType Directory -Force $stage | Out-Null
    Set-ReleasePathRemap -Workspace $root
    $pageFlag = "-Clink-arg=-Wl,-z,max-page-size=16384"
    $env:CARGO_ENCODED_RUSTFLAGS = if ($env:CARGO_ENCODED_RUSTFLAGS) { $env:CARGO_ENCODED_RUSTFLAGS + [char]0x1F + $pageFlag } else { $pageFlag }
    $env:CARGO_PROFILE_RELEASE_STRIP = "symbols"
    $env:OPENRIG_ANDROID_VERSION = $versionName
    $env:OPENRIG_ANDROID_BUILD = "$build"
    $env:OPENRIG_ANDROID_COMMIT = $commit
    Push-Location $root
    try {
        $targets = foreach ($a in $abis) { @("-t", $a) }
        cargo ndk @targets --platform $cfg.MinSdk -o $libDir build --release --locked --lib
        if ($LASTEXITCODE -ne 0) { throw "cargo ndk build failed" }
    } finally {
        Pop-Location
        Remove-Item Env:CARGO_PROFILE_RELEASE_STRIP, Env:OPENRIG_ANDROID_VERSION, Env:OPENRIG_ANDROID_BUILD, Env:OPENRIG_ANDROID_COMMIT, Env:CARGO_ENCODED_RUSTFLAGS -ErrorAction SilentlyContinue
    }
}
$libs = @()
foreach ($a in $abis) {
    $so = Join-Path $libDir "$a\lib$($cfg.LibName).so"
    if (-not (Test-Path $so)) { throw "Expected $so" }
    Assert-NoLocalPaths -Binary $so -Workspace $root
    $libs += , @($so, "lib/$a/lib$($cfg.LibName).so")
}
$assets = @()
foreach ($e in Expand-AndroidLibs -Libs (Get-AndroidLibs -AppDir $root -Lists $cfg.Libraries) -Abis $abis -Stage (Join-Path $stage "other")) {
    if ($e[1] -like "lib/*") { $libs += , $e } else { $assets += , $e }
}

# --- Java ---------------------------------------------------------------------------------------
$javaDirs = @($cfg.Java | ForEach-Object { RepoPath $_ })
$javaSrc = @($javaDirs | ForEach-Object { Get-ChildItem $_ -Recurse -Filter *.java } | ForEach-Object { $_.FullName })
$entries = @()
if ($javaSrc.Count -gt 0) {
    $classes = Join-Path $stage "classes"
    New-Item -ItemType Directory -Force $classes | Out-Null
    & javac --release 11 -encoding UTF-8 '-implicit:none' -nowarn -classpath $androidJar -d $classes @javaSrc
    if ($LASTEXITCODE -ne 0) { throw "javac failed" }
    $classFiles = @(Get-ChildItem $classes -Recurse -Filter *.class | ForEach-Object { $_.FullName })
    & $d8 --release --min-api $cfg.MinSdk --lib $androidJar --output $stage @classFiles
    if ($LASTEXITCODE -ne 0) { throw "d8 failed" }
    $dex = Join-Path $stage "classes.dex"
    Assert-NoLocalPaths -Binary $dex -Workspace $root
    $entries += , @($dex, "classes.dex")
}

# --- APK assembly, 16 KB alignment & signing ----------------------------------------------------
$resZip = Join-Path $stage "res.zip"
$res = RepoPath $cfg.Res
& $aapt2 compile --dir $res -o $resZip
if ($LASTEXITCODE -ne 0) { throw "aapt2 compile failed" }
$manifest = RepoPath $cfg.Manifest
$unsigned = Join-Path $stage "unsigned.apk"
& $aapt2 link -o $unsigned -I $androidJar --manifest $manifest `
    --min-sdk-version $cfg.MinSdk --target-sdk-version $cfg.TargetSdk --version-code $versionCode --version-name $versionName `
    --auto-add-overlay $resZip
if ($LASTEXITCODE -ne 0) { throw "aapt2 link failed" }

$jar = Join-Path (Split-Path -Parent (Get-Command javac).Source) "jar$exe"
$pack = Join-Path $stage "pack"
if (Test-Path $pack) { Remove-Item -Recurse -Force $pack }
foreach ($e in ($entries + $assets + $libs)) {
    $dst = Join-Path $pack ($e[1] -replace '/', [IO.Path]::DirectorySeparatorChar)
    New-Item -ItemType Directory -Force (Split-Path -Parent $dst) | Out-Null
    Copy-Item $e[0] $dst
}
$date = @()
if ((& $jar --help 2>&1 | Out-String) -match '--date') { $date = @("--date=2000-01-01T00:00:02Z") }
& $jar --update --no-manifest @date --file $unsigned -C $pack "classes.dex"
if ($LASTEXITCODE -ne 0) { throw "jar (classes.dex) failed" }
& $jar --update --no-manifest --no-compress @date --file $unsigned -C $pack "lib"
if ($LASTEXITCODE -ne 0) { throw "jar (lib) failed" }
if ($assets.Count -gt 0) {
    & $jar --update --no-manifest @date --file $unsigned -C $pack "assets"
    if ($LASTEXITCODE -ne 0) { throw "jar (assets) failed" }
}

$aligned = Join-Path $stage "aligned.apk"
& $zipalign -f -P 16 4 $unsigned $aligned
if ($LASTEXITCODE -ne 0) { throw "zipalign failed" }

$signed = Join-Path $stage "signed.apk"
$env:OPENRIG_APKSIGNER_KS_PASS = $key.StorePass
$env:OPENRIG_APKSIGNER_KEY_PASS = $key.KeyPass
try {
    & $apksigner sign --ks $key.Store --ks-pass env:OPENRIG_APKSIGNER_KS_PASS --key-pass env:OPENRIG_APKSIGNER_KEY_PASS --ks-key-alias $key.Alias --out $signed $aligned
    if ($LASTEXITCODE -ne 0) { throw "apksigner failed" }
} finally {
    Remove-Item Env:OPENRIG_APKSIGNER_KS_PASS, Env:OPENRIG_APKSIGNER_KEY_PASS -ErrorAction SilentlyContinue
}
& $apksigner verify $signed
if ($LASTEXITCODE -ne 0) { throw "apksigner verify failed" }

Copy-Item $signed $out
$hash = (Get-FileHash -Path $out -Algorithm SHA256).Hash.ToLower()
Set-Content -Path "$out.sha256" -Value "$hash  $(Split-Path -Leaf $out)" -Encoding Ascii
Add-Content -Path $ledger -Value ("{0}`t{1}`t{2}`t{3}`t{4}`t{5}" -f $build, $versionName, (Split-Path -Leaf $out), $commit, $key.From, (Get-Date -Format "yyyy-MM-dd HH:mm")) -Encoding Ascii
$mb = [Math]::Round((Get-Item $out).Length / 1MB, 1)
Write-Host "Built $out ($mb MB, signed: $($key.From))"
Write-Host "SHA256 $hash"

if ($Install) {
    $adb = Join-Path $sdk "platform-tools\adb$exe"
    $adbArgs = @()
    if ($Device) { $adbArgs += @("-s", $Device) }
    & $adb @adbArgs install -r $out
    if ($LASTEXITCODE -ne 0) { throw "adb install failed (a build signed with another key needs the old one uninstalled first)" }
    if ($cfg.LaunchActivity) {
        & $adb @adbArgs shell am start -n "$($cfg.Package)/$($cfg.LaunchActivity)" | Out-Null
        Write-Host "Installed and started on the device"
    }
}
