# Codex Session Monitor v0.3.1

2026-11-16. 이전 릴리즈 `v.0.3.0` 이후 누적 변경 사항입니다.

## 변경 사항

- 비동기 질문 기록과 실제 입력 대기를 구분합니다. 입력 대기 플래그 없이 작업이 계속되면 답변 미확인 기록으로 표시하고, 대기 상태로 확정하거나 강조하지 않습니다. 답변 확인 후 질문 표시 제거 동작은 유지합니다.
- 자동 갱신으로 행 순서가 바뀌어도 Thread ID를 기준으로 포커스와 Enter 상세 대상을 유지합니다.
- 긴 상세를 열 때 이웃 세션 요약을 보존하고, 상세를 접거나 창을 키우면 빈 공간에 앞쪽 행을 다시 표시합니다.
- 목록과 상세에 별도 스크롤바를 표시합니다. PgUp/PgDn은 현재 목록·상세·대화·도움말의 표시 높이에 맞춰 이동하고, Home/End는 해당 영역의 처음과 끝으로 이동합니다.
- `?` 도움말을 추가했습니다. 한국어·영어 안내, 폭에 따른 한 열/두 열 배치, 단축키 강조, 스크롤과 크기 변경을 지원합니다. 도움말을 닫으면 이전 화면과 스크롤을 보존합니다.
- 화면 안내는 영어 단축키로 통일하며 한국어 두벌식 대응 입력은 계속 지원합니다.
- OBS-004 비동기 질문 관측 기록과 원격 데몬 검토 문서를 추가했습니다. 원격 연결 및 Claude Adapter는 구현 기능이 아닌 검토·계획입니다.

## 배포 파일

- `codex-session-probe.exe`: Windows x64 실행 파일.
- `codex-session-monitor-v0.3.1-windows-x64.zip`: 실행 파일과 README, 이번 릴리즈 노트.
- `SHA256SUMS.txt`: 실행 파일과 ZIP의 SHA256 체크섬.

기존 선택 파일을 유지하려면 사용 중인 실행 파일 폴더의 EXE만 교체하세요. ZIP에는 사용자 `data/`와 `logs/`를 포함하지 않습니다.

## 검증 및 한계

- `cargo fmt --check`
- `cargo test --locked`: 99 passed, 4 ignored (실제 데몬을 사용하는 opt-in 시험).
- `cargo clippy --all-targets --locked -- -D warnings`
- `cargo build --release --locked --target-dir target/release-v0.3.1`: 기존 기본 출력 EXE의 사용 중 잠금으로 별도 출력 폴더를 사용합니다. 기존 프로세스는 종료하지 않았습니다.
- 배포 EXE의 `--version`, `--help` 확인 및 ZIP 내부 EXE와 원본의 SHA256 일치 확인.

이번 릴리즈 준비에서 실제 데몬 조회 및 TUI 수동 조작은 재실행하지 않았습니다. 기존 실제 PTY 관측 결과와 모의 회귀의 구분은 `docs/CURRENT_IMPLEMENTATION.md`에 기록되어 있습니다. 실환경 새 세션 삽입, 여러 서버 이력 페이지 이동, 장시간 부하 및 모든 터미널 테마·폰트는 미검증입니다. 과거 Stored 0 vs Loaded 2 원인은 미해결입니다.

기존 읽기 전용 API·CLI 계약과 선택 저장 정책을 유지합니다. 새 RPC 메서드나 요청·응답 필드 변경은 없습니다.

전체 변경 비교: https://github.com/nt-jk/codex_monitor/compare/v.0.3.0...v0.3.1
