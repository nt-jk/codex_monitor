# 새 Codex CLI 세션에 전달할 첫 요청 (복사해서 사용)

이 Rust 프로젝트는 **Codex Session Monitor**의 기존 프로토타입이다. 먼저 `AGENTS.md`, `README.md` 또는 `HANDOFF_README.md`, `docs/PROJECT_HANDOFF.md`, `docs/PROTOCOL_AND_STATUS.md`, `docs/REQUIREMENTS.md`, `docs/IMPLEMENTATION_PLAN.md`, `docs/TEST_PLAN.md`를 읽고 현재 코드를 검토해라.

## 프로젝트 목표

`codex agents` 목록에서 **내가 선택한 세션만 별도의 Rust TUI로 지속 모니터링**한다. 사용자 선택한 Thread ID와 날짜 필터(`오늘/7일/1개월/전체`)는 프로그램 소유 JSON 파일에 저장한다. Codex 데몬과 DB·설정·메모리에는 변경을 가하지 않는다.

## 검증된 현재 상태

- OS: Windows 11 / Rust MSVC / Visual Studio Community의 MSVC 툴체인.
- Codex App Server daemon **0.167.0**에 로컬 UDS/WebSocket으로 연결 성공.
- 기존 CLI `info` 성공.
- `list --scope loaded`에서 `idle`과 `active` 세션 **총 2개** 확인.
- `list --range today` (scope=Stored)가 **0개를 반환**. 이것은 오늘 생성된 세션이 없다는 뜻이 아니라 조회 경로/필터 이슈일 가능성이 있어 원인 분석 필요.
- `codex agents` UI의 상태 매핑은 0.167.0의 `agents_overview_view.rs`에서 확인할 수 있고 `docs/PROTOCOL_AND_STATUS.md`에 표기해 두었다.

## 첫 번째 작업 지시 — **계획/검증 우선, 기존 동작 보존**

1. **원본 소스 목록을 먼저 작성**: `Cargo.toml`, `Cargo.lock`, `src/*`, 테스트, 구현된 API 메서드를 읽고 현재 구현/미구현을 구분해 보고해라. 현재 패키지의 `reference/status_mapping.rs`는 **원본 코드가 아닌 참고용 신규 예시**다.
2. `cargo fmt --check`, `cargo test`, `cargo build --release --locked`로 현재 소스 상태를 검증하고, 기존 `info`·`loaded` 조회를 회귀 테스트하라.
3. **다음 구현 단계의 PLAN**을 작성하라: (a) 공식 `Status` 변환 모듈, (b) Rust TUI 선택 목록, (c) 선택 JSON persistence, (d) 기간 필터, (e) 상태 새로고침·에러 처리. 각 단계에 완료 기준과 테스트를 달아라.
4. 먼저 `Stored 0 vs Loaded 2`를 조회 요청 파라미터와 응답 처리 기준으로 진단해라. 이 분석을 위해 **DB를 직접 열어 수정하거나, 데몬/CLI를 중지·재시작하지 말 것**. 필요한 경우 읽기 전용 API로만 조사해라.
5. 사용자 동의 없는 대규모 리팩터링과 추가 기능을 자제해라. 처음에는 구현 계획·위험 요인·기존 코드 파악 결과를 보고하고 P1부터 단계적으로 진행해라.

## 금지 동작

- Codex 세션을 직접 변경하는 `thread/start`, `thread/resume`, `turn/start`, `turn/interrupt`, `thread/delete`, `thread/archive`, `thread/readState/update` 등 API 호출 금지.
- `~/.codex` 내부 DB·설정·메모리·rollout에 파일 쓰기/수정 금지. 직접 여는 구현보다 데몬 API를 우선.
- Codex App Server daemon 임의 시작·중지·재시작 금지.
- Smart App Control, Defender, 앱 제어 정책을 끄거나 우회하는 코드/스크립트 생성 금지.
- 설명 없는 `git commit` / `git push` 실행 금지.

## 완료 판단

원본의 `info`와 `loaded` 조회 유지, 공식 Status 정확히 출력, **선택한 세션만 TUI 모니터링**, 필터 변경 시 선택 유지, JSON 복원, 세션 삭제·재개 등 부작용 없음. 테스트 후 미해결 사항은 확정된 사실과 분리해서 보고할 것.
