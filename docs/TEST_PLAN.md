# 검증 계획 (Windows / Codex daemon 0.167.0)

## 상세 펼침과 포커스 배경

- Enter로 상세를 펼친 상태와 접힌 상태 모두, 포커스된 세션의 기본 목록 한 줄만 회색 배경이어야 한다. Thread ID/Context/상세/줄바꿈된 상세는 기본 배경을 유지한다.
- 한·영에서 첫 세션과 다음 세션으로 포커스를 옮겨 확인한다. 방향키 이동과 스크롤은 상세 줄이 아닌 세션 단위이며 기존 펼침 동작을 유지한다. 체크·상태·Context 전경색도 보존한다.

## 주간 한도 및 컨텍스트 회귀 기준

- 세션 기록 보완: 데몬이 반환한 path 하나만 읽고 session_meta ID/파일명/저장 범위를 검증한다. 동시 writer, 미완성 마지막 줄, null/음수/형식 오류, 파일 무변경, 끝부분 1 MiB 범위를 시험한다. 양 언어의 출처/기록 시각도 확인한다.
- 기본 테스트는 실제 Codex 데몬이나 실제 기록 파일을 읽지 않는다. 선택 실행인 `cargo test --locked tui::tests::real_readonly_context_snapshots -- --ignored --nocapture`는 기존 데몬의 Loaded 목록과 실제 TUI worker로 기록 스냅샷을 읽으며 데몬을 생성/재시작하지 않는다. 기본 실행에서는 ignored이다.
- 주간 창이 primary/secondary 어느 쪽에 있든 기간 10080분으로 식별. 멀티 버킷, null/미제공, API 오류/잘못된 응답, 음수 사용률, 100% 초과 사용률을 구분한다.
- 오래된 응답/초기화 시각 경과 시 이전 잔여 %를 현재 값으로 보여주지 않는다. 한국어·영어의 잔여 비율과 KST 시각을 확인한다.
- 느린 주간 조회 중에도 별도 연결의 세션 상태 조회가 완료된다. 주간 오류 후 다음 요청에서 새 핸드셰이크와 정상 비율을 수신한다. 실제 데몬 중단은 하지 않는다.
- Thread별 토큰 알림 라우팅, 최신 스냅샷 교체, 다른 Thread 분리, 재연결/읽기 실패 후 이전 값 제거, 잘못된 알림 무시를 확인한다.
- 컨텍스트 한도/최근 요청 토큰과 누적 토큰을 혼동하지 않는다. 알림 없음은 미수신이며 0으로 대체하지 않는다. 양 언어의 상세 렌더링을 확인한다.
- 허용 목록에서 세션 변경/승인/계정 변경/한도 reset API 및 includeTurns:true를 차단한다. info/list CLI 결과·포터블 저장 회귀는 유지한다.

## 연결 단절/복구 모의 테스트 (2026-11-12)

`cargo test --locked tui::tests -- --nocapture`로 실행한다. `src/tui/tests.rs`는 실제 TUI의 백그라운드 worker와 `Client::connect`를 그대로 사용하되, `target/portable-tests/<임의값>/mock.sock`에 테스트 전용 UDS/WebSocket 서버를 연다. 기본 소켓 탐색은 사용하지 않으며 실제 Codex 데몬과 연결·중단·재시작하지 않는다. Windows에서는 실제 클라이언트의 상대 사용자/비관리자 토큰 검증도 통과해야 한다.

| 모의 조건 | 검증 결과 |
|---|---|
| 최초 접속 시 소켓 없음 → 테스트 서버 시작 | 오류 업데이트 후 다음 조회 성공 |
| Loaded 목록 조회 중 WebSocket Close | 전체 조회 오류 후 새 initialize/initialized 및 목록/상태 재조회 성공 |
| 선택 스레드 조회 중 WebSocket Close | 해당 행 오류 후 재접속, Working → Ready 수신 |
| Close 프레임 없이 소켓 종료 | 해당 행 오류 후 재접속, Working → Ready 수신 |
| 응답을 보내지 않고 연결 유지 | 운영 코드의 5초 읽기 타임아웃 후 재접속, Working → Ready 수신 |

모든 서버 요청을 예상 메서드와 대조하고 `thread/read`의 `threadId`/`includeTurns:false`를 검사한다. 모니터 모드 복구는 후보 목록 조회를 하지 않는지도 확인한다. 오류를 빈 성공/이전 Working 상태로 바꾸지 않고 worker가 다음 조회를 처리하는지 확인한다. 테스트는 UI 루프 대신 조회 채널로 다음 폴링을 주입하므로 자동 폴링의 실제 5초 간격 및 화면 렌더링까지 시험한 것은 아니다.

## 진단 로그 회귀 기준 (2026-11-12)

- 전체 저장 정책: EXE 옆 `data/selected-threads.json`과 `logs/`만 사용. 실행 파일 복사본을 다른 CWD에서 실행하고 가짜 AppData/로밍/CODEX_HOME에 파일이 생성되지 않으며 이전 선택 JSON도 읽거나 덮어쓰지 않는지 통합 테스트.
- 선택 JSON의 임시 파일은 `data/` 안에서 생성/교체하며 폴더 권한 변경 코드 없음. 테스트 자체의 임시 폴더도 `target/portable-tests/` 사용.

- 실행 파일 옆 `logs/` 기준 저장, 작업 폴더 독립성 확인.
- 작은 제한값으로 회전·최근 5개 보존·JSONL 유효성·다른 파일 보존 검사.
- `logs` 자리에 파일이 존재하는 실패 조건에서 우회 저장 없이 원래 파일 보존.
- 오류 요약에 오류 원문을 포함하지 않는지 확인.
- 기존 상태/선택/API 허용 목록 테스트와 fmt/Clippy/릴리스 빌드 유지.
- 실제 데몬을 중단하지 않고 존재하지 않는 테스트 소켓으로 연결 실패 로그 확인.
- 실제 TUI footer 표시, panic, 디스크 가득 참 및 장시간 동시 실행은 별도 실사용 확인 대상.

## 현재 확인 수준

| 확인 항목 | 상태 |
|---|---|
| Windows UDS 접속 · `info` | **실기기 통과** |
| `list --scope loaded`에서 2개 ID/상태 수신 | **실기기 통과** |
| `list --range today` Stored 목록 | **0개 관측**, 정상/오류 판단 보류 |
| 저장 JSON 선택 복원 | **미검증** |
| TUI 선택·모니터 기능 | **미구현/미검증** |
| 데몬 변경 알림 / 대기 플래그 | **미검증** |
| 내부 DB/파일 무변경 | **프로그램 의도**, 파일 수준의 부작용 검증 아직 미실시 |

## 테스트 매트릭스

| ID | 조건/행동 | 기대 결과 |
|---|---|---|
| TC-01 | 데몬 실행 중 `info` | 버전·소켓 반환, 앱 서버 재시작 없음 |
| TC-02 | 데몬 실행 중 `list --scope loaded` | 세션 ID, 원본 상태 반환 |
| TC-03 | `activeFlags=[]` | Working |
| TC-04 | `activeFlags=[waitingOnApproval]` | Needs input · 승인 대기 |
| TC-05 | `activeFlags=[waitingOnUserInput]` | Needs input · 입력 대기 |
| TC-06 | `idle` | Ready |
| TC-07 | 일반 스레드 `systemError` | Error |
| TC-08 | 서브에이전트 `systemError` | Inactive |
| TC-09 | `notLoaded` | Inactive |
| TC-10 | 필터 오늘 ↔ 7일 ↔ 1개월 ↔ 전체 | 선택 ID는 변하지 않음 |
| TC-11 | 2개만 체크 후 모니터 | 정확히 선택한 2개만 출력 |
| TC-12 | 선택 저장 후 앱 재실행 | 선택 ID/라벨/필터 복원 |
| TC-13 | 선택된 세션이 목록에서 사라짐 | 체크 유지, 확인 불가 표시 |
| TC-14 | 서버 연결 끊기/복구 | 오류/재연결 표시, 실제 Codex 작업 영향 없음 |
| TC-15 | 읽기 API가 오류 반환 | `0건`과 API 오류 명확히 구분 |
| TC-16 | 새로운 세션 생성 | 후보 목록 갱신 가능, 모니터 자동 추가 없음 |
| TC-17 | 복수 CLI 작업 중 뷰어 종료 | Codex 작업 계속 진행 |
| TC-18 | 파일/프로세스 감사 | Codex DB·설정·메모리·rollout 직접 쓰기/변경 API 없음 |

## 모의 서버 테스트

- 실제 데몬과 분리된 mock JSON-RPC server로 유효/실패 응답을 주입.
- 테스트용 activeFlags 조합, malformed JSON, 페이지네이션, 타임아웃, 서버 오류, 소켓 분리 등 확인.
- 실제 사용자 대화 내용/토큰/경로를 테스트 로그에 보관하지 않는다.

## 실행 명령 (기존 프로젝트 기준)

```powershell
cargo fmt --check
cargo test
cargo build --release --locked
.\target\release\codex-session-probe.exe info
.\target\release\codex-session-probe.exe list --scope loaded
.\target\release\codex-session-probe.exe list --range today
```

프로토타입을 새 이름으로 바꾼 경우 실제 바이너리 이름을 먼저 확인한다. 테스트 자동화는 Codex CLI 데몬을 중단/재시작하지 않는다.

## 기존 Smart App Control 상황

- 처음 배포된 EXE가 애플리케이션 제어 정책에 의해 차단된 적이 있음.
- 이후 같은 PC에서 `info` 실행 성공. `citool.exe -lp` 결과 `VerifiedAndReputableDesktop`의 **현재 시행 중: true**, 평가 정책 `false` 확인.
- **어떤 조건으로 실행이 허용되었는지는 아직 불명확**. 빌드 성공과 실행 허용은 별개의 문제이며, 보안 기능을 임의로 변경하지 않는다.
## 초보 사용자 TUI 흐름 회귀 기준 (2026-11-12)

- 선택 0개 + Tab: 선택 화면 유지, Space로 선택 후 Tab 안내 표시.
- 선택 1개 이상 + Tab: 선택한 대상만 모니터에 표시. 다시 Tab으로 선택 화면 복귀.
- 양 화면 + Enter: 현재 세션의 Thread ID/상세를 다음 줄에 들여쓰기하여 펼침/접기. 기본 목록에는 숨기고 ▶/▼ 표시만 유지.
- 상세 펼침 후 방향키: 상세 줄을 건너뛰고 다음 세션으로 이동. 긴 상세/한글은 화면 폭에 맞춰 줄바꿈.
- 모니터 + Space: 선택/행 유지, Tab으로 대상 변경하는 방법 안내.
- Esc: 상세가 펼쳐져 있으면 접기만 하고, 없으면 선택 화면 복귀.
- 선택 화면에서만 f로 기간 변경. q 종료 후 저장된 대상 유지.
- 한국어/영어 화면별 안내 확인. 최신 PTY 검증 범위는 CURRENT_IMPLEMENTATION.md 참고.

## Context 기본 열 및 선택 체크 표시

- 양 언어에서 기본 열 순서는 대상/상태/제목/Context/갱신이다. 상세를 펼치지 않아도 Context를 표시하고 세션은 한 줄을 유지한다.
- 선택된 항목과 안내는 `[✓]`, 미선택은 `[ ]`. Space/Tab/Enter/Esc의 기존 의미를 유지한다.
- 주간 막대 10칸, Context 막대 7칸. 0/100% 및 Context 초록/노랑/빨강 경계를 확인한다.
- TestBackend 폭 118/100/80/60/50/32에서 Context 축약 및 우측 갱신 시각/펼침 기호 보존을 확인한다. 원본 수치가 없으면 0%로 만들지 않는다.
- opt-in `real_readonly_context_snapshots`는 상세 ID 없이 여러 Loaded ID를 한 번에 worker로 전달하고 기존 데몬/세션 기록에서 수치를 확인한다. 실제 데몬을 종료하거나 재시작하지 않는다.

### Context 축약과 모니터링 잠금 표시

- 기본은 `[██████░] 82%`, Enter 상세는 `82% left (149K used / 760K)`와 입력/출력/합계 및 출처/시각이다. 상세에 막대 문자가 중복되지 않으며 부족한 수치를 0으로 만들지 않는다.
- 한·영/118·100·80·60·50·32 폭에서 요약 한 줄과 갱신 열을 보존한다. 선택 화면 체크는 청록, 모니터 체크는 회색이며 포커스 행의 배경에서도 구분한다. 상태 색상은 그대로 유지한다.
- 모니터의 목록 제목과 기본 하단 안내에 대상 고정/Space·f 비활성/Tab 변경을 명시한다. Space/f/ㄹ을 눌러도 대상/필터/행은 유지하며 노란 안내를 표시한다. Tab으로 선택 화면에 돌아가면 Space/f가 다시 동작해야 한다.
