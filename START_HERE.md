# Codex Session Monitor — 시작 안내

**원본 Rust 소스:** 이전에 받았던 `codex-session-probe-v0.1.0-windows-x64.zip` 파일 또는 이미 압축을 풀어 둔 `C:\Users\natha\Downloads\codex-session-probe`의 `Cargo.toml`·`src/`를 그대로 사용한다. 현재 이관 ZIP에는 원본 소스를 포함하지 않으며, `reference/status_mapping.rs`는 새로 작성한 참고 코드이다.

**문서 이관:** 이 ZIP을 풀고, 아래 명령을 실행한다.

```powershell
.\scripts\merge_handoff.ps1 -RepoPath "C:\Users\natha\Downloads\codex-session-probe"
cd "C:\Users\natha\Downloads\codex-session-probe"
codex
```

**Codex 첫 지시:** `docs/CODEX_PROMPT.md` 내용을 붙여 넣는다.

**그림:** `diagrams/architecture.png` / `diagrams/architecture.mmd`. 이번 설계를 재작성한 이미지이며 이전 임시 채팅의 원본 이미지는 아니다.

**실기기에서 검증 완료:** 기존 데몬 0.167.0 연결·Loaded 세션 2개 조회 (`idle` 1, `active` 1). `Stored Today=0`은 미해결.

**소스 포함 통합 ZIP 생성(선택):** 문서를 병합한 후, 이관 패키지에서 ` .\scripts\export_combined_project.ps1 -RepoPath "C:\Users\natha\Downloads\codex-session-probe"`를 실행한다.
