[CmdletBinding()]
param(
    [string] $OutputDirectory = (Join-Path $PSScriptRoot '..\Assets\WorldBuilding\Editor\UV')
)

$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT' -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64') {
    throw 'This build targets Windows x64 MSVC.'
}
$destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
$target = 'x86_64-pc-windows-msvc'
Push-Location -LiteralPath $PSScriptRoot
try {
    $metadata = cargo metadata --locked --format-version 1 --filter-platform $target | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cargo metadata failed.' }
    cargo clippy --locked -p uv-tools --target $target --all-targets -- -D warnings
    if ($LASTEXITCODE) { throw 'Clippy failed.' }
    cargo test --locked -p uv-tools --release --target $target
    if ($LASTEXITCODE) { throw 'Release tests failed.' }
    cargo build --locked -p uv-tools --release --target $target
    if ($LASTEXITCODE) { throw 'Release build failed.' }

    $release = Join-Path $metadata.target_directory "$target\release"
    $licenses = @('uv_tools.dll third-party notices', 'The following dependencies are used under the MIT license.')
    # This helper distributes only the DLL. The separate CLI has its own dependencies.
    $native = cargo tree --locked --target $target -p uv-tools --prefix none --no-dedupe
    if ($LASTEXITCODE) { throw 'Cargo dependency listing failed.' }
    foreach ($crate in ($metadata.packages | Sort-Object name)) {
        if ($native -notcontains "$($crate.name) v$($crate.version)") { continue }
        if (!$crate.source) { continue }
        if ($crate.license -ne 'MIT OR Apache-2.0') { throw "Review license of $($crate.name)." }
        $license = Join-Path (Split-Path $crate.manifest_path) 'LICENSE-MIT'
        $licenses += @('', "$($crate.name) $($crate.version)", (Get-Content -LiteralPath $license -Raw -Encoding UTF8).Trim())
    }
    $notices = Join-Path $release 'uv_tools.NOTICES.txt'
    $newline = [string][char]10
    $body = (($licenses -join $newline).Replace([string][char]13, '') + $newline)
    [IO.File]::WriteAllText($notices, $body, [Text.UTF8Encoding]::new($false))
    [void][IO.Directory]::CreateDirectory($destination)
    foreach ($file in 'uv_tools.dll', 'uv_tools.NOTICES.txt') {
        $source = Join-Path $release $file
        $path = Join-Path $destination $file
        if ($source -ne $path) {
            Copy-Item -LiteralPath $source -Destination $path -Force
        }
        Get-FileHash -LiteralPath $path
    }
} finally {
    Pop-Location
}
