# Optional local linker setup for x64 Rust MSVC hosts without Visual Studio.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$root = Split-Path -Parent $PSScriptRoot
$config = Join-Path $root '.cargo/config.toml'
$libs = Join-Path $root '.cargo/m0-libs'
$cache = Join-Path $root 'target'
$original = @'
[target.x86_64-pc-windows-msvc]
linker = "rust-lld.exe"
rustflags = ["-Lnative=.cargo/m0-libs"]
'@
# Cargo runs dependency build scripts and procedural macros outside the
# project directory. rust-lld must find the same imports from every crate.
$settings = $original.Replace('.cargo/m0-libs', $libs.Replace('\', '/'))
if ((Test-Path -LiteralPath $config) -and (Get-Content -LiteralPath $config -Raw).Trim() -notin @($original.Trim(), $settings.Trim())) {
    throw "Existing Cargo configuration at $config. Merge the linker settings manually."
}

function Install-LinkLibraries($FileName, $Url, $Digest, $Pattern) {
    $path = Join-Path $cache $FileName
    if (!(Test-Path -LiteralPath $path)) {
        Invoke-WebRequest -Uri $Url -OutFile $path -UseBasicParsing
    }
    if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $Digest) {
        throw "Unexpected SHA256 for $path. Check the download before retrying."
    }
    $archive = [IO.Compression.ZipFile]::OpenRead($path)
    try {
        foreach ($entry in $archive.Entries) {
            if ($entry.FullName -match $Pattern) {
                [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, (Join-Path $libs $entry.Name), $true)
            }
        }
    } finally {
        $archive.Dispose()
    }
}

New-Item -ItemType Directory -Path $cache, $libs -Force | Out-Null
$sdk = 'https://api.nuget.org/v3-flatcontainer/microsoft.windows.sdk.cpp.x64/10.0.26100.9457'
$runtime = 'https://download.visualstudio.microsoft.com/download/pr/67cf767c-5e71-47c2-a54a-cd5631e28942'
$runtimeHash = '9135b03c0df53c7a0aa9bef7230a1c2ff4263a0ee7baa7e419d034f484f6bb56'
Install-LinkLibraries 'sdk.nupkg' "$sdk/microsoft.windows.sdk.cpp.x64.10.0.26100.9457.nupkg" `
    '52bd17c63d3b6d268f385c358f34d0eb595b9c1deb3273855abd2ec5c095d132' `
    '^c/(um|ucrt)/x64/(kernel32|ntdll|userenv|ws2_32|dbghelp|synchronization|ucrt|libucrt|uuid|advapi32|user32)\.lib$'
Install-LinkLibraries 'runtime.vsix' "$runtime/$runtimeHash/Microsoft.VC.14.44.17.14.CRT.x64.Store.base.vsix" `
    $runtimeHash '^Contents/VC/Tools/MSVC/[^/]+/lib/x64/(msvcrt|vcruntime|oldnames)\.lib$'
$desktopHash = 'f01f701a7bcd9587a340898c851424f6a52bb913a70c185ff0d5bf0288c5831a'
Install-LinkLibraries 'runtime-desktop.vsix' "$runtime/$desktopHash/Microsoft.VC.14.44.17.14.CRT.x64.Desktop.base.vsix" `
    $desktopHash '^Contents/VC/Tools/MSVC/[^/]+/lib/x64/(libcmt|libvcruntime)\.lib$'
Set-Content -LiteralPath $config -Value $settings -Encoding ASCII
