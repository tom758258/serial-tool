# Windows-only, hardware-free release-candidate acceptance.
# Requires a clean committed HEAD. Does not create a GitHub Release or tag.
Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot "..")).Path
$desktopDir = Join-Path $repoRoot "apps/desktop"
$runId = (Get-Date -Format "yyyyMMdd-HHmmss") + "-" + [guid]::NewGuid().ToString("N").Substring(0, 8)
$reportDir = Join-Path $repoRoot ("reports\release-acceptance\" + $runId)
$extractDir = Join-Path $reportDir "extracted"
New-Item -ItemType Directory -Path $reportDir -Force | Out-Null
$script:Steps = @(
    "git-source", "required-tools", "versions", "required-files",
    "frontend-dependencies", "test-frontend", "typecheck-frontend", "test-help", "check-help",
    "test-package", "test-rust", "test-tauri",
    "build-windows", "artifacts", "stage-release", "checksums", "cli-smoke",
    "worker-smoke", "source-unchanged", "candidate-unchanged"
) | ForEach-Object {
    [pscustomobject]@{ name = $_; result = "NOT RUN"; duration_ms = $null; error = $null }
}
$script:ToolVersions = [ordered]@{}
$lockfiles = @("Cargo.lock", "apps/desktop/src-tauri/Cargo.lock", "apps/desktop/package-lock.json", "scripts/requirements-help.txt")
$script:LockHashes = [ordered]@{}
$script:Commit = $null
$script:Version = $null
$script:CandidateDir = $null
$script:CandidateRelative = $null
$script:ArtifactHashes = $null
$script:Ok = $false
$script:FailedStep = $null
$script:Failure = $null
$script:CliExe = Join-Path $repoRoot "dist\windows-x64\serial-tool.exe"

function Format-ReportError {
    param([string]$Message)
    $userProfilePath = [Environment]::GetFolderPath([Environment+SpecialFolder]::UserProfile)
    foreach ($path in @($repoRoot, $userProfilePath)) {
        if ($path) { $Message = [regex]::Replace($Message, [regex]::Escape($path), '<local path>', 'IgnoreCase') }
    }
    return $Message
}

function Invoke-Step {
    param([string]$Name, [scriptblock]$Action)
    $step = $script:Steps | Where-Object { $_.name -eq $Name } | Select-Object -First 1
    Write-Host "[start] $Name"
    $timer = [Diagnostics.Stopwatch]::StartNew()
    try {
        & $Action
        $step.result = "PASS"
        Write-Host "[PASS] $Name"
    } catch {
        $step.result = "FAIL"
        $step.error = Format-ReportError $_.Exception.Message
        $script:FailedStep = $Name
        throw
    } finally {
        $step.duration_ms = $timer.ElapsedMilliseconds
    }
}

function Invoke-Checked {
    param([string]$Executable, [string[]]$Arguments)
    $output = @(& $Executable @Arguments)
    $exitCode = $LASTEXITCODE
    if ($exitCode -ne 0) {
        throw "$(Split-Path -Leaf $Executable) $($Arguments -join ' ') failed (exit $exitCode)."
    }
    return ($output -join [Environment]::NewLine).Trim()
}

function Invoke-TestCommand {
    param([string]$Executable, [string[]]$Arguments)
    & $Executable @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Executable $($Arguments -join ' ') failed (exit $LASTEXITCODE)." }
}

function Get-CargoVersion {
    param([string]$Path)
    $text = Get-Content -LiteralPath $Path -Raw
    $match = [regex]::Match($text, '(?m)^version\s*=\s*"([^"]+)"')
    if (-not $match.Success) { throw "Missing package version: $Path" }
    return $match.Groups[1].Value
}

function Assert-CargoLockVersion {
    param([string]$Path, [string[]]$Packages)
    $contents = Get-Content -LiteralPath $Path -Raw
    foreach ($name in $Packages) {
        $pattern = '(?m)^\[\[package\]\]\r?\nname = "' + [regex]::Escape($name) + '"\r?\nversion = "([^"]+)"'
        $match = [regex]::Match($contents, $pattern)
        if (-not $match.Success -or $match.Groups[1].Value -cne $script:Version) {
            throw "$name version mismatch in $Path."
        }
    }
}

Push-Location $repoRoot
try {
    Invoke-Step "git-source" {
        $script:Commit = Invoke-Checked "git" @("-C", $repoRoot, "rev-parse", "HEAD")
        $status = Invoke-Checked "git" @("-C", $repoRoot, "status", "--porcelain", "--untracked-files=all")
        if (-not $script:Commit -or $status) {
            throw "Release acceptance requires a clean, committed Git HEAD."
        }
    }
    Invoke-Step "required-tools" {
        if ($env:OS -ne "Windows_NT") { throw "Windows release acceptance must run on Windows." }
        foreach ($command in @("git", "rustc", "cargo", "node", "npm.cmd", "python")) {
            $null = Get-Command $command -ErrorAction Stop
        }
        $script:ToolVersions.git = Invoke-Checked "git" @("--version")
        $script:ToolVersions.rustc = Invoke-Checked "rustc" @("--version")
        $script:ToolVersions.cargo = Invoke-Checked "cargo" @("--version")
        $script:ToolVersions.node = Invoke-Checked "node" @("--version")
        $script:ToolVersions.npm = Invoke-Checked "npm.cmd" @("--version")
        $script:ToolVersions.python = Invoke-Checked "python" @("--version")
        $script:ToolVersions.powershell = $PSVersionTable.PSVersion.ToString()
        $script:ToolVersions.markdown = Invoke-Checked "python" @("-c", "from importlib.metadata import version; print(version('Markdown'))")
        $helpRequirement = (Get-Content -LiteralPath "scripts/requirements-help.txt" -Raw).Trim()
        if ($helpRequirement -cne "Markdown==$($script:ToolVersions.markdown)") {
            throw "Installed Markdown does not match scripts/requirements-help.txt."
        }
    }
    Invoke-Step "versions" {
        $script:Version = Get-CargoVersion (Join-Path $repoRoot "crates\serial-tool-core\Cargo.toml")
        foreach ($path in @("crates\serial-tool-cli\Cargo.toml", "apps\desktop\src-tauri\Cargo.toml")) {
            $actual = Get-CargoVersion (Join-Path $repoRoot $path)
            if ($actual -cne $script:Version) { throw "Version mismatch in $path" }
        }
        $package = Get-Content -LiteralPath (Join-Path $repoRoot "apps\desktop\package.json") -Raw | ConvertFrom-Json
        $tauri = Get-Content -LiteralPath (Join-Path $repoRoot "apps\desktop\src-tauri\tauri.conf.json") -Raw | ConvertFrom-Json
        if ($package.version -cne $script:Version -or $tauri.version -cne $script:Version) {
            throw "Desktop package/Tauri versions do not match Rust version $script:Version."
        }
        Assert-CargoLockVersion "Cargo.lock" @("serial-tool-core", "serial-tool-cli")
        Assert-CargoLockVersion "apps/desktop/src-tauri/Cargo.lock" @("serial-tool-core", "serial-tool-desktop")
        # Windows PowerShell cannot parse the empty packages key in npm's lockfile.
        $npmVersions = Invoke-Checked "node" @("-p",
            "JSON.stringify([require('./apps/desktop/package-lock.json').version, require('./apps/desktop/package-lock.json').packages[''].version])")
        if (@(($npmVersions | ConvertFrom-Json) | Where-Object { $_ -ceq $script:Version }).Count -ne 2) {
            throw "Desktop package-lock.json versions do not match $script:Version."
        }
        foreach ($path in $lockfiles) {
            $script:LockHashes[$path] = (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash
        }
    }
    Invoke-Step "required-files" {
        foreach ($relative in @(
            "LICENSE", "THIRD_PARTY_NOTICES.txt", "licenses\MPL-2.0.txt",
            "crates\serial-tool-cli\help\cli.html",
            "crates\serial-tool-cli\help\cli.zh-TW.html",
            "apps\desktop\public\help\desktop.html",
            "apps\desktop\public\help\desktop.zh-TW.html"
        )) {
            if (-not (Test-Path -LiteralPath (Join-Path $repoRoot $relative) -PathType Leaf)) {
                throw "Missing tracked release/Help file: $relative"
            }
        }
    }
    Push-Location $desktopDir
    try {
        Invoke-Step "frontend-dependencies" { Invoke-TestCommand "npm.cmd" @("ci") }
        Invoke-Step "test-frontend" { Invoke-TestCommand "npm.cmd" @("test") }
        Invoke-Step "typecheck-frontend" { Invoke-TestCommand "npm.cmd" @("run", "typecheck") }
    } finally {
        Pop-Location
    }
    Invoke-Step "test-help" { Invoke-TestCommand "python" @("-B", "scripts/test_generate_help.py") }
    Invoke-Step "check-help" { Invoke-TestCommand "python" @("-B", "scripts/generate_help.py", "--check") }
    Invoke-Step "test-package" { & (Join-Path $PSScriptRoot "test-release-package.ps1") }
    Invoke-Step "test-rust" { Invoke-TestCommand "cargo" @("test", "--workspace", "--locked") }
    Invoke-Step "test-tauri" {
        Invoke-TestCommand "cargo" @("test", "--locked", "--manifest-path", "apps/desktop/src-tauri/Cargo.toml")
    }
    Invoke-Step "build-windows" {
        & (Join-Path $PSScriptRoot "build-all.ps1") -SkipNpmCi
    }
    Invoke-Step "artifacts" {
        foreach ($file in @($script:CliExe, (Join-Path $repoRoot "dist\windows-x64\Serial Tool.exe"))) {
            if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing EXE: $file" }
            if ((Get-Item -LiteralPath $file).Length -eq 0) { throw "Empty EXE: $file" }
        }
    }
    . (Join-Path $PSScriptRoot "release-package.ps1")
    Invoke-Step "stage-release" {
        $shortCommit = $script:Commit.Substring(0, 8)
        $name = "serial-tool-$script:Version-windows-x64-$shortCommit-$runId"
        $script:CandidateRelative = "release/$name"
        $candidate = Join-Path $repoRoot $script:CandidateRelative
        if (Test-Path -LiteralPath $candidate) { throw "Release directory already exists." }
        New-Item -ItemType Directory -Path $candidate -Force | Out-Null
        $script:CandidateDir = $candidate
        New-SerialReleasePackage -RepoRoot $repoRoot -CandidateDir $script:CandidateDir -Version $script:Version
    }
    Invoke-Step "checksums" {
        Assert-SerialReleasePackage -RepoRoot $repoRoot -CandidateDir $script:CandidateDir -Version $script:Version
        $script:ArtifactHashes = Get-SerialReleaseArtifactHashes -CandidateDir $script:CandidateDir -Version $script:Version
    }
    Invoke-Step "cli-smoke" {
        $zipPath = Join-Path $script:CandidateDir "serial-tool-$script:Version-windows-x64.zip"
        Expand-Archive -LiteralPath $zipPath -DestinationPath $extractDir
        $packagedCli = Join-Path $extractDir "serial-tool-$script:Version/serial-tool.exe"
        # Count embedded icon groups directly. Explorer can supply a generic fallback.
        Add-Type -Namespace SerialRelease -Name Icons -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("shell32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
public static extern uint ExtractIconEx(string file, int index, IntPtr large, IntPtr small, uint count);
'@
        $iconCount = [SerialRelease.Icons]::ExtractIconEx($packagedCli, -1, [IntPtr]::Zero, [IntPtr]::Zero, 0)
        if ($iconCount -eq 0 -or $iconCount -eq [uint32]::MaxValue) {
            throw "Packaged CLI has no readable embedded icon."
        }
        $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($packagedCli)
        if ($info.FileVersion -cne $script:Version -or $info.ProductVersion -cne $script:Version) {
            throw "Packaged CLI file/product version mismatch: expected $script:Version."
        }
        $versionText = Invoke-Checked $packagedCli @("--version")
        if ($versionText -cne "serial-tool $script:Version") { throw "Unexpected packaged CLI version." }

        $helpText = Invoke-Checked $packagedCli @("--help")
        if (-not $helpText.Contains("user-guide")) { throw "CLI help missing user-guide." }
        $null = Invoke-Checked $packagedCli @("user-guide", "--help")

        $manifest = (Invoke-Checked $packagedCli @("manifest", "--json")) | ConvertFrom-Json
        if ($manifest.schema_version -ne 2 -or $manifest.tool_id -cne "serial") {
            throw "Unexpected CLI manifest contract."
        }

        $dryRunText = Invoke-Checked $packagedCli @(
            "send", "--port", "COM4", "--baud", "115200",
            "--hex", "AA 55", "--dry-run", "--json"
        )
        $dryRun = $dryRunText | ConvertFrom-Json
        if ($dryRun.ok -ne $true -or $dryRun.event -cne "dry_run" -or
            $dryRun.performs_serial_io -ne $false -or $dryRun.tx_hex -cne "aa55") {
            throw "Unexpected dry-run result or I/O safety declaration."
        }
    }
    Invoke-Step "worker-smoke" {
        $packagedCli = Join-Path $extractDir "serial-tool-$script:Version/serial-tool.exe"
        & (Join-Path $PSScriptRoot "test-release-worker.ps1") -Executable $packagedCli
    }
    Invoke-Step "source-unchanged" {
        $finalCommit = Invoke-Checked "git" @("-C", $repoRoot, "rev-parse", "HEAD")
        $status = Invoke-Checked "git" @("-C", $repoRoot, "status", "--porcelain", "--untracked-files=all")
        if ($finalCommit -cne $script:Commit -or $status) {
            throw "Source HEAD or working tree changed during acceptance."
        }
        foreach ($path in $lockfiles) {
            if ((Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash -cne $script:LockHashes[$path]) {
                throw "Locked file changed during acceptance: $path"
            }
        }
    }
    Invoke-Step "candidate-unchanged" {
        Assert-SerialReleaseCandidateUnchanged -RepoRoot $repoRoot -CandidateDir $script:CandidateDir `
            -Version $script:Version -ExpectedHashes $script:ArtifactHashes
    }
    $script:Ok = $true
} catch {
    $script:Failure = Format-ReportError $_.Exception.Message
    Write-Warning $script:Failure
} finally {
    Pop-Location
    if (Test-Path -LiteralPath $extractDir) {
        Remove-Item -LiteralPath $extractDir -Recurse -Force -ErrorAction Continue
    }
    if (-not $script:Ok -and $script:CandidateDir -and (Test-Path -LiteralPath $script:CandidateDir)) {
        Remove-Item -LiteralPath $script:CandidateDir -Force -Recurse -ErrorAction SilentlyContinue
    }
    if (-not $script:Ok) { $script:CandidateDir = $null }
    $report = [ordered]@{
        schema_version = 1
        kind = "serial-tool-release-acceptance"
        ok = $script:Ok
        source_commit = $script:Commit
        project_version = $script:Version
        platform = "windows-x64"
        hardware_touched = $false
        release_dir = if ($script:Ok) { $script:CandidateRelative } else { $null }
        tool_versions = $script:ToolVersions
        artifact_hashes = $script:ArtifactHashes
        failed_step = $script:FailedStep
        failure = $script:Failure
        steps = $script:Steps
    }
    $encoding = [System.Text.UTF8Encoding]::new($false)
    [IO.File]::WriteAllText((Join-Path $reportDir "report.json"), ($report | ConvertTo-Json -Depth 6), $encoding)
    $summary = @("# Serial Tool Release Acceptance", "",
        "Result: $(if ($script:Ok) { 'PASS' } else { 'FAIL' })",
        "Commit: $script:Commit",
        "Version: $script:Version",
        "Platform: windows-x64",
        "Hardware touched: false", "")
    foreach ($tool in $script:ToolVersions.Keys) {
        $summary += "- ${tool}: $($script:ToolVersions[$tool])"
    }
    if ($script:ArtifactHashes) {
        $summary += @("", "- Release ZIP SHA-256: $($script:ArtifactHashes.zip_sha256)",
            "- checksums.txt SHA-256: $($script:ArtifactHashes.checksums_sha256)")
    }
    $summary += @("", "| Step | Result | Duration (ms) | Error |", "| --- | --- | ---: | --- |")
    foreach ($step in $script:Steps) {
        $errorText = [string]$step.error
        $errorText = $errorText.Replace("|", "/").Replace([char]13, " ").Replace([char]10, " ")
        $summary += "| $($step.name) | $($step.result) | $($step.duration_ms) | $errorText |"
    }
    [IO.File]::WriteAllLines((Join-Path $reportDir "summary.md"), [string[]]$summary, $encoding)
    Write-Host "Acceptance report: $reportDir"
}
if (-not $script:Ok) { exit 1 }
Write-Host "Release candidate: $script:CandidateDir"
