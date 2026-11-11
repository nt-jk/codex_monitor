# 현재 구현 — 2026-11-11

이 코드는 `docs/handoff/codex_monitor_project_v3.md`를 명세로 삼아 새로 작성한 `codex-session-probe` v0.2.0이다. 이전 프로토타입의 소스나 요청 파라미터를 복구한 것이 아니다.

## 구성과 동작

| 파일 | 역할 |
|---|---|
| `src/main.rs` | `info`, `list --scope loaded/stored --range today/7d/1mo/all [--json]`, `tui`; 명령 생략 시 TUI |
| `src/client.rs` | UDS → WebSocket → initialize/initialized, 조회 허용 목록, 응답 검증, 페이지네이션 |
| `src/windows.rs` | 커널이 반환한 소켓 상대 PID의 사용자 SID·비관리자 토큰 확인, 뷰어 저장 디렉터리의 사용자 전용 DACL |
| `src/model.rs` | 상태 매핑, Asia/Seoul 달력 날짜 필터, 화면 제어문자 정리 |
| `src/selection.rs` | 선택 ID·라벨·필터 JSON, 스키마 검증, 동기화 후 임시 파일의 원자적 교체 |
| `src/tui.rs` | 선택 화면/모니터 화면, 백그라운드 조회, 오류·마지막 성공 시각·오래된 데이터 표시 |

TUI 후보는 Loaded 목록이다. Stored 검색은 명시적인 CLI 명령으로만 수행한다. 선택 화면은 Loaded ID와 저장된 선택 ID의 합집합을 조회하고, 모니터 화면은 선택 ID만 조회한다. 조회 완료 후 5초마다 갱신한다. 새 ID를 발견해도 자동으로 선택하지 않는다. JSON의 별칭은 저장·복원하지만 별칭 편집 UI와 제목 검색은 아직 없다.

날짜는 `createdAt`을 사용한다. Today는 서울 자정부터 현재까지, 7d는 오늘 포함 7개 달력 날짜, 1mo는 달력상 한 달 전 자정부터 현재까지다. 월말은 해당 월의 마지막 날짜로 제한한다. All에는 날짜 제한이 없다. 목록 필터를 바꿔도 선택은 보존한다. 메타데이터 조회 실패로 날짜를 알 수 없는 후보는 오류를 보여주기 위해 남긴다.

선택 JSON은 `%LOCALAPPDATA%\CodexSessionMonitor\selected-threads.json`에 저장한다. 파일이 없으면 빈 선택으로 시작하며, 사용자가 선택/필터를 변경할 때만 쓴다. 깨진 JSON, 알 수 없는 스키마, 중복 ID는 시작 오류로 처리하고 원문을 덮어쓰지 않는다. 저장 실패는 화면에 표시하고 메모리 선택을 유지한다. CODEX_HOME 또는 기본 `.codex` 아래로 저장 경로가 해석되면 거부한다. Windows 디렉터리 DACL은 현재 사용자 전용으로 설정하며 자식 파일에 상속한다.

## 서버 요청 계약

| 메서드 | 요청 필드 | 사용 응답 | 예외/부작용 경계 |
|---|---|---|---|
| `initialize` | `clientInfo{name,title,version}`, `capabilities{experimentalApi:false}` | `userAgent`, `platformFamily`, `platformOs`, `codexHome` | 연결당 한 번, 이후 `initialized` 알림. 서버 연결 상태를 설정하나 Thread를 시작하지 않음 |
| `thread/loaded/list` | `limit:100`, 후속 페이지의 `cursor` | `data:ThreadId[]`, `nextCursor` | 메모리 내 ID 조회. PID/터미널 창 목록으로 해석하지 않음 |
| `thread/read` | `threadId`, `includeTurns:false` | `thread.id`, `createdAt`, `status`, `name`, `preview`, `cwd`, `source`, 선택적 `parentThreadId` | 응답 ID 불일치/필드 오류 거부. 재개·구독 API 호출 없음. 실패하면 과거 상태를 현재 상태로 표시하지 않음 |
| `thread/list` | `useStateDbOnly:true`, `limit:100`, `sortKey:"created_at"`, `modelProviders:[]`, 후속 `cursor` | `data:Thread[]`, `nextCursor` | DB-only 필드를 필수 검사. 실패 시 일반 scan-and-repair 조회로 폴백하지 않음. source/archived/cwd는 서버 기본값을 사용하므로 전체 세션 포함을 주장하지 않음 |

이 네 요청 이외는 클라이언트 내부에서 거부한다. `initialized`는 핸드셰이크 알림이다. 서버가 승인/도구 호출 등 요청을 보내면 응답/승인하지 않고 해당 조회를 실패 처리한다. JSON 파싱 오류, API error, 소켓 종료, 중복/빈 커서, 1,000페이지 초과는 오류이며 빈 목록으로 바꾸지 않는다. 소켓 읽기/쓰기 제한은 각 5초, 응답 루프의 경과 제한은 10초다. 반복 수신 시 마지막 블로킹 읽기만큼 경과 제한을 초과할 수 있다. 소켓 연결은 운영체제의 로컬 연결 실패 처리를 따르며 별도 connect 타이머는 없다.

Codex 내부 파일을 직접 열거나 수정하는 코드는 없다. 서버 자체의 모든 내부 부작용을 파일 감사로 검증한 것은 아니다. 조회 API라는 이유만으로 내부 파일 무변경을 단정하지 않는다. 프로세스를 실행/종료하거나 데몬을 재시작하는 코드도 없다. 종료는 뷰어의 연결만 닫는다.

## 버전 근거

상태 매핑은 기존 규칙대로 0.167.0을 기준으로 한다. 새 구현의 실제 `info` 응답에서는 **0.167.1**이 관측됐다. 공식 태그 `rust-v0.167.0`과 `rust-v0.167.1`의 아래 파일들을 내려받아 SHA-256이 각각 동일함을 확인한 후 두 버전을 허용했다. 그 외 버전은 `info`만 허용하고 목록 조회는 명시적으로 거부한다.

- `codex-rs/app-server-client/src/remote.rs`
- `codex-rs/uds/src/windows_peer.rs`
- `codex-rs/app-server-protocol/src/protocol/v2/thread.rs`
- `codex-rs/tui/src/app/agents_overview_view.rs`

출처: [공식 App Server 문서](https://learn.chatgpt.com/docs/app-server), [0.167.1 연결 코드](https://github.com/openai/codex/blob/rust-v0.167.1/codex-rs/app-server-client/src/remote.rs), [0.167.1 요청 정의](https://github.com/openai/codex/blob/rust-v0.167.1/codex-rs/app-server-protocol/src/protocol/v2/thread.rs), [0.167.0 상태 매핑](https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/tui/src/app/agents_overview_view.rs).

## 실행 검증

- `cargo test --locked`: **10개 통과**, 실패 0개. 상태/날짜/선택 저장 및 모의 WebSocket 서버 테스트. 실제 대화 ID를 테스트 상수로 사용하지 않는다.
- `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`: 모두 통과.
- `cargo build --release --locked`: Windows MSVC 릴리스 빌드 성공.
- `.\target\release\codex-session-probe.exe info`: 실제 기존 데몬 0.167.1 연결 성공. Windows 동일 사용자·비관리자 상대 검사 통과. 세션 목록 요청 없음.
- `.\target\release\codex-session-probe.exe list --scope loaded`: 실제 2개 수신, 두 상태 모두 Working.
- `.\target\release\codex-session-probe.exe list --range today`: DB-only Stored Today 실제 10개 수신.
- 최종 릴리스 EXE를 `Start-Process ... -ArgumentList tui -WindowStyle Normal`로 실행했다. 새 뷰어 프로세스가 종료되지 않고 실행 중임을 확인했다. UI 화면·키 입력 검증과는 구분한다.
- 사용자가 실행된 TUI를 직접 확인하고 정상 실행을 확인했다. 세부 키 입력·복원·장애 시나리오 전체를 검증했다는 의미는 아니다.

**이전 `Stored 0 vs Loaded 2` 원인은 여전히 미해결이다.** 새 코드·다른 시점·0.167.1에서 10개가 반환되었다는 관측으로 과거 문제가 해결됐다고 판단하지 않는다.

처음 테스트 시 Windows 앱 제어 정책이 의존성 빌드 실행 파일을 차단했으나, 사용자의 재시도 지시 후 빌드/테스트가 가능했다. 구현 과정에서 Windows 보호 설정을 변경하거나 우회하지 않았다.

## 미검증/후속

- 실제 터미널 TUI 화면과 키 입력의 종합 검증: 자동화 도구의 PTY 생성이 액세스 거부로 실패했다. CLI 실행과 모의 테스트 결과와 구분한다.
- 실제 세션을 선택한 상태에서 종료·재실행·필터 변경·연결 해제/복구의 사용자 시나리오.
- Windows 상대 사용자 불일치·관리자 토큰·소켓 위장에 대한 부정 테스트.
- 서버 조회 전후 Codex 내부 파일 무변경 감사, 동시 CLI 작업 부하 측정.
- 이벤트 구독, 검색 UI, 별칭 편집, Stored 후보 선택은 미구현. 현재는 Loaded 후보 선택과 5초 폴링이다.

빌드 산출물과 공식 소스 확인용 임시 다운로드는 기존 `.gitignore`의 `target/` 아래에만 생성한다. Cargo.lock은 앱의 재현 가능한 의존성 선택을 위해 추적 대상이다.
