# Optional: after merging, export the REAL local Rust source + handoff docs into one ZIP.
# Compatible with Windows PowerShell 5.1. Does not modify the existing repo.
[CmdletBinding()]
param(
  [Parameter(Mandatory=$true)] [string]$RepoPath,
  [string]$OutputZip = "$env:USERPROFILE\Downloads\CodexSessionMonitor-Project.zip"
)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath $RepoPath).Path
if (!(Test-Path -LiteralPath (Join-Path $repo 'Cargo.toml') -PathType Leaf)) {
  throw "Cargo.toml not found in $repo. Set -RepoPath to the Rust source root."
}
if (!(Test-Path -LiteralPath (Join-Path $repo 'src') -PathType Container)) {
  throw "src directory not found in $repo."
}
$tempDir = Join-Path ([System.IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString('N'))
$stage = Join-Path $tempDir 'CodexSessionMonitor-Project'
New-Item -ItemType Directory -Path $stage -Force | Out-Null
try {
  # Explicit allowlist so secrets, local Codex DB, build outputs and .git never enter the archive.
  foreach ($file in @('Cargo.toml','Cargo.lock','README.md','AGENTS.md','HANDOFF_README.md','START_HERE.md')) {
    $path = Join-Path $repo $file
    if (Test-Path -LiteralPath $path -PathType Leaf) {
      Copy-Item -LiteralPath $path -Destination $stage
    }
  }
  foreach ($folder in @('src','tests','docs','diagrams','reference')) {
    $path = Join-Path $repo $folder
    if (Test-Path -LiteralPath $path -PathType Container) {
      Copy-Item -LiteralPath $path -Destination (Join-Path $stage $folder) -Recurse
    }
  }
  $target = [System.IO.Path]::GetFullPath($OutputZip)
  if (Test-Path -LiteralPath $target) { throw "Refusing to overwrite existing ZIP: $target" }
  New-Item -ItemType Directory -Path (Split-Path -Parent $target) -Force | Out-Null
  Compress-Archive -Path $stage -DestinationPath $target -CompressionLevel Optimal
  Write-Host "Created: $target"
  Write-Host 'Included source and docs. Excluded .git, target/, user settings, and Codex internal data.'
} finally {
  Remove-Item -LiteralPath $tempDir -Recurse -Force -ErrorAction SilentlyContinue
}
