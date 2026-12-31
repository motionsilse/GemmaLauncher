[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest
Push-Location -LiteralPath $PSScriptRoot
try {
    $metadata = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'cargo metadata failed' }
    $version = $metadata.packages[0].version
    # 0.1.6 and the native updater both use this exact filename and GitHub's asset digest.
    $name = "CatLoader-$version-win-x64.exe"
    $dist = [IO.Directory]::CreateDirectory((Join-Path $PSScriptRoot '../dist'))
    if ($dist.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Unexpected link at $dist" }
    $outputDir = Join-Path $dist.FullName "$version-win-x64"
    if (Test-Path -LiteralPath $outputDir) { throw "Output exists at $outputDir" }
    cargo fmt --all --check
    if ($LASTEXITCODE) { throw 'cargo fmt failed' }
    cargo clippy --locked --all-targets -- -D warnings
    if ($LASTEXITCODE) { throw 'cargo clippy failed' }
    python ../scripts/collect-rust-notices.py --check
    if ($LASTEXITCODE) { throw 'Rust notice check failed' }
    cargo test --release --locked
    if ($LASTEXITCODE) { throw 'cargo test failed' }
    if ((rustc -vV) -notcontains 'host: x86_64-pc-windows-msvc') { throw 'Build on x86_64-pc-windows-msvc' }
    cargo build --release --locked
    if ($LASTEXITCODE) { throw 'cargo build failed' }
    $src = Join-Path $metadata.target_directory 'release/cat-loader.exe'
    if ((Get-Item -LiteralPath $src).VersionInfo.ProductVersion -cne $version) { throw "Version mismatch" }
    $digest = (Get-FileHash -LiteralPath $src -Algorithm SHA256).Hash.ToLowerInvariant()
    $null = New-Item -ItemType Directory -Path $outputDir
    $target = Join-Path $outputDir $name
    [IO.File]::Copy($src, $target, $false)
    if ((Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash -ne $digest) { throw 'Digest mismatch' }
    Get-Item -LiteralPath $target | Select-Object FullName, Length
    Write-Output $digest
} finally {
    Pop-Location
}
