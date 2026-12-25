# Build and verify a portable Windows x64 ZIP. Run in PowerShell on Windows.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$oldLib = $env:LIB
Push-Location -LiteralPath $root
try {
    $local = Join-Path $root '.cargo\m0-libs'
    if (Test-Path -LiteralPath $local) {
        # Host build scripts do not receive target-only rustflags.
        $env:LIB = $local + ';' + $oldLib
    }
    function Invoke-CheckedCargo {
        & cargo @args
        if ($LASTEXITCODE -ne 0) { throw "Cargo failed with exit code $LASTEXITCODE" }
    }
    Invoke-CheckedCargo fmt --check
    Invoke-CheckedCargo clippy --all-targets --locked --offline '--' -D warnings
    Invoke-CheckedCargo test --locked --offline
    Invoke-CheckedCargo build --release --locked --offline
    $platform = 'x86_64-pc-windows-msvc'
    Invoke-CheckedCargo build --release --locked --offline --target $platform --config "target.x86_64-pc-windows-msvc.rustflags=['-Ctarget-feature=+crt-static','-Cstrip=symbols']"
    $metadata = Invoke-CheckedCargo metadata --format-version 1 --locked --offline | ConvertFrom-Json
    $version = ($metadata.packages | Where-Object { $_.id -eq $metadata.resolve.root }).version
    if (!$version) { throw 'Missing version in Cargo metadata' }
    $name = "INV-Island-$version-windows-x64"
    $work = Join-Path $metadata.target_directory ("stage-" + [guid]::NewGuid())
    $stage = Join-Path $work $name
    $dist = Join-Path $root 'dist'
    $zip = Join-Path $dist "$name.zip"
    if (Test-Path -LiteralPath $zip) { throw "Existing release $zip. Keep it and choose a new release version." }
    New-Item -Path $stage -ItemType Directory | Out-Null
    if (!(Test-Path -LiteralPath $dist)) { New-Item -Path $dist -ItemType Directory | Out-Null }
    $binary = Join-Path $metadata.target_directory "$platform\release\inv-island.exe"
    $bytes = [IO.File]::ReadAllBytes($binary)
    $pe = [BitConverter]::ToInt32($bytes, 60)
    if ([BitConverter]::ToUInt16($bytes, $pe+4) -ne 0x8664) { throw 'Expected an AMD64 binary' }
    if ([Text.Encoding]::ASCII.GetString($bytes) -match '(VCRUNTIME140(_1)?|MSVCP140)\.dll') {
        throw 'Portable build still refers to a dynamic Visual C++ runtime'
    }
    Copy-Item -LiteralPath $binary -Destination $stage
    Copy-Item -LiteralPath 'implementation\PORTABLE.md' -Destination (Join-Path $stage 'README.txt')
    foreach ($preset in 'Obsidian','Monochrome') {
        $destination = Join-Path $stage "skins\$preset"
        New-Item -Path $destination -ItemType Directory | Out-Null
        Copy-Item -LiteralPath "skins\$preset\skin.toml" -Destination $destination
    }
    $notices = foreach ($package in $metadata.packages | Sort-Object name,version) {
        if (!$package.source) { continue }
        $directory = Split-Path -Parent $package.manifest_path
        "===== $($package.name) $($package.version) ====="
        foreach ($license in 'LICENSE-MIT','LICENSE-UNICODE') {
            $path = Join-Path $directory $license
            if (Test-Path -LiteralPath $path) { Get-Content -LiteralPath $path -Raw -Encoding UTF8 }
            elseif ($license -eq 'LICENSE-MIT') { throw "Review license for $($package.name)" }
        }
    }
    Set-Content -LiteralPath (Join-Path $stage 'THIRD-PARTY.txt') -Value $notices -Encoding UTF8
    $hashes = Get-ChildItem -LiteralPath $stage -File -Recurse | Sort-Object FullName | ForEach-Object {
        $relative = $_.FullName.Substring($stage.Length + 1).Replace('\','/')
        (Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant() + "  $relative"
    }
    Set-Content -LiteralPath (Join-Path $stage 'SHA256SUMS.txt') -Value $hashes -Encoding ASCII
    $archive = Join-Path $work "$name.zip"
    Compress-Archive -LiteralPath $stage -DestinationPath $archive -CompressionLevel Optimal
    $extract = Join-Path $work 'extracted'
    Expand-Archive -LiteralPath $archive -DestinationPath $extract
    foreach ($line in $hashes) {
        $hash,$relative = $line -split '  ',2
        if ((Get-FileHash -LiteralPath (Join-Path $extract "$name\$relative")).Hash -ne $hash) {
            throw "Round trip failed for $relative"
        }
    }
    [IO.File]::Copy($archive,$zip,$false)
    $digest = (Get-FileHash -LiteralPath $zip).Hash.ToLowerInvariant()
    Set-Content -LiteralPath "$zip.sha256" -Value "$digest  $name.zip" -Encoding ASCII
    Write-Output "Verified $zip"
    Write-Output "ZIP SHA256 $digest"
    Write-Output "Extracted under $extract"
} finally {
    $env:LIB = $oldLib
    Pop-Location
}
