# Used by build.bat full. Keep viewer data/logs outside Cargo's target directory
# temporarily, then restore them even when cargo clean fails.
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).ProviderPath.TrimEnd('\', '/')
$moved = @()
$backup = $null
$cacheTag = $null
$target = $null
$cleanExit = 1

function Assert-WorkspacePath([string] $path) {
    $absolute = [IO.Path]::GetFullPath($path)
    if (-not $absolute.StartsWith($repo + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) {
        throw 'Full clean must stay inside this project workspace.'
    }
    # Do not let a junction redirect a validated path outside the workspace.
    $ancestor = $absolute
    while ($ancestor -ne $repo) {
        if (Test-Path -LiteralPath $ancestor) {
            $item = Get-Item -LiteralPath $ancestor -Force
            if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
                throw 'Full clean cannot use junction or symbolic-link paths.'
            }
        }
        $ancestor = [IO.Path]::GetDirectoryName($ancestor)
    }
    return $absolute
}

Push-Location -LiteralPath $repo
try {
    $metadata = & cargo metadata --no-deps --format-version 1 --locked
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    $target = Assert-WorkspacePath (($metadata | ConvertFrom-Json).target_directory)
    $cacheTagPath = Assert-WorkspacePath (Join-Path $target 'CACHEDIR.TAG')
    if (Test-Path -LiteralPath $cacheTagPath) {
        $cacheTag = [IO.File]::ReadAllBytes($cacheTagPath)
    }
    if (Test-Path -LiteralPath $target) {
        $pending = New-Object 'System.Collections.Generic.Stack[string]'
        $pending.Push($target)
        $stateDirectories = @()
        while ($pending.Count -gt 0) {
            foreach ($directory in Get-ChildItem -LiteralPath $pending.Pop() -Directory -Force) {
                $path = Assert-WorkspacePath $directory.FullName
                if ($directory.Name -in @('data', 'logs')) {
                    $stateDirectories += $path
                } else {
                    $pending.Push($path)
                }
            }
        }
        if ($stateDirectories.Count -gt 0) {
            $backup = Assert-WorkspacePath (Join-Path $repo ('.build-preserve\' + [Guid]::NewGuid().ToString('N')))
            if ($backup.StartsWith($target + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) {
                throw 'State preservation must be outside the Cargo target directory.'
            }
            New-Item -ItemType Directory -Path $backup -Force | Out-Null
        }
        foreach ($source in $stateDirectories) {
            $relative = $source.Substring($target.Length).TrimStart('\', '/')
            $saved = Assert-WorkspacePath (Join-Path $backup $relative)
            New-Item -ItemType Directory -Path ([IO.Path]::GetDirectoryName($saved)) -Force | Out-Null
            # Both absolute paths have been checked before moving the directory.
            Move-Item -LiteralPath $source -Destination $saved
            $moved += @{ Original = $source; Saved = $saved }
        }
    }
    & cargo clean --locked --target-dir $target
    $cleanExit = $LASTEXITCODE
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    $cleanExit = 1
} finally {
    $restoreFailed = $false
    foreach ($entry in $moved) {
        try {
            $original = Assert-WorkspacePath $entry.Original
            $saved = Assert-WorkspacePath $entry.Saved
            if (Test-Path -LiteralPath $original) {
                throw 'Restore destination already exists; preserved files were not overwritten.'
            }
            New-Item -ItemType Directory -Path ([IO.Path]::GetDirectoryName($original)) -Force | Out-Null
            Move-Item -LiteralPath $saved -Destination $original
        } catch {
            $restoreFailed = $true
            [Console]::Error.WriteLine($_.Exception.Message)
        }
    }
    # Restoring state recreates target before cargo build. Retain Cargo's own
    # original cache marker so a later full clean still recognizes this folder.
    if ($cacheTag -and (Test-Path -LiteralPath $target) -and -not (Test-Path -LiteralPath $cacheTagPath)) {
        $checkedTag = Assert-WorkspacePath $cacheTagPath
        [IO.File]::WriteAllBytes($checkedTag, $cacheTag)
    }
    if ($restoreFailed) {
        [Console]::Error.WriteLine("Preserved files remain in: $backup")
        $cleanExit = 1
    } elseif ($backup -and (Test-Path -LiteralPath $backup)) {
        $checkedBackup = Assert-WorkspacePath $backup
        Remove-Item -LiteralPath $checkedBackup -Recurse -Force
    }
    Pop-Location
}
exit $cleanExit
