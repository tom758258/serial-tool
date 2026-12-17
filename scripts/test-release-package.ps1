# Hardware-free packaging contract smoke check; no real EXEs or full build.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'release-package.ps1')

$root = Join-Path ([IO.Path]::GetTempPath()) ("serial-package-" + [guid]::NewGuid().ToString('N'))
try {
    $candidate = Join-Path $root 'candidate'
    New-Item -ItemType Directory -Path $candidate -Force | Out-Null
    $version = '1.2.3'
    $payload = Get-SerialReleasePayload -RepoRoot $root
    foreach ($name in $payload.Keys) {
        $path = $payload[$name]
        New-Item -ItemType Directory -Path (Split-Path -Parent $path) -Force | Out-Null
        [IO.File]::WriteAllText($path, "fixture: $name")
    }
    New-SerialReleasePackage -RepoRoot $root -CandidateDir $candidate -Version $version
    Assert-SerialReleasePackage -RepoRoot $root -CandidateDir $candidate -Version $version

    # Independently verify the end-user extraction layout, not just the shared validator.
    $extracted = Join-Path $root 'extracted'
    Expand-Archive -LiteralPath (Join-Path $candidate 'serial-tool-1.2.3-windows-x64.zip') -DestinationPath $extracted
    $bundle = Join-Path $extracted 'serial-tool-1.2.3'
    $expectedFiles = @('serial-tool.exe', 'Serial Tool.exe', 'LICENSE',
        'THIRD_PARTY_NOTICES.txt', 'licenses/MPL-2.0.txt')
    $roots = @(Get-ChildItem -LiteralPath $extracted -Force)
    if ($roots.Count -ne 1 -or -not $roots[0].PSIsContainer -or $roots[0].Name -cne 'serial-tool-1.2.3') {
        throw "Unexpected extracted root directory."
    }
    $extractedFiles = @(Get-ChildItem -LiteralPath $bundle -Recurse -File -Force)
    if ($extractedFiles.Count -ne $expectedFiles.Count) { throw "Unexpected extracted file count." }
    foreach ($name in $expectedFiles) {
        $file = Join-Path $bundle $name
        if (-not (Test-Path -LiteralPath $file -PathType Leaf) -or
            [IO.File]::ReadAllText($file) -cne "fixture: $name") {
            throw "Missing or incorrect extracted file: $name"
        }
    }

    function Assert-Rejected {
        param([string]$ExpectedError)
        try {
            Assert-SerialReleasePackage -RepoRoot $root -CandidateDir $candidate -Version $version
        } catch {
            if (-not $_.Exception.Message.Contains($ExpectedError)) { throw }
            return
        }
        throw "Invalid package was accepted: $ExpectedError"
    }

    $checksumPath = Join-Path $candidate 'checksums.txt'
    $hashes = Get-SerialReleaseArtifactHashes -CandidateDir $candidate -Version $version
    Assert-SerialReleaseCandidateUnchanged -RepoRoot $root -CandidateDir $candidate -Version $version -ExpectedHashes $hashes
    $checksum = [IO.File]::ReadAllBytes($checksumPath)
    [IO.File]::WriteAllText($checksumPath, 'invalid')
    Assert-Rejected 'checksum mismatch'
    [IO.File]::WriteAllBytes($checksumPath, $checksum)

    # A line-ending change keeps the ZIP checksum valid but changes the accepted checksum file.
    $checksumLine = @(Get-Content -LiteralPath $checksumPath)[0]
    [IO.File]::WriteAllText($checksumPath, $checksumLine)
    Assert-SerialReleasePackage -RepoRoot $root -CandidateDir $candidate -Version $version
    try {
        Assert-SerialReleaseCandidateUnchanged -RepoRoot $root -CandidateDir $candidate -Version $version -ExpectedHashes $hashes
        throw 'Changed checksums.txt was accepted.'
    } catch {
        if ($_.Exception.Message -cne 'Release checksums.txt SHA-256 mismatch.') { throw }
    }
    [IO.File]::WriteAllBytes($checksumPath, $checksum)

    # Adding a directory entry after the snapshot leaves both artifact hashes unchanged.
    $extra = Join-Path $candidate 'unexpected.txt'
    [IO.File]::WriteAllText($extra, 'unexpected')
    try {
        Assert-SerialReleaseCandidateUnchanged -RepoRoot $root -CandidateDir $candidate -Version $version -ExpectedHashes $hashes
        throw 'An extra file in the accepted candidate directory was allowed.'
    } catch {
        if (-not $_.Exception.Message.Contains('exactly the Windows ZIP')) { throw }
    }
    Remove-Item -LiteralPath $extra

    # Recompute the outer checksum after tampering; the source comparison must still reject it.
    $zipName = "serial-tool-$version-windows-x64.zip"
    $zipPath = Join-Path $candidate $zipName
    $archive = [IO.Compression.ZipFile]::Open($zipPath, [IO.Compression.ZipArchiveMode]::Update)
    try {
        $entry = $archive.Entries | Where-Object {
            $_.FullName.Replace('\', '/') -ceq "serial-tool-$version/serial-tool.exe"
        }
        $entry.Delete()
        $replacement = $archive.CreateEntry("serial-tool-$version/serial-tool.exe")
        $stream = $replacement.Open()
        try {
            $bytes = [Text.Encoding]::UTF8.GetBytes('tampered')
            $stream.Write($bytes, 0, $bytes.Length)
        } finally {
            $stream.Dispose()
        }
    } finally {
        $archive.Dispose()
    }
    try {
        Assert-SerialReleaseCandidateUnchanged -RepoRoot $root -CandidateDir $candidate -Version $version -ExpectedHashes $hashes
        throw 'Changed release ZIP was accepted.'
    } catch {
        if ($_.Exception.Message -cne 'Release ZIP SHA-256 mismatch.') { throw }
    }
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zipPath).Hash.ToLowerInvariant()
    [IO.File]::WriteAllLines($checksumPath, [string[]]@("$hash  $zipName"), [Text.UTF8Encoding]::new($false))
    Assert-Rejected 'ZIP payload mismatch'
    Write-Host 'Release package smoke checks passed.'
} finally {
    if (Test-Path -LiteralPath $root) {
        Remove-Item -LiteralPath $root -Recurse -Force
    }
}
