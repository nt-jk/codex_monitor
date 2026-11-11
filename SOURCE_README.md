# 소스코드 관련 안내

이 패키지에는 **이전에 사용자가 Windows에서 실행한 `codex-session-probe` 원본 Rust 코드가 포함되지 않습니다.** 해당 코드의 바이트가 이 환경에 다시 제공되지 않았기 때문입니다.

- `reference/status_mapping.rs`: Codex `codex agents`의 `Status` 매핑을 설명하기 위해 **새로 작성한 참고용 Rust 코드** (기존 프로그램의 `main.rs`가 아님)
- `scripts/merge_handoff.ps1`: 사용자의 PC에 이미 존재하는 원본 Rust 프로젝트에 **문서/그림/참고코드만** 병합 (기존 `src/`, Cargo 파일은 수정하지 않음)
- `scripts/export_combined_project.ps1`: 문서를 병합한 후 사용자의 PC에 있는 **실제 Rust 원본 소스까지** 포함한 최종 ZIP을 생성할 때 사용

## Windows PowerShell

```powershell
cd "C:\Users\natha\Downloads\codex-session-monitor-handoff-rebuilt\CodexSessionMonitor-Handoff"
.\scripts\merge_handoff.ps1 -RepoPath "C:\Users\natha\Downloads\codex-session-probe"
cd "C:\Users\natha\Downloads\codex-session-probe"
codex
```

주의: `docs/CODEX_PROMPT.md`를 Codex에 전달하면 기존 동작을 보존하는 **계획·검증부터** 시작하게 되어 있습니다.
