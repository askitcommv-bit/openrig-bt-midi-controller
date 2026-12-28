# Other people's libraries and models in an APK: shared by build-apk.ps1 and fetch-libs.ps1.
# An app's app.psd1 names lists (`Libraries`), each a .psd1 with entries of File, Url, Sha256 and
# what to take out of the file: Native (jni/<abi>/<name>, as in an .aar) and Assets (by name).

$AndroidLibsDir = Join-Path (Resolve-Path (Join-Path $PSScriptRoot "..")).Path ".build\android-libs"

function Get-AndroidLibs([string]$AppDir, $Lists) {
    foreach ($list in @($Lists | Where-Object { $_ })) {
        $file = (Resolve-Path (Join-Path $AppDir $list)).Path
        # Import-PowerShellDataFile only reads a file that is one hashtable; these are lists.
        $ast = [System.Management.Automation.Language.Parser]::ParseFile($file, [ref]$null, [ref]$null)
        foreach ($lib in $ast.EndBlock.Statements[0].PipelineElements[0].Expression.SafeGetValue()) {
            $lib.Path = Join-Path $AndroidLibsDir $lib.File
            $lib
        }
    }
}

function Test-AndroidLib($Lib) {
    (Test-Path $Lib.Path) -and ((Get-FileHash $Lib.Path -Algorithm SHA256).Hash -eq $Lib.Sha256)
}

# Takes what the APK needs out of the libraries, into $Stage. Returns pairs: file, path in the APK.
function Expand-AndroidLibs($Libs, [string[]]$Abis, [string]$Stage) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    foreach ($lib in $Libs) {
        if (-not (Test-AndroidLib $lib)) { throw "$($lib.File) is missing or not the expected one: run fetch-libs.ps1" }
        $take = @()
        foreach ($n in @($lib.Native | Where-Object { $_ })) { foreach ($abi in $Abis) { $take += , @("jni/$abi/$n", "lib/$abi/$n") } }
        foreach ($n in @($lib.Assets | Where-Object { $_ })) { $take += , @($n, "assets/$n") }
        $zip = [IO.Compression.ZipFile]::OpenRead($lib.Path)
        try {
            foreach ($t in $take) {
                $entry = $zip.GetEntry($t[0])
                if (-not $entry) { throw "$($lib.File) has no $($t[0])" }
                $to = Join-Path $Stage $t[1]
                New-Item -ItemType Directory -Force (Split-Path -Parent $to) | Out-Null
                [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $to, $true)
                , @($to, $t[1])
            }
        } finally { $zip.Dispose() }
    }
}
