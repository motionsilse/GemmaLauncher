[CmdletBinding()]
param(
    [ValidatePattern('^\d+\.\d+\.\d+(?:-[a-zA-Z0-9.-]+)?$')]
    [string]$Version = '0.1.7',
    [string]$DotnetPath = 'dotnet',
    [string]$PythonPath = 'python',
    [string]$HuggingFaceClientId = $env:CAT_LOADER_HF_CLIENT_ID
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$workspacePath = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$workspacePrefix = $workspacePath.TrimEnd([IO.Path]::DirectorySeparatorChar) + [IO.Path]::DirectorySeparatorChar

function Get-WorkspacePath([string]$RelativePath) {
    $resolvedPath = [IO.Path]::GetFullPath((Join-Path $workspacePath $RelativePath))
    if (-not $resolvedPath.StartsWith($workspacePrefix, [StringComparison]::OrdinalIgnoreCase)) {
        throw "Output is outside the workspace: $resolvedPath"
    }
    $ancestorPath = $resolvedPath
    while ($ancestorPath -and $ancestorPath -ne $workspacePath) {
        if (Test-Path -LiteralPath $ancestorPath) {
            $item = Get-Item -LiteralPath $ancestorPath -Force
            if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
                throw "Output may not pass through a link: $ancestorPath"
            }
        }
        $ancestorPath = [IO.Path]::GetDirectoryName($ancestorPath)
    }
    return $resolvedPath
}

$projectPath = Get-WorkspacePath 'src/GemmaLauncher.App/GemmaLauncher.App.csproj'
$executableName = "CatLoader-$Version-win-x64.exe"
$distributionPath = Get-WorkspacePath 'dist'
$releasePath = Get-WorkspacePath "dist/$executableName"
$checksumPath = Get-WorkspacePath "dist/$executableName.sha256"
foreach ($targetPath in @($releasePath, $checksumPath)) {
    if (Test-Path -LiteralPath $targetPath) { throw "Output already exists: $targetPath" }
}

& $PythonPath (Get-WorkspacePath 'scripts/check-locales.py')
if ($LASTEXITCODE -ne 0) { throw "Translation validation failed with exit code $LASTEXITCODE." }
$catalogGenerator = Get-WorkspacePath 'scripts/create-product-catalog.py'
if (Test-Path -LiteralPath $catalogGenerator -PathType Leaf) {
    & $PythonPath $catalogGenerator --check
    if ($LASTEXITCODE -ne 0) { throw "Catalog validation failed with exit code $LASTEXITCODE." }
}

$stagingRelativePath = 'dist/.publish-' + [Guid]::NewGuid().ToString('N')
$stagingPath = Get-WorkspacePath $stagingRelativePath
$publishPath = Get-WorkspacePath "$stagingRelativePath/app"
$noticesPath = Get-WorkspacePath "$stagingRelativePath/Notices.txt"
$reportPath = Get-WorkspacePath "$stagingRelativePath/verification.json"
$null = New-Item -ItemType Directory -Path $distributionPath -Force
$null = New-Item -ItemType Directory -Path $publishPath

try {
    & $DotnetPath restore $projectPath -r win-x64 -p:SelfContained=false -p:PublishSingleFile=true
    if ($LASTEXITCODE -ne 0) { throw "dotnet restore failed with exit code $LASTEXITCODE." }

    # Framework-dependent: installed .NET owns runtime files and their notices.
    $notices = [Text.StringBuilder]::new()
    foreach ($sourceName in @('LICENSE', 'THIRD-PARTY-NOTICES.md')) {
        $null = $notices.AppendLine("[Launcher/$sourceName]")
        $null = $notices.AppendLine([IO.File]::ReadAllText((Get-WorkspacePath $sourceName)))
        $null = $notices.AppendLine()
    }
    [IO.File]::WriteAllText($noticesPath, $notices.ToString(), [Text.UTF8Encoding]::new($false))

    $publishArguments = @(
        'publish', $projectPath, '-c', 'Release', '-r', 'win-x64', '--self-contained', 'false',
        '--no-restore', '--output', $publishPath,
        '-p:PublishSingleFile=true', '-p:IncludeNativeLibrariesForSelfExtract=false',
        '-p:EnableCompressionInSingleFile=false', '-p:PublishTrimmed=false',
        '-p:DebugType=None', '-p:DebugSymbols=false',
        "-p:LauncherNoticesFile=$noticesPath", "-p:Version=$Version"
    )
    if (-not [string]::IsNullOrWhiteSpace($HuggingFaceClientId)) {
        $publishArguments += "-p:HuggingFaceClientId=$HuggingFaceClientId"
    }
    & $DotnetPath @publishArguments
    if ($LASTEXITCODE -ne 0) { throw "dotnet publish failed with exit code $LASTEXITCODE." }

    $publishedFiles = @(Get-ChildItem -LiteralPath $publishPath -File -Recurse)
    if ($publishedFiles.Count -ne 1 -or $publishedFiles[0].Name -ne 'CatLoader.exe') {
        throw 'Single-file publish must produce only CatLoader.exe.'
    }

    # Exercise this exact EXE from its otherwise empty directory, without a UI or server.
    $probe = Start-Process -FilePath $publishedFiles[0].FullName -ArgumentList @('--verify-package', ('"' + $reportPath + '"')) -WorkingDirectory $publishPath -WindowStyle Hidden -PassThru
    if (-not $probe.WaitForExit(30000)) {
        $probe.Kill()
        throw 'Single-file verification did not finish within 30 seconds.'
    }
    if ($probe.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $reportPath -PathType Leaf)) {
        throw 'Single-file verification failed.'
    }
    $report = Get-Content -LiteralPath $reportPath -Raw | ConvertFrom-Json
    if ($report.version -ne $Version.Split('-')[0]) {
        throw "The packaged application version does not match the release version: $($report.version) != $Version."
    }
    $expectedCatalog = Get-Content -LiteralPath (Get-WorkspacePath 'src/GemmaLauncher.App/Assets/catalog.json') -Raw | ConvertFrom-Json
    foreach ($field in 'version', 'url', 'bytes', 'sha256', 'executableRelativePath') {
        if ($report.llamaRuntime.$field -cne $expectedCatalog.runtime.$field) {
            throw "The packaged llama.cpp runtime differs from the catalog in $field."
        }
    }
    $expectedIds = @($expectedCatalog.models.id | Sort-Object)
    if ($report.success -ne $true -or $report.modelCount -ne $expectedIds.Count -or $report.languageCount -ne 17 -or
        @(Compare-Object $expectedIds @($report.modelIds | Sort-Object)).Count -ne 0) {
        throw 'The single EXE does not contain the expected catalog and languages.'
    }

    # Only the verified EXE is distributed. Prior releases and inspection files are preserved.
    Move-Item -LiteralPath (Get-WorkspacePath "$stagingRelativePath/app/CatLoader.exe") -Destination $releasePath
    $hash = (Get-FileHash -LiteralPath $releasePath -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText($checksumPath, "$hash  $executableName" + [Environment]::NewLine, [Text.UTF8Encoding]::new($false))
    Write-Output "Executable: $releasePath"
    Write-Output "SHA-256: $hash"
}
catch {
    Write-Warning "The incomplete build is preserved for inspection: $stagingPath"
    throw
}
