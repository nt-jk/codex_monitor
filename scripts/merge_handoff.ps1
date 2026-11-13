# Copies handoff documentation to an EXISTING Rust source directory.
# Does not copy or replace Cargo.toml, Cargo.lock, src/, or any Codex files.
# Run: .\scripts\merge_handoff.ps1 -RepoPath "C:\Users\natha\Downloads\codex-session-probe"
# 개발 문서 이관용 도구입니다. 뷰어 실행 흐름에서는 호출하지 않습니다.
# OverwriteDocs를 명시하지 않으면 기존 문서를 건너뛰고 Rust 소스/Cargo 파일은 복사하지 않습니다.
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
# 원본 루트와의 상대 경로를 유지해 문서·도식·참고 코드를 같은 구조로 복사합니다.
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
