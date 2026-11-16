# Codex Session Monitor v0.4.0

2026-11-16. 이전 릴리즈 `v0.3.1` 이후 누적 변경 사항입니다.

## 변경 사항

- 선택한 세션·표시 이름·순서·기간 필터의 디스크 저장과 복원을 제거했습니다. 현재 실행의 메모리에서만 유지하며, 재실행하면 빈 선택·전체 기간으로 시작합니다.
- 기존 `data/`와 선택 JSON은 읽거나 수정·이관·자동 삭제하지 않습니다. 새 세션을 자동 선택하지 않으며, 실행 중 필터를 바꿔도 선택은 유지합니다.
- 파일 진단 로그는 기본 꺼짐입니다. 일반 실행에서는 `logs/`를 만들거나 기존 로그에 접근·정리하지 않습니다.
- 전역 옵션 `--debug-logs`를 명시한 실행에서만 EXE 옆 `logs/`에 진단 로그를 기록합니다. 기본 TUI와 `info`·`list`에 공통 적용하며 서브명령 앞뒤에서 사용할 수 있습니다.
- 한·영 도움말과 문서에 메모리 유지 정책 및 로그 옵션을 반영했습니다. 기존 단축키와 한국어 두벌식 대응 입력을 유지합니다.

## 배포 파일

- `codex-session-probe.exe`: Windows x64 실행 파일.
- `codex-session-monitor-v0.4.0-windows-x64.zip`: 실행 파일과 README, 이번 릴리즈 노트.
- `SHA256SUMS.txt`: 실행 파일과 ZIP의 SHA256 체크섬.

사용 중인 뷰어를 닫은 뒤 EXE를 교체하세요. ZIP에는 사용자 `data/`와 `logs/`를 포함하지 않습니다. 이전 버전의 선택 파일은 그대로 남지만 0.4.0에서는 복원하지 않습니다.

실행: `.\codex-session-probe.exe`. 진단 로그가 필요할 때는 `.\codex-session-probe.exe --debug-logs`를 사용하세요.

## 검증 및 한계

- `cargo fmt --check`
- `cargo test --locked`: 101 passed, 4 ignored (실제 데몬을 사용하는 opt-in 시험).
- `cargo clippy --all-targets --locked -- -D warnings`
- `cargo build --release --locked --target-dir target/release-v0.4.0`: 기존 출력과 분리된 배포 빌드입니다. 기존 프로세스는 종료하지 않습니다.
- 배포 EXE의 `--version`, `--help` 확인 및 ZIP 내부 EXE와 원본의 SHA256 일치 확인.

이번 릴리즈 준비에서 실제 데몬 조회 및 TUI 수동 조작은 재실행하지 않았습니다. 변경 구현 시 수행한 실제 CLI·ConPTY 시험(재실행 초기화, 기존 data 보존, 로그 off/on 및 기존 로그 보존)과 모의 회귀의 구분은 `docs/CURRENT_IMPLEMENTATION.md`에 기록되어 있습니다. 장시간 부하·디스크 가득 참·모든 터미널/IME 조합은 미검증입니다. 과거 Stored 0 vs Loaded 2 원인은 미해결입니다.

기존 읽기 전용 API와 CLI 조회 계약을 유지합니다. 새 RPC 메서드나 요청·응답 필드 및 조회 예외 처리 변경은 없습니다. 저장 정책 변경은 뷰어에만 적용되며 Codex 내부 파일을 수정하지 않습니다.

전체 변경 비교: https://github.com/nt-jk/codex_monitor/compare/v0.3.1...v0.4.0
