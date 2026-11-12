# Codex CLI 구현 계획 — 단계별 완료 기준

**2026-11-11 구현 상태:** 원본 없이 새 v0.2.0 CLI/TUI를 구현하고 테스트 10개, Clippy, 릴리스 빌드 및 실제 데몬 조회를 통과했다. 선택/저장/기간 필터/폴링 코드가 있으나 실제 TUI 키 입력 시나리오, 재연결·부하·파일 감사는 미검증이다. 따라서 아래 단계 전체가 완료된 것은 아니다. 상세 내용은 [CURRENT_IMPLEMENTATION.md](CURRENT_IMPLEMENTATION.md)를 참고한다.

## P0 — 기존 프로토타입 보존/검증

**목적**: 이미 동작한 CLI를 깨뜨리지 않고 정식 Rust 프로젝트로 시작.

- `Cargo.toml`, `Cargo.lock`, `src/`, 기존 테스트와 README를 확인한다. 버전·코드 구조를 기록한다.
- Rust/Windows MSVC, 데몬 0.167.0, UDS 연결 방식을 확인한다.
- `cargo fmt --check`, `cargo test`, `cargo build --release --locked`를 시행(오류 원인을 기록).
- `info`, `list --scope loaded`의 기존 성공 동작을 회귀 테스트한다.
- `list --range today`의 Stored=0을 *아직 버그 해결로 간주하지 않는다*.

**완료**: 기존 코드가 로컬에서 정상 컴파일·실행되고 실제 데몬 연결 성공을 재현. 실패하면 변경을 멈추고 원인을 분리한다.

## P1 — 공식 Status 매핑과 관측 CLI 강화

- 별도 프로젝션 모듈을 도입한다. `raw ThreadStatus + is_subagent` → `CodexAgentsStatus`.
- 기본 `active`와 대기 플래그를 구분, 시스템 오류/서브에이전트 예외 포함.
- 상태 원본/화면 라벨/마지막 업데이트 시각 구분.
- 기존 CLI 출력에 화면 Status와 선택적 디버그 플래그 표시.
- 상태 매핑을 단위 테스트: WaitingOnApproval / WaitingOnUserInput / Active / Idle / SystemError root/subagent / NotLoaded.

**완료**: 공식 0.167.0 소스와 Status 표기 일치; 기존 `info`와 loaded 조회 정상.

## P2 — Rust TUI + 선택 목록

- `ratatui` + `crossterm` 우선 검토 (공식 TUI에 사용).
- 키: `↑/↓` 세션 이동, `Space` 선택/해제, `Tab` 선택/모니터 전환, `Enter` 상세 펼침/접기, `Esc` 상세 접기 우선 후 선택 화면, `q` 종료.
- `SelectedThreads`는 `HashSet<ThreadId>` 기반으로 설계. 표시 필터와 독립.
- 실행 파일 옆 `data/selected-threads.json`을 load/save. 로그는 같은 실행 파일 옆 `logs/`에 저장. AppData/시스템 임시 폴더 폴백과 ACL 변경 없음. 잘못된 JSON에서는 읽기 오류를 표시하고 사용자 데이터를 묵살·덮어쓰지 않는다.
- 데몬 연결 실패 시 목록이 없어도 뷰어가 크래시하지 않는다.

**완료**: 사용자가 선택한 2개만 모니터에 표시; 재실행 후 정확히 복원; 새 세션은 자동 선택되지 않음.

## P3 — 날짜 필터 / Stored 조사

- `thread.createdAt`을 `Asia/Seoul` 달력 날짜로 계산.
- `today`, `7d`, `1mo`, `all`의 경계 테스트: 자정, 월말(예: 3/31 → 2/28 또는 2/29), 연말, 시간대 전환.
- 필터 밖 세션을 선택 유지하고 `필터 밖 선택 N개` 표시.
- `Stored Today = 0`의 실제 원인을 **원본 요청 파라미터·서버 응답**으로 조사.
- `useStateDbOnly` 경로의 지원 여부/오류 처리 확인. 안전하지 않은 fallback을 자동 사용하지 않는다.

**완료**: Loaded 및 Stored의 차이가 사용자에게 설명되며, 날짜 필터에 선택이 좌우되지 않음.

## P4 — 상태 모니터링 / 신뢰성

- 일관된 갱신 주기와 서버 과부하 방지 (필요한 세션만 최소 조회).
- 신규 이벤트/상태 동기화 시 재진입·중복 업데이트 방지.
- 실패 시 과거 상태를 현재 상태처럼 표시하지 않는다(`마지막 확인 HH:MM:SS`).
- 소켓 끊김·재연결·종료·CLI 중복 실행을 검증.
- 이벤트 구독 시 세션 수명에 영향이 없는지 측정하고 문서화.

**완료**: 여러 Codex CLI 세션이 동시에 작업하는 환경에서 UI 동작이 안정적이고, 뷰어를 종료해도 Codex 작업은 계속됨.

## 설계에서 제외할 항목

- TypeScript/JavaScript 화면, GUI 트레이, 알림 팝업, 작업 실행 제어, 자동 종료/재시작, 관리자 권한 요구, Smart App Control 끄기 등은 이번 범위 아님.
- 단순 조회를 위해 Codex DB·메모리·설정 파일을 수정하는 작업은 이번 범위 밖.

## Codex 리뷰 종료 조건

각 단계마다 **요구사항 → 코드 변경 → 단위 테스트 → 실제 데몬 회귀 테스트 → 안전성 검증**을 한 번에 정리한다. 기능 추가 없이 재리뷰만 반복하지 말고 미충족 조건이 없으면 단계를 종료한다.
