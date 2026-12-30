[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest
Push-Location -LiteralPath $PSScriptRoot
try {
    $metadata = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'cargo metadata failed' }
    $version = $metadata.packages[0].version
    $names = @("CatLoader-$version-rust-win-x64.exe")
    # 0.1.6 discovers the original asset name. Both channels must receive the same verified binary.
    if ($version -match '^\d+\.\d+\.\d+$') {
        $names += "CatLoader-$version-win-x64.exe"
    }
    $dist = [IO.Directory]::CreateDirectory((Join-Path $PSScriptRoot '../dist'))
    if ($dist.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Unexpected link at $dist" }
    foreach ($name in $names) {
        $target = Join-Path $dist.FullName $name
        if ((Test-Path -LiteralPath $target) -or (Test-Path -LiteralPath "$target.sha256")) { throw "Output exists at $target" }
    }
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
    foreach ($name in $names) {
        $target = Join-Path $dist.FullName $name
        [IO.File]::Copy($src, $target, $false)
        if ((Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash -ne $digest) { throw 'Digest mismatch' }
        [IO.File]::WriteAllText("$target.sha256", "$digest  $name" + [Environment]::NewLine)
        Get-Item -LiteralPath $target | Select-Object FullName, Length
    }
    Write-Output $digest
} finally {
    Pop-Location
}
