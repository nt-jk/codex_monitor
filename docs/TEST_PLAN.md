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

## 대기·활동 내용 미리보기 회귀 기준 (2026-11-13)

- 목표의 진행/일시 정지/막힘/사용·예산 한도/완료/알 수 없는 상태와 objective를 한·영에서 확인한다. Ready여도 목표 알림은 독립적으로 표시하며 cleared·30초 만료·메타데이터 오류 때 제거한다.
- 질문 요약에 미답변 title을 넣되 승인/입력 플래그와 중복하지 않는다. 실제 질문 본문이 없으면 CLI 확인을 안내한다. 답변 후 같은 Working 턴에서 제거되고 다른 미답변 질문은 유지되는 기존 회귀 시험을 보존한다.
- 진행 중 명령·MCP·동적 도구·파일의 대표 내용을 표시하고 완료된 항목·도구 arguments·실행 출력은 미리보기에 섞지 않는다. 여러 항목의 감지 개수와 대표 한 건을 구분한다.
- 재시도·동기 hook·자동 심사·MCP 준비 알림에서 실제 수신한 사유/서버명을 확인한다. 긴 한글·개행·탭·ESC는 한 줄의 제한된 미리보기로 표시하고 `…`로 생략한다. Enter 상세는 기존 길이 한도 안의 내용을 유지한다.
- TestBackend 60/80/120 폭, 한·영, 펼침/접힘에서 기본 상태·갱신 열·색·요약 한 줄·나머지 개수·상세 내용을 보존한다. 실제 Terminal의 시각 검증과 구분한다.
- opt-in live_additional_information은 기존 조회만 수행하고 항목 미리보기 종류 수·본문이 있는 목표 알림 수만 출력한다. 목표/질문/명령 본문을 출력·저장하거나 시험용 목표·질문·턴을 만들지 않는다.

## Claude Adapter 회귀 계획 — 미구현 (2026-11-13)

아래는 [통합 구현 계획](IMPLEMENTATION_PLAN.md#claude-code-관측-adapter-확장--검토-통합-2026-11-13)의 미래 검증 기준이다. 이번 문서 리뷰에서 구현·자동 테스트·Claude 실환경 검증을 수행했다는 뜻이 아니다. 현재 Codex의 시험 이력은 CURRENT_IMPLEMENTATION.md가 기준이다.

기본 시험은 합성 JSON과 테스트용 helper/서버만 사용하고 실제 제품 서비스·자격증명·저장 폴더에 접근하지 않는다. 실응답 fixture는 ID·경로·제목을 비식별화하고 원본 stdout/stderr를 로그에 보관하지 않는다. 테스트 산출물은 기존 target/ 아래에 두며 시험 중 생성한 뷰어 파일은 격리된 EXE 하위 data/logs에 둔다.

| ID | 조건 | 기대 결과 |
|---|---|---|
| C01 | Claude 미설치, 기본 실행 | 기존 Codex 정상, Claude 설치·probe·실행 시도 없음 |
| C02 | 명시적 활성화, 실행 파일 없음 | NotInstalled 표시, Codex 유지 |
| C03 | agents가 세션 JSON 대신 다른 출력 | Unsupported/InvalidResponse, 세션 목록으로 오인하지 않음 |
| C04 | 검증된 JSON `[]` | 정상 빈 결과, 저장 선택 유지 |
| C05 | exit 0 + 빈/손상 stdout | 조회 오류, 빈 배열과 구분 |
| C06 | 한 행 필수 필드 손상 | 명시적 partial 또는 전체 실패, 누락을 완전 snapshot으로 처리하지 않음 |
| C07 | 새 상태·추가 필드 | 상태는 Unknown, 추가 필드는 수용 |
| C08 | blocked·waitingFor | 사용자 개입과 가능한 사유 표시, 자동 승인 없음 |
| C09 | done이고 프로세스 정보 없음 | Ready와 생존 Unknown 분리 |
| C10 | stable ID 없는 interactive | 임시 행, 영속 선택 금지 |
| C11 | job 선택 후 UUID가 함께 관측됨 | 검증된 alias로 순서/별칭/선택 유지, 이중 행·선택 없음 |
| C12 | 두 제품/소스의 같은 문자열 ID | 상태·선택·대화·활동·usage·트리·포커스 분리 |
| C13 | Claude ms / Codex seconds | UTC/KST·자정·월말·윤년 처리 |
| C14 | 시작시각 누락/미래/범위 오류 | now 대입 금지, 미확인 수·날짜 의미 표시 |
| C15 | 지연·무한 stdout·stderr 폭주 | 실행·양쪽 pipe·정리 제한, helper 수거, UI/Codex 유지 |
| C16 | Claude 선택 N개 | poll 주기당 목록 명령 1회 |
| C17 | 실패·partial·행 누락 | 마지막 상태+관측 오류/미관측 표시, 종료/Inactive 추정 금지 |
| C18 | 이전 세대·다른 화면의 늦은 결과 | 복합 키/source/세대로 배제 |
| C19 | v1 → v2와 롤백 | 확인 후 원본 바이트 백업, 순서·별칭·필터·선택 보존, 원자 교체, 앱 종료 후 복원 |
| C20 | 손상 JSON·권한·디스크·외부 writer | 원본 보존, 미저장 알림, 다른 경로 fallback 없음 |
| C21 | 제품/날짜 필터·트리 접기·소스 장애 | 명시적 선택 불변, monitor의 다른 제품 선택을 숨기지 않음 |
| C22 | Claude 대화/Context/트리 미지원 | Unsupported/—와 사유, Codex로 fallback 금지 |
| C23 | ANSI/OSC·긴 한글/UTF-8·cwd | 제어문자 차단, 길이/폭 제한, 좁은 창·한/영 검증 |
| C24 | Supervisor 없음·조회 도중 종료 | 허용된 격리 환경에서 무시작 계약 확인, 미확인/위반 경로 차단 |
| C25 | 앱 종료·취소·poll 반복 | observer만 정리, 기존 서비스/작업 유지, helper·reader·핸들·메모리 누적 없음 |
| C26 | 서명/실행 차단 | 오류 보고, 보호 기능·실행 정책·ACL 변경 없음 |
| C27 | 기존 Codex 전체 회귀 | allowlist/필드 검증, CLI JSON, 모델/Effort, 한·영 키, 이력/사용량, 선택/저장/트리 유지 |
| C28 | 같은 진행 턴의 질문 → 답변 → 새 질문 | Working 유지 중 질문 기록 표시·답변 후 제거·새 질문만 표시, 승인 대기 독립 |
| C29 | 질문 후 답변 없이 작업 계속, CLI 질문창 잔존 | 플래그 없으면 한·영 모두 답변 미확인 기록으로 표시하고 대기로 확정/강조하지 않음. 후속 assistant 문장으로 완료 추정하지 않음. 입력 대기 플래그가 생기면 중복 없이 대기 표시 |
| C29 | 두 새 writer가 같은 fingerprint로 저장 시도 | 배타 잠금 안에서 검사/교체 직렬화, 한 writer 성공 뒤 다른 writer는 외부 변경 오류. 백업 덮어쓰기 없음 |
| C30 | helper 종료 후 다른 테스트 프로세스가 pipe 핸들 보유 | reader 취소·회수를 포함해 정리 제한 준수, 무제한 join/detach 누적·제품 PID 종료 없음 |
| C31 | AP0에서 안전한 경로를 확보하지 못함 | 지원 불가/미확인 기록만 갱신, AP1 이후 리팩터링·v2 이전·자동 활성화 없음 |
| C32 | socket/CLAUDE_CONFIG_DIR 등 소스 변경 | 저장 키를 다른 소스에 조용히 연결하지 않음, 명시적 바인딩·v1 매핑 확인 |

C28은 기존 activity/tests.rs의 페이지/중복/구형 답변 ID, 일부 질문 답변, 일반 문장·assistant 오인 방지, 잘못된 envelope/ID 한도, 완료·턴 교체·조회 오류/지연 조건을 포함한다. 모델 축약명·Effort 색상과 q/ㅂ·Esc·Ctrl+C 닫기/종료 계약도 C27에서 보존한다. metadata가 Active라는 이유만으로 모든 질문을 대기로 세거나, 대기 플래그가 없다는 이유로 현재 비동기 질문을 숨기지 않는다.

C29는 두 writer를 검사/교체 경합 지점에 동기화해 시험한다. 잠금에 참여하지 않는 구버전과의 동시 실행은 보호 범위가 아니며, fingerprint만으로 그 경합까지 해결했다고 보고하지 않는다. 백업 실패·잠금 실패·교체 실패·외부 수정 시 원본 바이트 보존도 확인한다.

구현 단계의 기본 명령은 `cargo fmt --check`, `cargo test --locked`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo build --release --locked`다. 기존 info/list의 실제 데몬 조회는 별도 수신 시험으로 보고한다. Claude live는 AP0에서 안전한 진단 경로와 opt-in 조건을 정한 뒤에만 수행한다. 기존 세션/서비스를 종료·재시작하거나 무단으로 새 턴/세션을 만들지 않는다.

보고는 **문서/스키마 대조 · 합성 fixture/모의 runner · 실제 JSON 수신 · 파일/프로세스 부작용 · 실제 TUI/종료 영향**으로 나눈다. 설치 버전·명령·기대/실제·지원 coverage와 미검증을 명시하며 이전 테스트 통과 숫자를 재실행 결과로 쓰지 않는다.
