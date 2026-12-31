# Build the portable CLI without Python. The SDK continues to use the same waterframe binary.
[CmdletBinding()]
param([switch]$Offline, [switch]$Install)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$target = Join-Path $root 'build/native'
$manifest = Join-Path $root 'src/tuligo/engine/runtime/Cargo.toml'
$dist = Join-Path $root 'dist/native'
$buildArgs = @('build', '--manifest-path', $manifest, '--target-dir', $target,
               '--bin', 'waterframe', '--locked', '--release')
if ($Offline) { $buildArgs += '--offline' }
& cargo @buildArgs
if ($LASTEXITCODE -ne 0) { throw "Waterframe build failed ($LASTEXITCODE)" }

$exe = if ($env:OS -eq 'Windows_NT') { '.exe' } else { '' }
$source = Join-Path $target "release/waterframe$exe"
$name = "tuligo-native$exe"
New-Item -Path $dist -ItemType Directory -Force | Out-Null
Copy-Item -LiteralPath $source -Destination (Join-Path $dist $name)
foreach ($file in @('LICENSE', 'NOTICE', 'THIRD_PARTY.md', 'docs/guides/agent.md', 'docs/guides/oidn-standalone.md')) {
    Copy-Item -LiteralPath (Join-Path $root $file) -Destination $dist
}
$manuals = Get-ChildItem -LiteralPath (Join-Path $root 'docs/guides') -Filter 'native*.md' -File
foreach ($manualFile in $manuals) {
    Copy-Item -LiteralPath $manualFile.FullName -Destination $dist
}
$guide = Get-Content -LiteralPath (Join-Path $root 'src/tuligo/engine/runtime/src/native/guide.json') -Raw -Encoding UTF8 | ConvertFrom-Json
foreach ($task in $guide.PSObject.Properties) {
    $manual = $task.Value.docs
    if ($manual -and $manual -notin $manuals.Name) {
        throw "Missing guide for $($task.Name) in native package: $manual"
    }
}
& (Join-Path $dist $name) doctor --json
if ($LASTEXITCODE -ne 0) { throw 'Native command smoke test failed' }
if ($Install) {
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
    $bin = Join-Path $cargoHome 'bin'
    New-Item -Path $bin -ItemType Directory -Force | Out-Null
    $installed = Join-Path $bin $name
    Copy-Item -LiteralPath $source -Destination $installed
    Write-Host "Installed $installed"
}
