# Optional: after merging, export the REAL local Rust source + handoff docs into one ZIP.
# Compatible with Windows PowerShell 5.1. Does not modify the existing repo.
# 과거 인계용 ZIP 내보내기 도구이며 뷰어/빌드 실행에서는 호출하지 않습니다.
# 현재 이 스크립트의 작업 폴더는 시스템 임시 경로입니다. EXE 옆 저장 정책과의 범위 차이에 유의합니다.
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
  # 폴더 단위 재귀 복사입니다. 목록 밖 폴더는 제외하지만 포함 폴더 안의 파일 내용은 검사하지 않습니다.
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
  # 압축 성공/실패 후 작업용 복사본을 정리하며 원본 RepoPath를 삭제하는 단계는 아닙니다.
  Remove-Item -LiteralPath $tempDir -Recurse -Force -ErrorAction SilentlyContinue
}
