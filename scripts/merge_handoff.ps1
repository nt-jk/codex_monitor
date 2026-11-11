# Copies handoff documentation to an EXISTING Rust source directory.
# Does not copy or replace Cargo.toml, Cargo.lock, src/, or any Codex files.
# Run: .\scripts\merge_handoff.ps1 -RepoPath "C:\Users\natha\Downloads\codex-session-probe"
[CmdletBinding()]
param(
  [Parameter(Mandatory=$true)] [string]$RepoPath,
  [switch]$OverwriteDocs
)
$ErrorActionPreference = 'Stop'
$sourceRoot = (Resolve-Path -LiteralPath (Split-Path -Parent $PSScriptRoot)).Path
$repo = (Resolve-Path -LiteralPath $RepoPath).Path
if (!(Test-Path -LiteralPath (Join-Path $repo 'Cargo.toml') -PathType Leaf)) {
  throw "Cargo.toml not found in $repo. Please point to the existing Rust source directory."
}
foreach ($folder in @('docs','diagrams','reference')) {
  $from = Join-Path $sourceRoot $folder
  foreach ($item in Get-ChildItem -LiteralPath $from -File -Recurse) {
    $rel = $item.FullName.Substring($sourceRoot.Length).TrimStart('\', '/')
    $dest = Join-Path $repo $rel
    if ((Test-Path -LiteralPath $dest) -and -not $OverwriteDocs) {
      Write-Host "SKIP (exists): $rel"
      continue
    }
    New-Item -ItemType Directory -Path (Split-Path -Parent $dest) -Force | Out-Null
    Copy-Item -LiteralPath $item.FullName -Destination $dest -Force
    Write-Host "COPY: $rel"
  }
}
foreach ($item in @(
  @{ Source='README.md'; Target='HANDOFF_README.md' },
  @{ Source='AGENTS.md'; Target='AGENTS.md' }
)) {
  $from = Join-Path $sourceRoot $item.Source
  $dest = Join-Path $repo $item.Target
  if ((Test-Path -LiteralPath $dest) -and -not $OverwriteDocs) {
    Write-Host "SKIP (exists): $($item.Target)"
  } else {
    Copy-Item -LiteralPath $from -Destination $dest -Force
    Write-Host "COPY: $($item.Target)"
  }
}
Write-Host "Done. Original Rust src/ and Cargo files were not touched."
