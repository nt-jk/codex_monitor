# 현재 구현 — 2026-11-13

## 2026-11-16 — Codex 앱·VSCode 전용 서버 외부 관측 조사

### 후속 범위 확인 — VSCode·Codex 앱만 현재 TUI에 추가

Claude와 원격 수집은 이번 범위에서 제외한다. 다음 세 수준을 구분해야 한다.

1. **저장 이력을 후보 목록에 추가:** 기존 `Client::stored()`를 TUI 후보 조회에 연결하는 작은 확장으로 검토할 수 있다. 현재 TUI worker는 `loaded_ids()`와 명시적 선택만 조회한다. 실제 `.\target\release\codex-session-probe.exe list --scope stored --range today --json`은 성공했고 조회 시점 source 문자열 vscode 18개(active 1, idle 1, notLoaded 16)를 받았다. 이 중 어느 것이 실제 VSCode/앱 화면 세션인지는 대조하지 않았다. 두 제품이 같은 저장 영역을 쓰는지, 전체 이력 coverage도 미확인이다. 저장 목록 추가는 전용 서버의 실시간 상태 조회 해결과 다르다. `notLoaded`는 조회한 서버 기준으로 표시하고, 다른 서버에서 작업 중인 세션을 종료로 해석하지 않아야 한다.
2. **등록 세션의 활동 수집:** [공식 플러그인 패키징 문서](https://developers.openai.com/plugins/build/plugins#bundled-mcp-servers-and-lifecycle-hooks)는 수동 설치 Codex desktop 플러그인의 lifecycle hooks 지원을 명시한다. 같은 문서만으로 VSCode 지원을 보장할 수는 없다. 설치 버전의 [공통 session 초기화 코드](https://github.com/openai/codex/blob/rust-v0.169.0-alpha.11.1/codex-rs/core/src/session/session.rs)는 plugins_manager와 disabled_plugin_ids를 사용해 build_hooks_config를 만들고 Hooks::new에 Thread ID를 전달한다. 이는 공통 실행 기반의 정적 근거이며 두 UI의 설치/신뢰/이벤트 수신 실측은 아니다. 후보 구조는 제품별 Hook → 작은 Rust 전달기 → 로컬 메모리 수집기 → 기존 TUI다. producer/source 바인딩으로 출처를 식별하고 source 문자열 vscode만으로 앱/확장을 분류하지 않는다. 등록하지 않은 idle/과거 세션까지 발견한다고 약속하지 않는다.
3. **공식 현재 Status·대화·Context까지 동등 지원:** 소유 서버의 읽기 API 또는 동등한 완전 상태 관측 근거가 필요하다. 현재 stdio 전용 서버에는 기존 TUI의 외부 소켓 접속 경로가 확인되지 않았으며, Hook 몇 종류만으로 이를 대체할 수 없다. 따라서 2번이 성공해도 기존 모든 열의 동등 지원이 완료된 것은 아니다.

VSCode manifest의 `chatgpt.cliExecutable`은 개발 전용이며 일부 확장 기능이 정상 작동하지 않을 수 있다는 설명이 있다. 사용자 실행 파일 교체나 stdio wrapper를 간단한 정식 해결책으로 제안하지 않는다. 이번 확인에서는 설치/설정 변경·Hook 활성화·서버 재시작·실행 코드 수정이 없다. 추가 실제 시험은 기존 Stored DB-only 읽기 조회 한 번이며 Cargo 테스트는 재실행하지 않았다.

**결론:** 이 PC의 두 제품 서버는 stdio 연결로 실행된다. 현재 모니터가 사용하는 공용 제어 소켓에 연결하는 것만으로 두 서버의 전체 실시간 상태를 관찰할 수 있다고 보장할 수 없다. 별도 수집기·플러그인도 아직 검증된 해결책이 아니다.

### 실제 관측 및 정적 확인

- `Get-CimInstance Win32_Process`에서 공용 데몬 PID 28444(`app-server --listen unix:// ... --managed-daemon`), Codex 앱 서버 PID 20424, VSCode 확장 서버 PID 7228을 확인했다. PID는 이번 관측 식별용이며 Thread ID가 아니다. 두 전용 서버의 실행 인수에는 `--listen`이나 `proxy`가 없다.
- 앱/확장 바이너리에 각각 `--version`만 실행한 결과 둘 다 `0.169.0-alpha.11.1`이었다. 확장 바이너리의 `app-server --help`는 기본 transport를 `stdio://`로 명시한다. 서버를 새로 실행한 것은 아니다.
- 설치된 VSCode `out/extension.js`는 `app-server --analytics-default-enabled`를 `stdio:["pipe","pipe","pipe"]`로 spawn한다. Codex 앱 설치 패키지 `app.asar`의 `early-bootstrap-824-ffc2ffee98291049.js`도 같은 pipe 설정이다. 해당 앱 코드의 로컬 데몬 사용 분기는 `"win32" !== process.platform`을 요구하며 Windows에서는 stdio 분기로 간다. 설치 패키지는 읽기만 했고 AppData 사용자 상태·설정·로그는 열지 않았다.
- 해당 세 PID 대상으로 `Get-NetTCPConnection -State Listen`을 조회한 결과 TCP listener 행은 없었다. 이 결과만으로 모든 IPC·원격 경로의 부재를 증명하지는 않는다.
- `.\target\release\codex-session-probe.exe info` 및 `list --scope loaded --json`은 성공했다. 조회 시점 공용 데몬은 0.169.0, Loaded는 5개(source 문자열 vscode 2개, subAgent 3개)였다. 이 수는 전용 서버 coverage의 증거가 아니다. 이전 조회의 다른 건수와 섞지 않는다. `source:vscode`는 연결한 서버 소유권이나 실제 화면 출처를 입증하지 않는다.
- 확장 바이너리의 `app-server proxy --help`는 실행 중 공용 제어 소켓으로 stdio를 전달하는 명령이다. 기존 stdio 전용 서버를 외부에 노출하는 기능이 아니다. proxy 자체는 실행하지 않았다.

### 공식 구현 대조 및 API 경계

- 설치 버전과 같은 [CLI 소스](https://github.com/openai/codex/blob/rust-v0.169.0-alpha.11.1/codex-rs/cli/src/main.rs)에서 일반 app-server는 선택한 transport로 서버를 실행하며, `proxy`는 별도 분기로 제어 소켓에 연결한다.
- 같은 버전의 [서버 소스](https://github.com/openai/codex/blob/rust-v0.169.0-alpha.11.1/codex-rs/app-server/src/lib.rs)는 Stdio, UnixSocket, WebSocket 분기를 구분한다. Stdio 분기가 별도 로컬 listener를 함께 여는 구조는 확인하지 못했다. 기존 stdio pipe를 다른 reader가 가로채는 방식은 사용하지 않는다.
- RPC 추가/변경은 없다. 기존 initialize/initialized, `thread/loaded/list {limit:100,cursor?}`의 data/nextCursor, `thread/read {threadId,includeTurns:false}`의 thread를 기존 Client로 조회했다. 오류를 빈 목록으로 바꾸거나 상태 변경 RPC를 호출하지 않았다. 기존 조회의 서버 내부 무변경을 이번 조사에서 새로 감사한 것은 아니다.

### 수집기·플러그인에 대한 판단

이전 1안/3안은 공용 데몬 API를 Codex 공식 Status의 기준으로 두고 Hook을 보조 활동으로 사용한다. 따라서 **그 설계 그대로는 공용 데몬에 로드되지 않은 앱/VSCode 세션의 정확한 Status 문제를 해결하지 못한다.** 공용 데몬 앞에 수집기만 추가해도 관측 범위가 늘지 않는다.

앱/VSCode 각각에서 공식 플러그인 Hook이 로드되고 안정 Thread ID와 관측 이벤트를 전달할 수 있다면, 등록한 세션의 활동을 공통 수집기로 모으는 방식은 후보가 된다. 그러나 [Hooks 문서](https://learn.chatgpt.com/docs/hooks)만으로 현재 두 surface의 패키지 로드·신뢰·이벤트 수신을 입증하지 못한다. Hook의 일부 활동으로 Ready/Working/Needs input을 확정하지 않는다. 무이벤트 idle 세션 발견, 이미 실행 중인 세션 적용, 입력/승인 대기 해제, 이벤트 유실 후 복구도 미검증이다. 먼저 양쪽 surface별 지원 검증이 필요하다.

### 검증 범위와 미실시

프로세스·TCP 목록, 설치 코드, 공식 소스, version/help 및 기존 읽기 전용 CLI 조회만 수행했다. 보조 Python socket 상대 PID 확인은 이 환경의 `socket.AF_UNIX` 미제공으로 실행되지 않았다. 커널 peer PID를 별도 확인했다고 주장하지 않는다. 서버 재시작/종료·제품 설정 쓰기·DB/rollout 직접 접근·플러그인 설치·Hook 시험·원격 접속은 하지 않았다. 실행 코드는 변경하지 않아 Cargo 회귀 시험은 재실행하지 않았다. 조사용 공식 소스 복사본은 기존 gitignore 대상 `target/server-access-research/`에만 뒀다. 과거 Stored 0 vs Loaded 2는 여전히 미해결이다.

## 2026-11-16 Claude Adapter 선행 정리 1차

- 문서의 Claude 선택 저장/복원·v1/v2 이전 제안을 폐기하고 메모리 선택·기본 로그 off 계약으로 정리했다. 공통화는 AP0 관측 가능성 확인 이후다.
- 목록/계정 폴링 예약을 내부 Schedule로 분리했다. 조회 중 r(한국어 대응 입력 포함)·Tab/Esc 예약은 한 건으로 합쳐 응답 완료 후 다음 UI 반복에서 최신 화면의 Query로 전송한다. 정상 주기 5초/60초는 유지한다. 대화 화면의 busy 중 r 무시 계약은 그대로다.
- 선택 화면은 기간 필터를 통과한 Loaded 후보에 Loaded에서 사라진 명시적 선택을 더한다. 누락 선택은 기간 밖이라도 표시하고 Space로 해제할 수 있다. Selection::remove(id)는 메타데이터 없이 해당 ID만 메모리에서 제거하며 없는 ID는 무시한다. 모니터의 Space 잠금·새 세션 자동 선택 금지·재실행 초기화는 유지한다.
- 새 RPC는 없다. 기존 Query/Update와 요청·응답 필드, allowlist, 오류 전파, Codex CLI JSON은 변경하지 않았다. 예약 및 선택 조작 자체는 네트워크/파일에 쓰지 않는다. 후속 조회는 기존 조회 메서드만 사용한다.
- 실행: `cargo run --locked -- tui` (개발 로그가 필요할 때만 `--debug-logs` 추가).
- 검증: `cargo test --locked` **103 passed, 4 ignored**, `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `git diff --check` 통과. 새 시험은 5초/60초 지연 중 중복 예약 합치기와 후속 주기, 누락 선택의 후보·그룹 표시·메타데이터 없는 해제다.
- 미검증/남은 작업: 실제 터미널 키 조작, 실제 데몬 부작용 감사, 기존 장시간 시험의 추가 API/Context 오류 원인·재현 및 분류 보완, Claude AP0, worker/공통 모델/복합 키/캐시 수명 분리. Claude 명령은 실행하지 않았다. 기존 Stored 0 vs Loaded 2는 미해결이다.


## 2026-11-16 — 그룹 사용 조건 10분 추적

사용자가 그룹 보기를 켰다고 알린 실행본을 14:46:42~14:56:43 KST, 601.06초 동안 추적했다. 대상은 `D:\GIT_HUB\codex-session-probe.exe --debug-logs`(PID 2108)이며 시작 로그의 버전은 **0.3.1**이다. SHA-256은 `5585452044285a1296ae66ea339f671cf362b2b837208e342349dfaa65f6629f`로 0.4.0 배포 EXE와 다르다. 이 결과를 0.4.0 배포본의 검증으로 해석하지 않는다.

- 실행 명령: `python target/track_user_group.py`. 2초 간격으로 자원 표본 300개를 수집하고, 명시적으로 활성화된 해당 PID의 진단 로그를 읽었다. 시험 도구·집계·보고서는 무시된 `target/user-group-track-20261116-144642/` 등에만 보관했다.
- API 요청 1,044건과 갱신 116회 모두 성공했다. 매 갱신의 읽기 행 수는 4였다. 요청은 `thread/loaded/list` 116건, `thread/read` 464건, `thread/turns/list` 305건, `thread/items/list` 69건, `thread/queue/list` 80건, `account/rateLimits/read` 10건이었다.
- 요청 지연 중앙값 1ms, p95 2ms, 최대 507ms이며 갱신 최대 시간은 12ms였다. panic·refresh_failed 및 실패 이벤트는 없었다.
- RSS는 10.26→12.00MiB(범위 10.26~12.16MiB), Private 메모리는 3.54→5.62MiB였다. 핸들은 102→102(범위 101~102), 스레드는 6→6이며 CPU 누적 증가량은 2.359초였다. 10분 관측만으로 메모리 누수 유무를 확정하지 않는다.
- 사용자 화면 입력, 사용자 뷰어·데몬·다른 CLI 종료/재시작은 하지 않았다. 추적 종료 시에도 사용자 뷰어는 실행 중이었다. 원본 로그는 읽기만 수행했다.

**별도 0.4.0 배포 EXE 시험:** `python target/soak_v040.py`로 배포본과 해시가 같은 격리 복사본을 로그 off/on 각각 10분 실행하고, 선택·화면 전환·도움말·스크롤·크기 변경을 반복했다. 시험 복사본만 Ctrl+C로 종료했다. on 실행에서 갱신 120회는 모두 성공했으나 요청 798건 중 추가 정보 API 오류 15건을 수신했다(`thread/turns/list` 12건: -32600, `thread/queue/list` 3건: -32600 2건/-32603 1건). `context_read_failed`도 9건 기록됐다. 전체 요청 성공을 요구한 도구의 assertion이 실패해 **전체 통과로 판정하지 않는다**. 진단 분류만으로 원인은 확정할 수 없으며 후속 재현 조사가 필요하다. off 실행의 logs 미생성 및 off/on의 data 미생성은 확인했다. 집계는 `target/soak-v0.4.0-20261116-144036/observed-summary.json`에 남겼다.

**미검증:** 사용자 실행본의 그룹 활성화는 사용자 확인 기준이다. 그룹 전환 로그 이벤트가 없어 실제 그룹 화면·렌더링은 직접 검증하지 않았다. 연결 단절/복구, 전체 파일 쓰기 감사, 10분 초과 안정성도 미검증이다. API 메서드·요청/응답 필드·예외 처리 및 실행 코드는 변경하지 않았다. 과거 Stored 0 vs Loaded 2 원인은 계속 미해결이다.

### 2026-11-16 개발 로그 옵션 사용자 재빌드 검증

사용자가 빌드한 기본 경로 `target/release/codex-session-probe.exe`(14:28:53 KST, 2,874,880 bytes, SHA-256 `598A6B30D06D98D12EAA81EF9E48E153D36F4C50090CA2A9445D94B60331EB48`)의 새 옵션을 검증했다. 이전 파일 잠금 이후 기본 release 경로에도 수정본이 준비됐다.

- `python target/verify_release_logs.py`: 해시가 같은 격리 복사본으로 실제 기존 데몬과 Windows ConPTY에서 TUI 3회(off/on/기존 로그 7개가 있는 off) 및 각 info/Loaded JSON 조회 성공. 기본 off에서 로그 미생성, 기존 off에서 원래 바이트/개수 보존, on에서 두 차례 이상 정상 폴링/API/필터/종료 이벤트 기록, data 미생성을 확인했다. logs 자리에 일반 파일이 있는 조건도 off/on 각각 실제 info 성공과 오류 안내 차이/원본 보존을 통과했다. 검증 종료 후 원본 EXE 해시는 동일하다. 원본 EXE 자체의 info/Loaded JSON 조회도 성공했다.
- `cargo test --locked`: 101 통과, 실패 0, 별도 실행용 4 ignored.
- 기존 데몬/CLI는 종료·재시작하지 않았다. 시험 산출물은 무시된 target 아래에만 생성했다. 장시간 실행/디스크 가득 참은 미검증이다.
- 개발자 실행: `.\target\release\codex-session-probe.exe --debug-logs`. 옵션을 생략하면 기본 파일 로그 꺼짐이다.


## 2026-11-16 — 개발 로그 opt-in (현재 기준)

파일 진단 로그는 기본 꺼짐이다. 전역 bool 인수 `--debug-logs`를 명시할 때만 `logging::init(true)`로 기존 JSONL 기록/회전/보존 정책과 panic 위치 기록 훅을 활성화한다. 옵션이 없으면 경로 검증·logs 생성·기존 파일 접근·보존 개수 정리를 수행하지 않고 오류로 표시하지도 않는다. TUI/info/list 및 기본 TUI 실행에 공통 적용하며 서브명령 앞뒤에 사용할 수 있다. 한·영 CLI/화면 도움말과 README에 옵션/기본값을 반영했다. 기존 data 저장 제거 정책은 유지한다.

API 메서드·요청/응답 필드와 조회 예외 처리는 변경하지 않았다. 옵션은 로거만 제어하며 실제 폴링 간격과 UI 조회를 바꾸지 않는다. 활성화 후 로그 저장 실패는 기존 LOGGING DISABLED 안내와 폴백 없는 동작을 유지한다. 본문/제목/전체 응답은 계속 기록하지 않는다.

검증:
- `cargo test --locked`: 101 통과, 실패 0, opt-in 4 ignored. 새 CLI 인수 기본값/전역 위치 검사, 실제 CLI 복사본에서 기본 미생성·기존 7개 로그의 바이트/개수 보존, 명시 활성화 시 이벤트 기록, logs 경로 충돌의 off/on 차이를 포함한다.
- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`: 통과.
- 기본 release 빌드는 기존 EXE 잠금으로 실패. 기존 프로세스를 종료하지 않고 `cargo build --release --locked --target-dir target/build-debug-logs` 성공. 새 EXE는 `.\target\build-debug-logs\release\codex-session-probe.exe`이며 기존 기본 release EXE는 교체하지 못했다.
- `python target/verify_debug_logs.py`: 새 릴리스 격리 복사본과 Windows ConPTY에서 기본 off/명시 on/기존 logs가 있는 off의 실제 TUI 3회 및 각 info/Loaded JSON 조회를 확인했다. 활성화한 경우 두 번 이상의 성공 폴링과 필터 변경/종료 이벤트 기록, 비활성 두 조건의 파일 바이트/개수 무변경, data 미생성을 검증한다. 시험 도구/복사본은 무시된 target 아래에만 둔다.
- 미검증: 장시간 부하·디스크 가득 참·모든 터미널/IME 조합. 실제 데몬/기존 CLI를 종료하거나 재시작하지 않았다.

개발자 실행: `.\target\build-debug-logs\release\codex-session-probe.exe --debug-logs`. 일반 실행은 같은 EXE에서 옵션을 생략한다. 기본 release EXE를 사용하려면 실행 중 뷰어를 사용자가 닫은 뒤 다시 빌드해야 한다.


### 2026-11-16 사용자 재빌드 검증

사용자가 다시 빌드한 `target/release/codex-session-probe.exe`(수정 시각 14:16:10 KST, 2,871,296 bytes, SHA-256 `8AB13EFBA756EF73A31B9263857CF79A1DE38F173F113F4379316B6D99623578`)를 검증했다. 아래 이전 파일 잠금 기록 이후 기본 release 경로에도 수정본이 준비된 상태다.

- `python target/verify_user_build.py`: 원본과 SHA-256이 같은 격리 복사본에서 실제 기존 데몬에 읽기 전용 연결. data 없음/손상 JSON/data 경로 일반 파일의 3조건 × TUI 2회(총 6회) 모두 통과. Space 선택, Tab 모니터 전환, 모니터에서 선택/필터 잠금, f/한국어 두벌식 필터 전환, q/한국어 두벌식 종료, 재실행 빈 선택·전체 기간 초기화, data 미생성 및 기존 바이트 보존을 확인했다. info/Loaded JSON 목록/도움말/잘못된 인자/없는 소켓과 로그 경로가 일반 파일인 오류 조건도 통과했다. 원본 EXE 해시는 시험 종료 후에도 동일하다.
- `cargo test --locked`: 98 통과, 0 실패, opt-in 4 ignored. 장시간 실행·디스크 가득 참은 이번에도 미검증이다. 시험 도구와 복사본은 무시된 target 아래에만 생성했다. 기존 데몬/CLI 프로세스는 종료·재시작하지 않았다.
- 실행: `.\target\release\codex-session-probe.exe`.


## 2026-11-16 — data 저장·복원 제거 (현재 기준)

사용자 요청에 따라 선택 목록의 디스크 저장·복원을 모두 제거했다. 아래 과거 기록의 선택 JSON/재실행 복원/저장 오류 설명은 이번 변경으로 대체한다.

- `Selection`은 Thread ID·선택 순서·선택 당시 표시 이름·기간 필터만 메모리에서 보유한다. 스키마/시간대 필드, serde 직렬화, `load`/`save`/`state_path`, 원자 교체 임시 파일을 제거했다. 매 실행마다 빈 선택·전체 기간으로 시작한다.
- `tui::run(socket)` / `run_with_language(socket, lang)`은 선택 경로를 받지 않고 `Selection::default()`로 시작한다. Space 선택/해제, f 및 한국어 두벌식 키의 필터 전환, Tab 모니터, 실행 중 필터 밖 선택 유지, 새 세션 자동 선택 금지는 보존했다.
- 저장 실패·불러오기 실패 안내와 `selection_loaded`/`selection_save` 로그를 제거했다. 도움말은 한·영으로 실행 중에만 선택/필터가 유지됨을 안내한다. 필터 변경 진단은 `filter_changed` 이벤트로 남긴다.
- 운영 저장 경로는 EXE 옆 `logs/`만 허용하며 `storage::directory("data")`는 오류다. 기존 data 폴더/JSON은 읽기·수정·이관·자동 삭제하지 않는다. `tempfile`은 테스트 전용 의존성으로 이동했다. 기존 전체 빌드 정리 도구의 data 보존은 구버전 사용자 파일 보호용으로만 유지하며 앱 저장 기능은 아니다.
- CLI 인자/출력과 App Server 메서드·요청/응답 필드는 변경하지 않았다. 선택/필터 조작은 메모리와 진단 로그만 변경한다. 데몬 상태 변경 API, DB/설정/rollout 쓰기, 데몬/기존 CLI 종료·재시작은 하지 않았다. 로그 경로 오류는 기존처럼 알리고 폴백 없이 계속 실행한다. 잘못된 기존 선택 JSON 때문에 실행을 차단하는 경로도 없어졌다.

### 실행 명령과 검증 결과

- `cargo fmt --check`: 통과.
- `cargo test --locked`: 98 통과(라이브러리 95 + CLI 1 + 통합 2), 실패 0, opt-in 실환경 테스트 4개 ignored. 선택 순서/필터/조회 누락/발견 시 보존, 새 실행 기본값, data 경로 거부, EXE 기준 logs만 생성, AppData/CWD 무변경, 모의 연결 단절/타임아웃 복구와 읽기 전용 API 검증 포함.
- `cargo clippy --locked --all-targets -- -D warnings`: 통과. 저장 로직 제거 후 남았던 Context import 경고를 수정했다.
- 기본 `cargo build --release --locked`: 기존 `target/release/codex-session-probe.exe` 파일 잠금으로 액세스 거부. 기존 프로세스를 종료하지 않고 `cargo build --release --locked --target-dir target/build-no-data`로 우회 빌드 성공.
- 새 실행 명령: `.\target\build-no-data\release\codex-session-probe.exe`. 기본 `target/release`의 잠긴 EXE는 새 코드로 교체되지 않았다.
- Windows ConPTY(pywinpty를 무시된 `target/test-tools`에 설치)에서 새 릴리스 복사본으로 실제 기존 데몬에 읽기 전용 연결했다. `python target/test_no_data_full.py` 통과: data 없음 / 손상된 기존 JSON / data 자리에 일반 파일의 3조건 × 각 2회 실행. Space 선택, f/한국어 두벌식 필터, Tab 전환, 모니터의 선택/필터 잠금, 도움말의 메모리 유지 안내, q/한국어 두벌식 종료, 재실행 시 선택 없음 및 All→Today 초기 필터를 확인했다. data 미생성 또는 원래 바이트 보존, selection_save/selection_loaded 미기록, EXE 옆 logs만 생성도 확인했다.
- `python target/test_no_data_cli.py` 통과: 도움말(0), 잘못된 인자(2), 실제 info(0), 실제 Loaded JSON 목록(0), 없는 소켓(1), logs 자리에 일반 파일이 있을 때 info 성공/LOGGING DISABLED/원본 보존/저장 폴백 없음. 시험 스크립트·복사본·로그는 무시된 target 아래에만 생성했다. 실제 대화 본문이나 전체 응답은 시험 결과 문서에 기록하지 않았다.
- UI 시험 장치의 초기 실패 두 건은 두 열 도움말의 터미널 출력 혼합과 필터 라벨 대소문자(`Today`) 가정 때문이었다. 한 열 터미널과 실제 표시 계약으로 시험을 수정한 뒤 3조건 모두 통과했다. 제품 동작 실패로 판단하지 않는다.

미검증: 장시간 동시 실행, 디스크 가득 참, 모든 IME/터미널 조합. opt-in 테스트 4개는 이번에 실행하지 않았으며 별도의 실제 CLI/TUI 조회 결과와 구분한다. 과거 Stored 0 vs Loaded 2 원인은 계속 미해결이다.


## 대기·활동 내용 미리보기

- 요구사항: 목록의 `목표 상태` 같은 종류명에 내용을 조금 붙여 질문·승인·여러 진행 사유를 바로 구분할 수 있게 한다.
- 구현: 목표 상태와 objective, 미답변 질문의 첫 제목, 종류별 대표 명령·MCP/도구 이름·파일 경로·이미지 설명, 실제 수신한 재시도/hook/자동 심사/MCP 준비 사유를 목록에 짧게 표시한다. 본문은 표시 폭 최대 36칸과 생략 기호로 제한하고 상세에는 필드당 1024자 한도 안의 내용을 유지한다. 승인/질문 본문이 없으면 원래 CLI 확인을 안내하며 요청 내용을 추정하지 않는다. 답변 후 질문 제거·턴 변경/조회 오류/만료 폐기와 기존 Status/키/CLI/선택 저장을 유지한다.
- 모의 검증: `cargo test --locked` 88개 통과(라이브러리 85, CLI 1, 통합 2), live 전용 4개 ignored. 새 시험 3개로 목표 상태/본문/삭제/만료, 명령·도구·파일과 출력/인수 제외, 이벤트 사유·긴 한글/제어문자/생략/상세를 확인했다. 기존 질문·답변 전이 및 TestBackend 60/80/120 폭의 한·영/펼침/접힘 회귀도 통과했다. `cargo fmt --all --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo build --release --locked` 통과.
- 실제 수신: 새 EXE의 info가 데몬 0.167.2에 연결됐고 Loaded 2개(당시 모두 active)를 수신했다. `cargo test --locked live_additional_information -- --ignored --nocapture`도 두 Thread의 추가 조회와 빈 서버 큐 수신에 성공했다. 당시 질문 감지 1/0개, 대표 항목 미리보기·본문이 있는 목표 알림은 모두 0개였다. 따라서 이번 실행으로 실제 목표 본문 표시까지 실측했다고 보고하지 않는다. 본문은 출력/저장하지 않았다.
- 실행: `.\target\release\codex-session-probe.exe`. 기존 소켓/읽기 요청만 사용하며 신규 RPC·목표 조회·목표 생성·답변 전송·세션/턴 변경·제품 파일 직접 접근·데몬/CLI 종료·재시작은 수행하지 않았다. 실제 Windows Terminal의 새 문구 화면과 다양한 실시간 이벤트 수신은 미검증이다.
- 후속 실제 EXE 검증: 새 릴리스 EXE 복사본을 `target/preview-verification-20261113-194122/`에서 PTY(80×24)로 실행해 기존 데몬의 실제 Working 세션 2개를 수신했다. 실행 중 자연 수신한 목표 알림의 상태와 objective가 목록의 짧은 문구 및 `…`로 표시됐고, Enter 상세에서는 같은 목표 내용이 여러 줄로 확장되는 것을 실제 출력에서 확인했다. 목표를 새로 만들거나 변경해 시험한 것이 아니다. 두 세션의 Space 선택·Tab 모니터 전환·방향키·Enter·q 상세 닫기·q 정상 종료(exit 0)와 종료 후 데몬 info 정상 응답도 확인했다. 선택/로그는 복사본 옆에만 생성했다. 앞의 목표 본문 미수신 기록은 최초 단발 조회의 결과이며 이번 지속 실행에서 실제 본문 표시까지 확인했다. 실제 질문/승인 동시 발생과 Windows Terminal의 색상 육안 검증은 여전히 별개다.

## Claude Adapter 명세 검토·통합 — 구현 미착수

- 기준: 현재 HEAD `98c547d` (`v0.2`). 전달 명세 기준 `38ac07c` 이후의 활동/질문 표시·모델 요약·대화 닫기·답변 반영까지 실제 코드와 대조했다.
- 반영: 기존 [구현 계획](IMPLEMENTATION_PLAN.md#claude-code-관측-adapter-확장--검토-통합-2026-11-13)에 아키텍처·복합 키·선택 v2·AP0~AP5, [프로토콜](PROTOCOL_AND_STATUS.md#claude-code-관측-계약--설계-2026-11-13)에 공식 조회 후보·필드·부작용·runner, [테스트 계획](TEST_PLAN.md#claude-adapter-회귀-계획--미구현-2026-11-13)에 C01~C32를 통합하고 단독 명세는 삭제했다.
- 리뷰 보완: `activity`와 질문 답변 반영의 보존 기준, fingerprint 검사만으로 막을 수 없는 동시 저장 경합과 배타 잠금, 관측 불가 시 AP0 종료 조건, 상속된 pipe의 reader 취소/정리 조건을 추가했다.
- 확인: Claude 공식 Agent view/CLI 문서의 조회 계약을 다시 열람했다. 이는 제품 문서 근거이며 설치된 Claude의 실제 지원이나 JSON/무시작/무변경 측정 결과가 아니다.
- 문서 검증: `git diff --check` 통과. Python 표준 라이브러리 검사로 변경 문서 5개의 내부 링크/앵커 15개, JSON 예시 1개, C01~C32의 연속성, 단독 명세 삭제와 참조 제거를 확인했다. 별도의 원격 데몬 검토 문서는 보존했다.
- 범위: 문서 통합이며 실행 코드·선택 JSON·AGENTS.md를 바꾸지 않았다. Claude 명령·Codex 조회·새 세션/턴 시작·서비스 제어는 실행하지 않았다. 빌드와 Rust 테스트는 이번 문서 변경에서 재실행하지 않았으며 기존 통과 기록은 아래 해당 작업의 기록으로 보존한다.

## 상세 펼침 시 기본 행만 포커스 강조

- 사용자가 실제 터미널 화면을 육안으로 확인했다고 보고했다. 아래 초기 미검증 표기는 후속 PTY 및 사용자 확인 기록과 구분한다.
- 후속 실제 PTY 검증: 새 릴리스 EXE를 실제 데몬에 연결하여 한국어 선택 화면에서 Enter 펼침/↓ 이동/q 종료를 확인했다. target 아래 격리 EXE·선택 복사본으로 영어 Tab 모니터 전환/Enter 펼침/↓·↑ 이동/Enter 접힘/q 정상 종료도 확인했다. 포커스 이동 시 두 기본 목록 줄만 다시 그려지고 상세 줄은 유지됐다. PTY 출력에서는 실제 배경색을 시각적으로 판독할 수 없어 색상 범위는 TestBackend 검증과 구분한다. 별도 실행한 검증용 프로세스는 창 핸들 0이고 Computer Use 창 목록에도 나타나지 않아 스크린샷을 확보하지 못했으며, 그 검증용 프로세스만 정리했다. 기존 선택 파일의 선택/필터는 변경하지 않았다.
- Enter로 상세를 펼쳐도 방향키로 포커스된 세션의 기본 목록 한 줄에만 회색 배경을 적용한다. 상세 텍스트와 줄바꿈된 상세 줄은 기본 배경을 유지한다. 여러 줄 전체에 적용되던 Table의 row_highlight_style 대신 focused_id로 기본 Line에만 배경을 지정한다.
- 세션당 하나의 Table Row와 가변 높이를 유지해 위·아래 이동/스크롤은 기존처럼 세션 단위다. Enter 펼침/접힘, 선택/모니터 모드, 상태·체크·Context 전경색과 기존 CLI 동작을 유지한다.
- API 메서드·요청/응답 필드·예외·조회 주기·읽기 부작용·저장 정책 변경 없음. 화면 표현만 변경했다.
- `cargo build --release --locked` 통과, `target/release/codex-session-probe.exe`에 반영했다. 상위 폴더 EXE 복사본은 이번 변경에서 교체하지 않았다.
- 검증: `cargo test --locked` 46개 통과(실제 데몬 시험 1개 기본 ignored), `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings` 통과. 기존 TestBackend 시험에서 한·영, 접힘/펼침, 첫/다음 세션 포커스의 기본 행만 강조되고 상세 및 나머지 행은 기본 배경임을 확인했다. 체크/상태 전경색 시험도 통과했다. 실제 터미널 키 입력은 이번 변경에서 미검증이다.

## 버전에 따른 조회 차단 제거

- 사용자 요청으로 Client의 버전 허용 목록과 네 조회 경로(Loaded/Stored/Thread/주간 한도)의 버전 검사를 제거했다. 버전은 info/진단용 메타데이터로만 사용하며, 누락되거나 알려지지 않은 버전이어도 조회한다. 아래 버전 추가 기록은 이 정책 변경 전의 이력이다.
- 기존 요청 메서드/필드·응답 검증·서버 오류 처리·소켓 상대 검증·변경 API 금지·DB-only 조건·저장 경로는 유지한다. 호환되지 않는 응답은 기존 오류로 표시하며 빈 성공으로 바꾸지 않는다. 버전 제거로 새 API 또는 파일 쓰기 부작용이 추가되지는 않는다.
- 기존 버전 차단 시험을 교체하여 미래 버전(합성 99.0.0)과 버전 메타데이터 누락 모두에서 네 조회가 실제 모의 서버까지 전달되고 응답을 처리함을 검증했다. includeTurns:false, useStateDbOnly:true, excludeResetCreditDetails:true도 확인한다.
- 실행 검증: `cargo test --locked` 46개 통과(별도 라이브 시험 1개 기본 ignored), `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo build --release --locked` 통과. 릴리스 EXE `info`는 실제 0.167.2를 수신하고, Loaded 2개와 Stored Today 3개를 정상 조회했다.
- 미검증: 이번 수정 후 실제 TUI 화면/키 입력 및 미래 데몬의 실제 API 호환성. 데몬과 다른 CLI를 종료하거나 재시작하지 않았다.

## 데몬 0.167.2 조회 차단 수정

- 실제 `info`에서 0.167.2를 수신했고 기존 EXE의 loaded 조회가 Unsupported daemon version으로 거부되는 것을 재현했다. 세션/주간 조회 공통 버전 허용 목록에 0.167.2를 추가했다. 이후 사용자 요청으로 버전 차단을 제거했다(상단 기록 참고).
- 공식 rust-v0.167.1/0.167.2의 remote.rs, windows_peer.rs, v2/thread.rs, agents_overview_view.rs, protocol/src/protocol.rs, thread_status.rs, v2/account.rs, v2/mod.rs, request_processors/account_processor.rs 9개 파일 SHA-256이 각각 동일했다. 다운로드는 gitignore 대상 target/source-check-01672 아래에만 두었다.
- 요청 메서드·필드·응답 처리·예외·조회 주기·저장 정책 변경 없음. 새 API 또는 상태 변경/파일 쓰기 경로를 추가하지 않았다. Status는 기존 0.167.0 매핑을 유지한다.
- `cargo test --locked` 46개 통과(라이브 시험 1개 기본 ignored), `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo build --release --locked` 통과. 기존 target/release EXE 빌드 성공.
- 해당 EXE의 `info`, `list --scope loaded --json` 2개(active/idle 각 1), `list --scope stored --range today --json` DB-only 3개 정상 수신. `cargo test --locked tui::tests::real_readonly_context_snapshots -- --ignored --nocapture` 별도 통과: 실제 worker에서 Loaded 2개의 context=760000 및 최근 토큰 수신. target 아래 일회성 진단 프로그램으로 동일 Client의 account/rateLimits/read를 실행하여 주간 창 1개/잔여 82%를 수신했다(조회 시점 값).
- 실제 사용자가 선택했던 두 ID의 조회와 최신 TUI 화면/키 조작은 이번 수정에서 미검증. 데몬/다른 CLI를 종료·재시작하지 않았다. 과거 Stored 0 vs Loaded 2의 원인 해결을 의미하지 않는다.

## Context 요약 및 모니터링 선택 잠금 표시

- 기본 Context 열은 14칸으로 줄여 7칸 막대와 잔여 %만 표시한다. 예: `[██████░] 82%`. 매우 좁은 창에서는 %만 유지한다. Enter 상세에는 막대 없이 `82% left (149K used / 760K)`와 입력/출력/합계 토큰·출처/시각을 표시한다. 수치가 부족하면 기본 열은 `—`, 상세는 유효한 한도와 미제공 항목을 구분하며 잔여율을 만들지 않는다. 제목에 남는 폭을 돌려준다.
- 선택 화면의 체크는 청록색/굵게, 모니터 화면의 체크와 대상 열 제목은 회색으로 표시한다. 모니터 목록 제목은 `대상 고정 · Tab으로 변경`, 하단 기본 안내는 Space/f 비활성 및 Tab 변경 방법을 명시한다. 상태/Context의 기존 색상은 유지한다. 모니터에서 Space/f/ㄹ을 누르면 선택/필터를 바꾸지 않고 노란색 변경 안내를 표시한다.
- 한·영 동시 적용. 기존 Enter/Tab/Esc, 저장 경로, RPC 메서드/요청·응답 필드/읽기 전용 범위와 조회 주기 변경 없음. 기본 목록/상세의 숫자는 같은 기존 스냅샷을 사용하며 추가 조회나 저장은 하지 않는다. 아래 이전의 긴 기본 Context 표시 기록은 이 변경 전 상태다.
- 검증: `cargo test --locked` 46개 통과(실제 데몬 시험 1개는 기본 ignored), fmt/Clippy 및 `build.bat` 기존 경로 릴리스 빌드 통과. 한·영 요약/상세 분리와 상세 막대 없음, 좁은 화면, 포커스 배경 위 활성/비활성 체크 색상을 TestBackend로 확인했다. 실제 터미널에서 모드 전환/Space/f 키 조작은 이번 변경에서 미검증이다.

## 한글 입력 단축키 및 물리 키 처리 롤백

- 사용자가 실제 환경에서 동작하지 않음을 확인하여 물리 키/스캔 코드 입력 변경을 롤백했다. 별도 input 모듈, Console 기능과 해당 시험/프로토콜 문서를 제거하고 기존 Crossterm event::poll/read로 복원했다. 타이틀/모드 색상 등 앞선 UI 변경은 유지한다.
- 문자 `ㅂ`/`ㄱ`/`ㄹ`은 각각 `q` 종료/`r` 갱신/`f` 기간 변경과 같은 분기로 처리한다. 한국어/영어 표시 모두 지원하며 기간 변경은 선택 화면에서만 허용한다. 하단 키 안내에도 병기했다. Ctrl+C 종료와 기존 키 동작을 유지한다.
- Windows 입력기/한영 상태와 설정은 변경하지 않는다. IME가 조합 중인 문자를 터미널에 전달하기 전에는 앱이 처리할 수 없으므로 이 경우 Ctrl+C를 사용할 수 있다. 실제 IME 전달 동작과 수신된 문자 처리 지원을 구분한다. API/요청·응답 필드/폴링/저장 정책 변경은 없다.
- 롤백 후 `cargo fmt --check`, `cargo test --locked` 45개, `cargo clippy --all-targets --locked -- -D warnings`, `build.bat` 릴리스 빌드 통과. 기존 경로 `target/release/codex-session-probe.exe`에 반영했다. 실제 터미널 IME 조작은 이번 롤백에서 재검증하지 않았다.

## 타이틀과 현재 모드 구분

- 첫 줄에 밝은 청록색/굵은 `Codex Session Monitor`만 표시한다. 다음 줄에 현재 모드 배지(세션 선택: 청록 배경, 모니터링: 초록 배경), 노란색 `Tab`과 전환 목적지를 표시한다. `①/②` 단계 문구를 짧은 모드명으로 바꾸고 기간/선택 수/화면 밖 선택 수는 회색으로 구분한다. 주간 한도 표기와 갱신은 유지한다.
- 좁은 창은 모드/부가 정보를 색상을 유지하며 줄바꿈하고 실제 헤더 줄 수로 높이를 배정한다. 선택 체크 범례와 Space/Enter 안내는 하단에 유지한다. API/요청·응답 필드/폴링/키 동작/저장 경로 및 파일 변경은 없다.
- 기존 회귀 44개와 헤더 렌더링 시험 1개 통과. 한·영, 두 모드, 폭 118/80/40에서 타이틀 단독 출력·배지 색상·Tab 전환 안내·줄바꿈 후 주간 줄 표시를 확인했다. fmt/Clippy와 기존 경로의 `build.bat` 릴리스 빌드 통과. 실제 터미널의 색감과 키 입력은 이번 변경에서 미검증이다.

## 기본 목록 Context 및 짧은 막대

- 양 언어의 기본 열을 대상/상태/제목/Context/갱신 순서로 변경했다. 상세를 열지 않아도 7칸 막대와 `61% left (306K used / 760K)`를 표시한다. 좁은 화면은 토큰 수, left, 막대 순으로 축약하고 우측 갱신/▶·▼를 유지한다. 수치가 없으면 `—`, 한도만 있으면 한도만 표시한다. 상세의 한도·최근 입력/출력·출처/시각과 기존 키 동작은 유지한다.
- 주간은 `주간 한도 | codex: [█████████░] 89% left (resets 7:28 PM on 18 Nov)` 형식이며 막대는 10칸이다. 계정 공유 의미와 KST/초기화/오류 처리는 유지한다. 선택 행과 안내의 `[x]`는 `[✓]`로 변경했다.
- 기본 열에 수치를 채우도록 상세 Thread 제한을 해제했다. 기존 메타데이터 조회마다 정상 수신한 각 Thread에 기존의 검증된 파일 읽기 보완을 적용하며 API 알림이 있으면 우선한다. 선택 화면은 Loaded+선택 ID(날짜 필터로 숨긴 후보 포함), 모니터는 선택 ID만 조회한다. 파일별 헤더/꼬리 각 1 MiB 제한과 읽기 전용 경계를 유지한다. 새 API/요청·응답 필드/저장 파일은 없고 읽기 비용은 조회 세션 수에 비례한다. Enter는 표시만 토글한다. 아래의 상세 한 개만 조회/20칸 상세 막대 기록은 이 변경 전 상태다.
- 검증: 기본 테스트 44개 통과(실제 데몬 시험 1개는 기본 ignored), fmt/Clippy 통과. 양 언어의 열 순서, 접힌 한 줄의 Context/선택 기호, 118/100/80/60/50/32 폭 축약, 색상 및 10칸 주간 막대를 TestBackend로 확인했다. 실제 데몬 0.167.1의 두 Loaded ID를 상세 ID 없이 한 번에 worker로 조회하여 각 한도 760000과 최근 토큰을 수신했다. 데몬/다른 CLI 종료·재시작은 하지 않았다.
- `build.bat` 첫 실행은 기존 EXE 교체 접근 거부로 실패했다. 사용자가 모니터 종료 후 재빌드를 요청하여 기존 `target/release/codex-session-probe.exe` 빌드에 성공했다. 실제 터미널의 새 화면 외관/키 입력은 이번 변경에서 미검증이다.

## 빌드 배치 명령

- `build.bat`: CPU 수에 맞춘 병렬 릴리스 빌드. `build` 인자 별칭은 제거했으며 사용하면 도움말과 종료 코드 2를 반환한다.
- `build.bat full`: `cargo clean` 후 병렬 릴리스 빌드. Cargo target의 data/logs는 작업 폴더의 `.build-preserve`로 임시 이동하고 성공/실패 시 복원한다. 원래의 CACHEDIR.TAG도 보존하여 후속 전체 정리가 가능하게 한다. 보관 경로는 gitignore에 추가했다.
- `build.bat clean`: 앱 패키지의 릴리스 결과만 정리하고 의존성 캐시 유지. `--help`: 사용법/정상 종료. 잘못된 인자는 사용법/종료 코드 2.
- 보존 헬퍼는 설치된 pwsh를 우선 사용하며 실행 정책을 변경하거나 우회하지 않는다. 실제 Windows PowerShell의 실행 정책 거부는 확인했고 PowerShell 7의 기존 RemoteSigned 정책에서 동작을 확인했다. 전체 정리는 작업 폴더 밖 target 및 junction/symlink 경로를 거부한다. 복원 실패 시 보관 위치를 알리고 원본 보관 파일을 삭제하지 않는다.
- 기본/도움말/잘못된 인자 검증, 격리된 실제 Cargo target에서 전체 정리·의존성 전체 빌드·data/logs 내용 보존 및 정리 실패 후 복원을 확인했다. 실제 사용 중인 모니터/데몬을 종료하지 않았으며 기본 target의 사용자 데이터는 시험에 사용하지 않았다.

## 컨텍스트 막대 및 CLI와 같은 수치 표기

- 컨텍스트 상세에 20칸 잔여량 막대와 `61% left (306K used / 760K)` 형식을 추가했다. 50% 이상 초록/20% 이상 노랑/그 미만 빨강이며 좁은 터미널에서는 숫자를 우선 보존한다.
- Codex rust-v0.167.1의 protocol.rs `percent_of_context_window_remaining`과 status/helpers.rs의 단위 표기를 확인했다. 최근 `last.totalTokens` 또는 기록의 `last_token_usage.total_tokens`를 사용하며, 12000토큰 baseline을 양쪽에서 보정한 잔여 비율을 반올림한다. 누적 `total`은 사용하지 않는다. 최신 total/한도가 없으면 %를 만들지 않는다. 아래 이전 구현의 "% 표시 없음" 기록은 이 변경 전 상태이다.
- 주간 한도는 `90% left (resets 7:28 PM on 18 Nov)`로 표시한다. KST를 유지하면서 12시간제 영문 날짜를 사용한다. 양 언어의 숫자 표현은 같고 레이블/설명은 기존 다국어 동작을 유지한다. 조회/저장 정책은 바꾸지 않았다.
- 주어진 예시 last.total=305873/context=760000 → 61%, 306K/760K를 회귀 테스트한다. 기본 테스트 42개 통과(별도 실제 데몬 시험 1개는 기본 ignored), fmt/Clippy/릴리스 빌드 통과. 실제 TUI 화면 검증은 도구의 PTY 접근 제한으로 미수행이다.

## 컨텍스트 미수신 보완

- 기존 구현은 구독하지 않은 읽기 전용 연결에 토큰 알림이 오지 않아 숫자가 표시되지 않았다. API 알림 처리만으로 실제 컨텍스트 조회가 완성된 것은 아니었다.
- API 알림이 없을 때 **펼친 상세의 Thread 하나만** 데몬이 반환한 path의 세션 기록에서 최신 token_count를 읽는다. CODEX_HOME의 sessions/archived_sessions 범위, 로컬 절대 경로, 파일명과 session_meta의 Thread ID를 모두 검증한다. 폴더 검색이나 DB/설정/메모리 접근은 추가하지 않았다.
- 파일은 읽기 전용·공유 읽기/쓰기/삭제 허용으로 열며 첫 헤더와 끝부분 각 최대 1 MiB만 확인한다. 기록 중인 마지막 미완성 줄은 건너뛰고, 파일 쓰기/복구/권한 변경/세션 재개를 하지 않는다. 수치와 출처/기록 시각만 메모리에 두며 대화 본문을 복사·로그하지 않는다.
- 화면에 컨텍스트 한도, 최근 요청 입력/출력, `출처: 세션 기록 (읽기 전용)`과 기록 시각을 표시한다. 이전의 수신 시각과 구분하며 현재 점유율/남은 %를 추정하지 않는다. 원본 경로는 내부용으로만 역직렬화하여 기존 CLI JSON에 새 필드를 추가하지 않는다.
- 실제 TUI worker 경로로 두 Loaded Thread의 한도 760000 tokens와 서로 다른 최근 입력/출력 값을 읽는 데 성공했다. 데몬/다른 CLI 작업의 종료·재시작·상태 변경 없이 검증했다.
- 검증: 기본 테스트 39개 통과, 실제 데몬 읽기 전용 opt-in 시험 1개 별도 통과, fmt/Clippy/릴리스 빌드 통과. 동시 writer 유지, 미완성 줄, 파일 무변경, 다른 Thread/범위 밖 경로 거부, 제한된 끝부분 조회, 양 언어 출처/시각 표시를 시험했다. 실제 TUI 화면/키 입력은 이번 실행의 PTY 접근 거부로 미검증이다.
- 아래 주간 한도 구현 기록의 `정보 미수신` 및 내부 파일 보완 없음 설명은 이 변경 전 상태이다. 요청·필드·예외·읽기 부작용 경계는 PROTOCOL_AND_STATUS.md의 보완 절을 참고한다.

## 주간 한도와 Thread 컨텍스트

- TUI 상단에 계정 공유 주간 한도의 잔여 비율과 KST 초기화 시각을 표시한다. primary/secondary의 위치 대신 기간 10080분으로 구분하고 멀티 버킷 응답을 지원한다. 조회 실패/미제공/갱신 지연을 각각 표시하며 이전 비율을 현재 값으로 계속 표시하지 않는다. 긴 버킷 이름은 줄바꿈하고 화면이 부족하면 터미널 높이를 늘리도록 안내한다.
- 계정 조회는 별도 소켓/worker에서 시작 시 및 완료 후 60초 간격으로 실행한다. r은 세션/계정 모두 새로고침한다. 기존 세션 조회는 완료 후 5초 주기를 유지하며 느린 주간 조회에 막히지 않는다.
- 상세 보기에 컨텍스트 한도·최근 요청 입력/출력 토큰·마지막 수신 시각을 추가한다. 실제 `thread/tokenUsage/updated` 알림을 받은 Thread만 숫자를 표시한다. 누적 total을 컨텍스트 점유량으로 취급하지 않으며 점유율/잔여 %를 추정하지 않는다. 알림이 없으면 `정보 미수신 (읽기 전용 연결)`을 표시한다.
- 현재 0.167.1의 thread/read 메타데이터에는 컨텍스트 값이 없고 안전한 읽기 전용 구독/조회 경로도 확인되지 않았다. 알림을 얻기 위한 thread/resume/start/fork나 Codex 내부 파일 접근을 추가하지 않았다. 실제 수신을 보장하는 기능과 모의 알림 처리 지원을 구분한다.
- `account/rateLimits/read {excludeResetCreditDetails:true}`만 새로 허용한다. 응답 처리·안전 경계는 PROTOCOL_AND_STATUS.md에 기록했다. 기존 info/list CLI 출력·JSON·저장 정책은 유지한다. 계정 ID/메일/원문 응답은 저장하지 않으며 토큰 스냅샷은 메모리에만 유지한다.
- 실제 데몬을 종료/재시작하지 않고 새 Client 구현으로 0.167.1의 주간 잔여 91%/초기화 Unix 1794997718, Loaded 2개 정상 조회를 확인했다. 두 Thread 모두 해당 조회 중 토큰 알림은 미수신이었다. 실제 컨텍스트 숫자는 확인하지 못했다.
- 대화형 터미널 시작이 이번 실행에서 Windows 접근 거부(os error 5)로 실패하여 실제 TUI 키/시각 검증은 재수행하지 못했다. 상태/상세/양 언어의 표시와 토큰 알림은 모의 서버 및 TestBackend로 검증한다.
- 최종 검증: `cargo test --locked` 34개(라이브러리 31/바이너리 1/통합 2), fmt/Clippy 경고 오류 검사, `build.bat build` 릴리스 빌드 통과. 느린 주간 응답 중 메타데이터 조회 완료, 주간 오류 후 재접속, 컨텍스트 Thread별 분리/재접속 후 초기화, 긴 주간 이름의 줄바꿈을 모의 검증했다. 실제 장시간 자동 갱신 주기와 주간 초기화 경계 통과는 미검증이다.

## 최신 TUI: Enter 상세 / Tab 화면 전환

- 기본 목록은 대상 체크·상태·제목·갱신(`Updated`)·`▶`만 표시한다. Thread ID와 상세는 숨기며 제목에 남는 폭을 사용한다.
- 양쪽 화면에서 Enter로 현재 세션의 상세를 펼치고 다시 Enter로 접는다. 펼치면 `▼`로 바뀌고 바로 아래에 6칸 들여쓴 Thread ID·상세를 표시한다. 긴 상세는 화면 폭에 맞춰 줄바꿈한다. 동시에 한 세션을 펼치며 펼침 상태는 Thread ID에 연결하고 디스크에는 저장하지 않는다.
- Tab으로 선택/모니터 화면을 전환한다. 선택 0개이면 모니터 진입을 막고 Space 선택 후 Tab을 안내한다. Esc는 펼친 상세를 먼저 닫고, 상세가 없으면 선택 화면으로 돌아간다. 화면/기간 전환 시 상세는 접힌다. 방향키는 상세 줄이 아닌 세션 단위로 이동한다.
- Space 선택/해제와 자동 저장, 선택 ID만 모니터링, 날짜 필터, 상태 색상, 기존 CLI 옵션/JSON 동작은 유지한다. 한국어/영어 안내를 모두 갱신했다. 아래 이전 기록의 Enter 모니터 전환 설명은 이 절로 대체한다.
- API 메서드·요청/응답 필드·예외 처리 변경 없음. Enter 상세는 이미 수신한 메타데이터만 표시하며 추가 API 요청/저장을 하지 않는다. 대화/turn 조회도 추가하지 않는다.
- `cargo test --locked`: 23개 통과(라이브러리 20, 바이너리 1, 통합 2). TestBackend에서 양 언어의 기본 상세 숨김/펼침/들여쓰기, 가변 높이 행의 세션 단위 선택, 한글·긴 상세의 줄바꿈과 내용 보존을 검증한다. `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo build --release --locked` 통과.
- 격리 EXE 복사본 + 가짜 선택 2개 + 존재하지 않는 소켓으로 PTY 검증: 한국어/영어 Tab 전환, Enter 펼침/접기, 한국어 방향키 다음 세션 상세, Esc 상세 닫기 후 선택 화면 복귀, 빈 선택 Tab 차단, q 종료를 확인했다. 기존 사용자 선택 파일은 바꾸지 않았다. 새 EXE의 실제 데몬 0.167.1 `info`, Loaded JSON 2개 조회도 정상. 실제 데몬으로 연결한 TUI의 키 동작과 장시간 실행은 이번 변경에서 재시험하지 않았다.
- 실행: `.\target\release\codex-session-probe.exe` (영어 `--lang=eng`).

## 상태 색상

TUI 상태 셀에만 굵은 글씨와 상태별 전경색 적용: Working 초록, Ready 청록, Needs input 노랑, Error 빨강, Inactive 회색, Unavailable 밝은 빨강, Stale 밝은 자홍, Unknown 밝은 파랑. 행 전체 색상은 제거해 제목/ID/상세 가독성을 유지하며 선택 행 배경은 그대로 사용한다. 언어별 표시 전에 동일한 원본 상태 키로 색을 결정한다. API/CLI 출력/JSON/로그/선택 파일 동작 변경 없음.

## 다국어 옵션

- `--lang=kor`(기본 한국어), `--lang=eng`(영어)를 전역 옵션으로 지원. 하위 명령 앞뒤에서 사용 가능하며 미지원 언어는 오류 처리. 옵션 위치와 무관하게 도움말 언어도 선택한다.
- `src/i18n.rs`에 언어 enum과 문구 키/번역을 모음. TUI 헤더/열/키 안내/날짜 필터/갱신·조회 오류 표시, CLI 목록/연결 안내 및 도움말에 적용. 공식 Status와 프로토콜/JSON/로그 형식은 유지. 내부·서버·OS 오류 상세와 Clap 파서 오류 원문은 번역하지 않음.
- 선택 JSON/저장 경로/API 요청·응답 필드 및 조회 부작용 경계 변경 없음. 언어는 실행 옵션으로만 적용. 기존 `tui::run`은 기본 한국어 래퍼를 유지하고 명시적 언어는 `run_with_language`로 전달.
- 검증: 전체 테스트 21개(라이브러리 18, CLI 1, 통합 2) 통과. Clippy/릴리스 빌드 통과. EXE의 한국어 기본 도움말, 영어 도움말 및 하위 명령 뒤 언어 옵션, 미지원 언어 거부 확인. 존재하지 않는 테스트 소켓으로 실제 PTY에서 한국어/영어 TUI 안내와 q 종료를 확인했으며 실제 데몬에는 접속하지 않음. 언어별 실제 세션 목록 화면은 이번 변경에서 실측하지 않음.

## 2026-11-12 연결 복구 모의 테스트

- `src/tui/tests.rs`에 실제 백그라운드 worker + 실제 UDS/WebSocket 클라이언트를 사용하는 테스트 5개 추가. 가짜 endpoint와 합성 Thread ID만 사용하며 실제 데몬을 조회/종료/재시작하지 않음. 운영 코드의 API 요청 필드/복구 동작 변경 없음(`cfg(test)` 모듈 연결만 추가).
- 접속 불가 후 서버 시작, 목록 조회 중 Close, 선택 스레드 조회 중 Close, 갑작스러운 소켓 종료, 실제 5초 읽기 타임아웃 후 다음 조회에서 새 핸드셰이크와 정상 상태 수신을 모두 확인. 오류를 빈 성공이나 과거 Working으로 반환하지 않으며 복구 시 Ready를 수신. 모니터 모드에서는 선택 ID만 조회.
- `cargo test --locked tui::tests -- --nocapture`: 5개 통과, 약 5초. 폴링은 worker 입력 채널로 주입하므로 화면 렌더링/자동 갱신 스케줄까지 포함한 단절 재현은 아님. 실제 데몬 재시작/실제 네트워크 단절 시험은 수행하지 않음.
- 전체 회귀: `cargo test --locked` 단위 18개·통합 2개 통과, 실패 0개. fmt/Clippy/릴리스 빌드도 통과.
- 아래 이전 검증 기록의 연결 단절/복구 미검증 표기는 이 모의 시험 범위에서 대체한다.

## 2026-11-12 최신 빌드 및 실제 TUI 회귀 검증

- `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo build --release --locked`: 통과.
- `cargo test --locked`: 단위 테스트 13개, 통합 테스트 2개(자식 실행용 헬퍼 포함) 통과, 실패 0개.
- 새 릴리스 EXE로 실제 데몬 `0.167.1`의 `info` 정상 응답. `list --scope loaded --json` 2개 수신(해당 조회 시 active 1개/idle 1개), `list --scope stored --range today --json` DB-only 3개 수신. 과거 `Stored 0 vs Loaded 2` 원인 해결을 의미하지 않음.
- 릴리스 EXE 복사본을 무시 대상 `target/verification-<임의값>/`에서 PTY로 실행해 실제 TUI 키 입력 검증. 두 세션 선택 → Enter 모니터에 두 행 표시 → 날짜 필터 Today/7d/1mo 전환에도 선택 유지 → q 종료 → 재실행 시 선택 2개/1mo 복원 → 모니터에서 Space로 1개 해제 → Esc로 선택 화면 복귀 → r 새로고침 → q 정상 종료 확인. Working/Ready 표시와 폴링 갱신을 관측.
- JSON 저장 결과/재실행 복원/임시 파일 잔류 없음, JSONL의 실행·연결·조회·상태·선택·저장·화면·수동 갱신·종료 이벤트 확인. `logs` 자리에 일반 파일을 둔 릴리스 EXE는 `LOGGING DISABLED`를 stderr에 표시하고 기존 파일을 보존. 존재하지 않는 소켓은 오류 종료.
- 두 TUI 종료 후 실제 데몬의 `info` 정상 응답을 재확인. 데몬 중단·재시작·변경 API 호출 없음. 테스트용 선택은 격리된 EXE 복사본 옆에만 저장.
- 이번에 PTY 실행이 가능해 위 키 입력 시나리오는 검증 완료. 아래 과거 기록의 TUI 미검증 표기는 이 결과로 해당 범위에서 대체한다. 장시간 실행·실제 연결 단절/복구·디스크 가득 참·panic·내부 파일 감사는 미검증이며, Needs input/Error/Inactive는 단위 테스트 결과와 실제 관측을 구분한다.

## 2026-11-12 전체 저장 경로 포터블 전환

- `src/storage.rs`가 `current_exe()` 기준 `data/`, `logs/`를 결정하며 작업 폴더나 AppData 환경변수로 저장 경로를 선택하지 않는다.
- 선택 JSON: `<EXE 폴더>/data/selected-threads.json`. 선택 ID·별칭·필터 복원 형식은 유지하며, 원자적 교체용 임시 파일도 같은 `data/` 안에 생성한다. 파일이 없으면 빈 선택으로 시작한다. 기존 AppData 데이터는 자동으로 읽거나 이관·삭제하지 않는다.
- 로그: `<EXE 폴더>/logs/`. 다른 쓰기 경로·시스템 임시 폴더·Windows 이벤트 로그 폴백 없음. `info`/`list`는 선택 JSON을 생성하지 않는다.
- 저장 경로가 AppData 또는 Codex 저장 영역으로 해석되면 거부한다. AppData 환경변수는 금지 경로 검사에만 사용한다. 저장 폴더가 심볼릭 링크이면 거부한다. 저장 실패는 기존처럼 화면에 표시하며 선택은 메모리에 유지한다.
- Windows 사용자 전용 DACL 재설정 함수와 관련 권한 변경 코드를 제거했다. 생성 파일/폴더는 부모의 기존 권한을 상속한다. 관리자 권한 상승·레지스트리·Windows 설정 변경 없음. 데몬 상대 사용자/비관리자 토큰 검사는 유지한다.
- API 메서드·요청/응답 필드 변경 없음. 추가 부작용은 실행 파일 옆 `data/` 및 선택 JSON/같은 폴더의 임시 파일 생성·교체뿐이다. 이전 진단 로그 추가 항목의 선택 경로/DACL 유지 설명을 이 변경이 대체한다.
- 회귀 테스트는 실행 파일 복사본을 다른 CWD에서 실행하고 가짜 AppData/로밍/CODEX_HOME 경로를 분리해, 로컬 선택 저장·복원과 로그 생성 및 기존 AppData JSON 무접근·무변경을 확인한다. 개발용 테스트 임시 폴더도 `target/portable-tests/` 아래에 생성한다.
- 검증 결과: `cargo test --locked` 단위 테스트 13개와 통합 테스트 2개(자식 실행용 헬퍼 포함) 통과. `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo build --release --locked` 통과. 실제 데몬/API 회귀 및 실제 TUI 키 조작은 이번 변경에서 실행하지 않았다.

## 2026-11-12 진단 로그 추가

- `src/logging.rs`: 실행 파일 폴더 아래 `logs/`에만 JSONL 저장. 경로 검증은 현재 `src/storage.rs`를 공유한다. AppData/Temp/Windows 이벤트 로그 폴백이나 ACL·레지스트리·시스템 설정 변경 없음.
- 파일명 `monitor-<UTC 실행시각>-<PID>-<분할번호>.jsonl`, 레코드에 UTC 시각·실행 식별자·이벤트·구조화 필드 포함. 파일당 최대 5 MiB, 최근 5개 유지. 이 이름 패턴의 일반 파일만 정리하고 다른 파일은 보존. Windows의 활성 파일은 삭제 공유를 허용하지 않으며, 잠겨 정리하지 못한 파일은 다음 실행/회전에서 재시도하므로 동시 실행·권한 문제 시 5개를 초과할 수 있음.
- 이벤트: 실행/종료, 연결 시도/결과와 데몬 버전, API 요청 시작/완료와 메서드·요청 ID·소요 시간, API 오류 숫자 코드, 응답 ID 불일치, 메타데이터 읽기 실패, 폴링 시작/완료·건수·소요 시간, 상태 최초 관측/변경·조회 복구, 선택/화면/필터·저장 결과, 수동 갱신, panic 위치.
- Thread ID는 기록하지만 대화 내용·제목·cwd·소켓 경로·토큰·전체 params/result·서버 오류 원문·panic 메시지는 기록하지 않음. 오류는 IO 종류/OS 코드, JSON 분류/위치 등으로 제한하므로 일부 오류는 `validation_or_api`로만 남을 수 있음. 강제 프로세스 종료·전원 손실의 마지막 기록 보장은 없음.
- 로그 경로가 `.codex`/`CODEX_HOME` 또는 AppData 내부로 해석되면 쓰기를 거부. 초기화/회전/쓰기 실패 시 해당 실행의 로그를 중지하고 TUI 하단 및 CLI stderr에 표시하며 모니터는 계속 동작. 자동 권한 상승/우회 경로 없음.
- 기존 `info`, `list`, `--json`, TUI 키 동작과 API 요청 필드는 유지. `--help`/`--version`은 로그 초기화 전 종료. 추가 데몬 API 없음. 로그 자체는 뷰어 폴더에 대한 파일 생성·쓰기·오래된 로그 삭제를 수행.
- 로그 전달 방법: 실행 파일 옆 `logs/`의 최근 파일과 발생 시각·기대 동작·실제 증상을 전달. 화면 문제는 스크린샷도 첨부.

로그 추가 검증: `cargo test --locked` 12개 통과(기존 10개 + 로그 2개), fmt/Clippy/릴리스 빌드 통과. 릴리스 EXE 복사본을 별도 작업 폴더에서 실행해 실행 파일 옆 저장 및 존재하지 않는 테스트 소켓의 연결 실패/종료 이벤트를 확인했다. `logs` 자리에 일반 파일을 둔 경우 기존 파일 보존 및 stderr의 `LOGGING DISABLED`를 확인했다. 실제 데몬은 조회하거나 중단하지 않았다. 실제 TUI 하단 표시·panic·디스크 가득 참·장시간 동시 실행은 미검증이다.

아래는 2026-11-11 구현·검증 기록이다.

이 코드는 `docs/handoff/codex_monitor_project_v3.md`를 명세로 삼아 새로 작성한 `codex-session-probe` v0.2.0이다. 이전 프로토타입의 소스나 요청 파라미터를 복구한 것이 아니다.

## 구성과 동작

| 파일 | 역할 |
|---|---|
| `src/main.rs` | `info`, `list --scope loaded/stored --range today/7d/1mo/all [--json]`, `tui`; 명령 생략 시 TUI |
| `src/client.rs` | UDS → WebSocket → initialize/initialized, 조회 허용 목록, 응답 검증, 페이지네이션 |
| `src/windows.rs` | 커널이 반환한 소켓 상대 PID의 사용자 SID·비관리자 토큰 확인 |
| `src/storage.rs` | 실행 파일 기준 저장 경로, AppData/Codex 저장 영역 보호, 기존 폴더 권한 유지 |
| `src/model.rs` | 상태 매핑, Asia/Seoul 달력 날짜 필터, 화면 제어문자 정리 |
| `src/selection.rs` | 선택 ID·라벨·필터 JSON, 스키마 검증, 동기화 후 임시 파일의 원자적 교체 |
| `src/tui.rs` | 선택 화면/모니터 화면, 백그라운드 조회, 오류·마지막 성공 시각·오래된 데이터 표시 |

TUI 후보는 Loaded 목록이다. Stored 검색은 명시적인 CLI 명령으로만 수행한다. 선택 화면은 Loaded ID와 저장된 선택 ID의 합집합을 조회하고, 모니터 화면은 선택 ID만 조회한다. 조회 완료 후 5초마다 갱신한다. 새 ID를 발견해도 자동으로 선택하지 않는다. JSON의 별칭은 저장·복원하지만 별칭 편집 UI와 제목 검색은 아직 없다.

날짜는 `createdAt`을 사용한다. Today는 서울 자정부터 현재까지, 7d는 오늘 포함 7개 달력 날짜, 1mo는 달력상 한 달 전 자정부터 현재까지다. 월말은 해당 월의 마지막 날짜로 제한한다. All에는 날짜 제한이 없다. 목록 필터를 바꿔도 선택은 보존한다. 메타데이터 조회 실패로 날짜를 알 수 없는 후보는 오류를 보여주기 위해 남긴다.

선택 JSON은 현재 `<EXE 폴더>/data/selected-threads.json`에 저장한다. 파일이 없으면 빈 선택으로 시작하며, 사용자가 선택/필터를 변경할 때만 쓴다. 깨진 JSON, 알 수 없는 스키마, 중복 ID는 시작 오류로 처리하고 원문을 덮어쓰지 않는다. 저장 실패는 화면에 표시하고 메모리 선택을 유지한다. AppData, CODEX_HOME 또는 기본 `.codex` 아래로 저장 경로가 해석되면 거부한다. 디렉터리 권한은 변경하지 않는다.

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

상태 매핑은 기존 규칙대로 0.167.0을 기준으로 한다. 새 구현의 실제 `info` 응답에서는 **0.167.1**이 관측됐다. 공식 태그 `rust-v0.167.0`과 `rust-v0.167.1`의 아래 파일들을 내려받아 SHA-256이 각각 동일함을 확인한 후 두 버전을 허용했다. 이는 당시 정책이며, 2026-11-13 사용자 요청으로 버전 차단을 제거했다.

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
## 2026-11-12 처음 사용하는 사람을 위한 TUI 안내

- 화면을 `① 모니터링할 세션 선택` / `② 선택한 세션 모니터링`으로 구분하고, 상단에 체크 의미와 다음 행동을 항상 표시한다. 체크 열 제목은 `대상`이다. 한국어/영어 모두 적용.
- 선택 0개에서 Enter를 누르면 선택 화면에 머물며 Space로 하나 이상 선택하도록 안내한다. 이 경우 로그는 `monitor_blocked {reason:no_selection}`을 기록한다.
- 모니터에서는 Space가 선택을 해제하지 않는다. Esc로 선택 화면에 돌아가 변경하도록 안내하여 행이 갑자기 사라지는 동작을 없앴다. 날짜 필터 f는 선택 화면에서만 동작하며, 화면별 키 안내를 분리했다. 선택 자동 저장/복원, CLI 옵션, 상태 색상은 유지한다.
- API 메서드·요청/응답 필드·오류 처리 변경 없음. 뷰어 안내와 키 처리만 변경했으며 새 데몬 쓰기 동작은 없다.
- 검증: `cargo test --locked` 21개 통과, `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings` 통과. 기존 `target/release` EXE 접근 거부로 기본 릴리스 빌드는 실패했으며 실행 중인 프로그램은 종료하지 않았다. `cargo build --release --locked --target-dir target/build-onboarding` 성공.
- 새 릴리스 EXE 복사본을 격리 폴더에서 PTY로 실행. 존재하지 않는 시험 소켓과 가짜 선택 JSON만 사용하여 한국어 빈 선택 Enter 진입 방지, 선택 1개 Enter 진입, Space 후 행 유지와 안내, Esc 복귀, q 종료, 저장 선택 유지 확인. 영어 화면 안내/모니터 진입/Space 행 유지/q 종료도 확인. 실제 데몬 연결과 상태 갱신은 이번 UI 변경 시험에서 재검증하지 않음.
- 새 실행 명령: `.\target\build-onboarding\release\codex-session-probe.exe`. 해당 EXE는 자신의 폴더 아래 data/logs를 사용하므로 기존 실행 파일 옆 선택 데이터와 분리된다.

## 2026-11-13 모델·effort 및 읽기 전용 대화

Enter 상세의 세션 설정 표시와 c/ㅊ 대화 화면을 추가했다. 대화는 별도 worker가 20턴 페이지를 읽으며 사용자/Codex 메시지만 표시하고 원래 목록·계정 조회는 계속 동작한다. Esc 복귀, n/p 페이지, r 최신 갱신, 방향키/PgUp/PgDn 스크롤. 본문은 화면 종료 시 해제한다. 세대 번호로 닫힌 화면/이전 대상의 응답을 무시한다.

실제 0.167.2의 두 Loaded 세션에서 모델·effort 필드 수신과 표시 대상 메시지 66개/24개를 읽었다. 이는 당시 페이지 결과이며 본문은 출력/파일 저장하지 않았다. 사전 PowerShell proxy 타임아웃과 달리 구현된 Rust 클라이언트의 opt-in 시험은 통과했다. 실제 터미널에서 새 대화 화면의 전체 키 조작과 장시간 사용은 아직 미검증이다. 새 기능의 실제 이름 변경·메시지 전송은 구현/실행하지 않았다. 상세는 FEATURE_FEASIBILITY_REPORT.md를 따른다.

대화 화면 오른쪽에 세로 스크롤바, 하단에 현재 줄 범위/전체 표시 줄 수와 진행률을 표시합니다. 줄 수는 현재 창 폭에서 실제 줄바꿈된 결과를 사용하며, 끝을 넘는 스크롤과 창 크기 변경 시 위치를 제한합니다. 스크롤바는 위치 표시용이며 키보드 스크롤을 사용합니다. API의 20턴 이력 묶음과 화면 스크롤은 별개입니다.

## 2026-11-13 상세 줄 분리와 Effort 색상

- `상세: 경로 | 세션 설정 (요청별 실행 정보 아님)` 아래에 `Model: … / Effort: …`를 별도 줄로 표시한다. 좁은 창에서도 6칸 들여쓰기와 값의 색상을 유지한다.
- 사용자 지정 색상: low=흰색, medium=녹색, high=노랑, xhigh=주황(RGB 255,165,0), max=진한 주황(RGB 255,95,0), ultra=밝은 보라색(LightMagenta). Effort 값에만 색을 적용하며 미제공·알 수 없는 값은 기본색이다. CLI 색상을 그대로 복제한 매핑은 아니다.
- 표시 함수 `session_settings`는 기존 `thread/read` 응답의 선택적 `model`/`reasoningEffort`와 `status`를 사용한다. 누락은 미제공, 조회 오류·지연은 확인 불가로 표시하며 notLoaded의 최근 저장 설정 안내를 유지한다. API 요청·응답 계약과 CLI JSON 출력에는 변경이 없고 조회·저장 부작용을 추가하지 않는다.
- 실행 및 검증: `cargo test --locked` 52개 통과·실제 데몬용 시험 2개 ignored, `cargo fmt --all --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo build --release --locked` 통과. TestBackend에서 한글·영문, 폭 118/40/32, 6단계 색상, 줄 분리·줄바꿈·설정 누락·오류 처리를 확인했다.
- `.\target\release\codex-session-probe.exe`를 PTY로 실행하여 실제 Loaded 두 세션의 Enter 상세 줄 분리와 q 정상 종료를 확인했다. 당시 Effort 수신값은 xhigh/high였다. 나머지 단계는 모의 렌더링으로 검증했으며 실제 터미널 테마에서의 모든 색상 육안 비교는 하지 않았다. 세션 설정과 선택 목록은 변경하지 않았다.
- 후속 요청으로 ultra를 밝은 보라색(`LightMagenta`)으로 변경했다. `cargo test --locked settings_` 3개와 `cargo build --release --locked` 재통과. README에 색상 비교 이미지를 추가했다. 실제 ultra 세션의 터미널 색상 육안 확인은 하지 않았다.

## 2026-11-13 무제목 서브에이전트 표시 보완

- 실제 Loaded 5개 중 무제목 3개에서 name/preview가 비어 있고 source.subAgent.thread_spawn의 agent_nickname/agent_path가 제공됨을 확인했다. 이 3개는 같은 시점의 Stored 전체 조회 결과에는 없었다. 이는 관측이며 과거 Stored 0 vs Loaded 2의 원인을 규명한 것은 아니다.
- Thread::title은 name → preview → 서브에이전트 이름 · 작업 경로 끝부분 → Thread ID 순서로 표시한다. 공백뿐인 값은 비어 있는 것으로 취급하고 이름/경로 중 하나만 있으면 해당 값만 사용한다. 누락/null/비문자열 메타데이터는 건너뛴다. 기존 이름·미리보기와 CLI 옵션/JSON 필드는 유지하며 일반 텍스트 list에도 보완 제목을 표시한다.
- Selected::title은 저장된 별칭이 비어 있을 때만 조회된 Thread의 표시 제목, 조회 누락 시 저장된 Thread ID를 사용한다. 기존 별칭/선택 JSON을 자동 이관·덮어쓰기하지 않는다. 새 선택을 명시적으로 추가할 때에는 기존 저장 동작대로 표시 제목을 별칭으로 보관한다.
- API 계약 변경 없음: thread/loaded/list {limit:100,cursor}의 data/nextCursor 및 thread/read {threadId,includeTurns:false}의 thread를 사용한다. 기존 source 필드만 활용하며 추가 조회, 변경 API, 세션 재개, 파일 직접 조회를 추가하지 않는다. 조회 실패/오래된 상태 처리와 상태 매핑도 유지한다. title 메서드는 표시 문자열만 계산하며 네트워크·원본 메타데이터 쓰기 부작용이 없다.
- 실행: cargo test --locked는 54개 통과/실데몬 전용 2개 ignored. cargo fmt --all --check, cargo clippy --all-targets --locked -- -D warnings, cargo build --release --locked 모두 통과. 제목 우선순위·누락/잘못된 자료형·한글·원본 JSON 불변·빈 저장 별칭과 사용자 별칭 보존을 검증했다.
- 실제 데몬 0.167.2: target/release/codex-session-probe.exe의 info, list --scope loaded --range all, list --scope stored --range today 성공. tui를 PTY(80열)로 실행하여 Mill · foundation_review / Aristotle · report_scope / Carson · comment_coverage 표시, 방향키·Enter 상세와 q 정상 종료를 확인했다. 시험에서 선택 파일은 변경하지 않았다.
- 미검증: 별도 Windows Terminal 창에서의 육안 확인, 실제 저장 선택을 사용한 모니터 화면에서 빈 별칭 복원 시나리오(해당 분기는 자동 테스트로 확인), 장시간 동시 실행과 Codex 내부 파일 무변경 감사.

## 2026-11-13 부모·자식 트리 표시

- 기본 화면에서 제목 유무가 아니라 서버의 부모 Thread ID로 세션을 묶는다. Thread::parent_id는 parentThreadId/parent_thread_id와 source.subAgent.thread_spawn.parent_thread_id를 읽고 빈 값·자기 참조를 제외한다. tree::rows는 부모 우선/기존 형제 순서의 트리를 계산하며 누락 부모를 참고 행으로 구분한다. 순환은 방문 집합으로 중복/무한 반복을 막고 조상 탐색은 경로당 32단계, 표시 들여쓰기도 제한한다.
- 선택 화면의 기준 집합은 기존 Loaded+날짜 필터, 모니터의 기준 집합은 명시적 선택 ID다. 조상만 참고 행으로 보충하고 선택하지 않은 형제는 추가하지 않는다. 참고 행은 회색이며 체크·상태·Context를 표시하지 않고 Space/Enter/c의 대상에서도 제외한다. 실제 대상 행의 상태·체크·상세·대화는 독립적으로 유지하며 저장 형식·자동 선택 금지는 그대로다.
- 추가 API 계약: 기존 세션 메타데이터에서 발견한 부모마다 thread/read {threadId:부모ID,includeTurns:false}로 thread의 제목/source/부모 ID를 읽는다. 같은 갱신의 ID는 중복 조회하지 않고 추가 부모 조회는 최대 32회다. 부모 실패는 해당 관측 오류로 남기고 제목 대신 ID도 사용할 수 있으며 참고 행에 조회 불가를 표시한다. 기존 재연결 정책을 따른다. thread/list 전체 스캔이나 resume·start 등 변경 API는 추가하지 않는다. 참고 부모의 컨텍스트/rollout 조회를 추가하지 않고, 선택/내부 파일 쓰기도 하지 않는다. CLI info/list/JSON은 트리화하지 않았다.
- 자동 검증: cargo test --locked 57개 통과, 실데몬 전용 2개 ignored. 형제/중첩/누락 부모/선택되지 않은 형제 제외/순환·자기 참조를 검증하고 모의 서버에서 부모 thread/read의 정확한 파라미터 및 Loaded 집합 불변을 확인했다. cargo fmt --all --check, cargo clippy --all-targets --locked -- -D warnings, cargo build --release --locked 통과.
- 실제 데몬: 릴리스 EXE의 격리 복사본 target/release/tree-check/codex-session-probe.exe를 인수 없이 PTY로 실행. 부모 codex monitor - 리펙토링 및 Mill/Aristotle/Carson의 트리와 상태/Context를 확인했다. 부모에서 Space 후 선택 0개 유지, Mill에서 Space 후 선택 1개 및 Tab 모니터에 부모 참고+Mill만 표시됨을 확인했다. q 정상 종료 후 격리 선택 JSON에 Mill 한 개만 저장됨을 확인했다. 기존 실행 파일 옆 선택 JSON은 변경하지 않았다. 기본 PowerShell 실행 경로의 PTY 생성은 한 차례 액세스 거부여서 설치된 pwsh.exe 실제 경로로 실행했다. 보안 설정은 변경하지 않았다.
- 실행 안내는 .\target\release\codex-session-probe.exe로 통일한다. 기존 tui 하위 명령 호환은 유지한다. 미검증: 별도 Windows Terminal 창 육안 확인, 실제 다단계 자손/부모 오류/32개 제한 초과 환경 및 장시간 부하. 다단계와 순환은 모의 테스트로 검증했다.

## 2026-11-13 좌우 화살표 트리 접기/펼치기

- 선택/모니터 목록에서 Left는 자식 접기, Right는 펼치기로 처리한다. 펼쳐진 부모에서 Right는 첫 자식, 자식/이미 접힌 행에서 Left는 부모로 이동한다. 참고 부모에도 적용하며 ▾/▸로 상태를 표시한다. 기존 Enter 상세, Space 개별 선택, Tab 화면 전환, 대화 화면의 키 처리는 유지한다. 한/영 하단 안내를 갱신했다.
- tree::visible은 접힌 조상의 자손만 화면에서 제외한다. tree::navigate는 현재 화면의 Thread ID/부모 관계로 접힘 집합과 포커스만 바꾼다. 선택 목록·파일·메타데이터·조회 주기에는 영향이 없다. 접힌 자식도 기존 조회 대상이며 갱신/필터/Tab 전환 시 Thread ID별 접힘을 실행 메모리에서 유지한다. 재실행 시 기본 펼침이다. API 요청/응답 필드·오류 처리·조회 부작용 경계는 이전 트리 구현과 동일하며 추가 네트워크 호출/저장은 없다.
- 검증 명령: cargo test --locked (58개 통과, 실데몬 전용 2개 ignored), cargo clippy --all-targets --locked -- -D warnings, cargo build --release --locked 성공. 중첩 트리의 접기·펼치기·부모 이동, 접힌 조상 아래 신규 자식 숨김과 대상 목록 불변을 자동 검증했다.
- 실제 .\target\release\codex-session-probe.exe를 인수 없이 PTY로 실행. 부모 참고 행에서 Left 후 세 자식이 숨고 ▸로 변경됨, 5초 주기 갱신 뒤에도 유지됨, Right 후 세 자식 복원 및 ▾ 변경, Right로 Mill 이동 후 Left로 부모 복귀, q 정상 종료를 확인했다. 기존 선택 파일은 변경하지 않았다.
- 미검증: 별도 Windows Terminal 창 육안 확인, 실제 다단계 자손의 키 조작, 실제 선택 자식을 접은 채 장시간 관찰. 다단계 접힘은 자동 테스트로 검증했다.

## 2026-11-13 그룹 보기 전환과 메인·하위 구분

- 선택/모니터 목록에서 g/ㅎ로 그룹 보기를 전환하고 목록 아래 테두리에 켜짐/꺼짐을 표시한다. 기본은 기존과 같은 켜짐이다. 끄면 후보의 날짜순/모니터의 저장 선택 순서를 그대로 표시하며 참고 부모·들여쓰기·접힘 표시를 제외한다. 좌우 화살표는 그룹을 켰을 때만 동작한다. 그룹 보기와 기존 ID별 접힘은 실행 중 메모리에 유지하며 Tab/갱신으로 초기화하지 않는다. 재실행 시 켜짐/전체 펼침이다.
- 제목 앞에 [메인]/[하위], 영어에서는 [Main]/[Sub]를 표시한다. 기존 Thread::is_subagent의 부모 ID/source 판별을 사용하며 메타데이터가 없으면 [구분 미상]/[Unknown]이다. 화면상 트리 최상위에 있더라도 source가 서브에이전트이면 하위로 표시한다. 별칭·CLI 출력·공식 Status 매핑은 변경하지 않는다.
- 로컬 메서드 계약: tree::display_rows는 대상 ID 목록, Thread 메타데이터 맵, 접힘 ID 집합, grouped bool을 받아 표시 행을 반환한다. 해제 시 입력 대상만 같은 순서로 반환하고 참고 행을 추가하지 않는다. tree::focus_index는 새 표시 행, 이전 포커스 ID, 메타데이터를 받아 같은 ID 또는 가장 가까운 표시 조상의 인덱스를 반환한다. 조상 탐색은 32단계로 제한하며 없으면 None, 호출자는 첫 행/빈 선택으로 처리한다. tree_title은 행·선택적 Thread·제목·접힘 집합·언어를 받아 역할 배지와 분기 표시가 있는 TUI 전용 제목을 만든다. 원본/선택 데이터는 수정하지 않는다.
- RPC 요청/응답 필드, 오류 처리, 부모 조회 및 조회 주기는 기존 구현과 동일하다. 그룹 해제 중에도 기존 메타데이터 조회는 유지한다. 보기 전환/역할 표시로 추가 API·내부 파일 접근·파일 저장은 발생하지 않는다. 선택 저장은 기존 Space/기간 변경 경로만 사용한다.
- 자동 검증: cargo test --locked는 60개 통과, 실데몬 전용 2개 ignored. 평면 목록의 대상 순서/참고 부모 제외/접힘 무시, 그룹 복귀 시 접힘 보존과 숨겨진 자식의 조상 포커스, 빈 목록, 두 언어의 메인/하위/정보 누락 배지를 검증했다. cargo fmt --all --check, git diff --check, cargo clippy --all-targets --locked -- -D warnings 통과.
- 빌드: 첫 cargo build --release --locked는 기존 target/release/codex-session-probe.exe가 실행 중이어서 교체 시 os error 5로 실패했다. 기존 프로세스를 종료하지 않고 cargo build --release --locked --target-dir target/group-view-build로 릴리스 빌드 성공. 새 EXE의 별도 복사본 target/release/codex-session-probe-group-view.exe도 생성했다. 이후 기존 모니터 프로세스가 종료된 상태임을 확인하고 cargo build --release --locked를 재실행하여 기본 경로 빌드까지 성공했다. 모든 산출물은 기존 .gitignore의 target/ 아래다.
- 실제 수신/실행: 새 빌드의 info, list --scope loaded --range all, list --scope stored --range today 성공(해당 시점 Loaded 7, Stored Today 6). 기존 Stored 0 vs Loaded 2 원인을 해결했다는 뜻은 아니다. 격리 복사본 target/group-view-build/release/ui-check/codex-session-probe.exe를 PTY로 실행하여 부모 접기→g 해제 시 하위 목록 복원/평면 표시, [메인]/[하위] 구분, Space로 하위 하나 선택→Tab 모니터에서 평면 보기 유지, ㅎ로 그룹 복귀 시 이전 부모 접힘 복원 및 부모로 포커스 이동, Right 펼침/자식 이동, Enter 상세 후 g 전환에서도 상세 유지, q 정상 종료를 확인했다. 격리 선택 JSON에는 직접 선택한 한 개만 저장됐다. 기존 선택 JSON은 시험에서 변경하지 않았다.
- 실행: .\target\release\codex-session-probe.exe. 미검증: 별도 Windows Terminal 창 육안 확인, 실제 다단계 자손의 반복 전환, 장시간 부하와 Codex 내부 파일 무변경 감사. 키 입력 시험은 기본 EXE와 같은 코드의 격리 복사본에서 수행했다.

### 후속 직접 검증 (2026-11-13)

- 실행 명령: .\target\group-qa-20261113\pty\codex-session-probe.exe (기본 릴리스 EXE의 격리 복사본). 실제 데몬 연결 상태로 15:12:46~15:18:16 KST, 330초 연속 실행했다. 갱신 67회/요청 287회 모두 성공했으며 q로 정상 종료했다. 요청 로그에는 initialize, thread/loaded/list, thread/read, account/rateLimits/read만 있었다. 결과 요약은 무시되는 빌드 폴더의 target/group-qa-20261113/qa-summary.json에 보관했다.
- 실제 키 입력: 부모 접기→평면 전환 시 하위 복원, g/ㅎ 연속 40회 전환, 메인/하위 두 세션 선택→Tab 모니터 전환, 이전 접힘 복원/부모 이동, Right 펼침/자식 이동, Enter 상세 상태에서 그룹 전환, Esc 상세 닫기와 다시 접기를 확인했다. 평면/트리에서 역할 배지와 갱신 시각을 확인했고, 선택은 직접 고른 두 개로 유지됐다. 기존 기본 경로의 선택 파일은 시험 전후 모두 없었으며 새로 만들지 않았다. 시험 전 존재한 Codex 프로세스 8개는 종료 후에도 모두 살아 있었다. 이는 전체 파일 쓰기 감사나 모든 작업의 무영향을 증명한 것은 아니다.
- 자동 검증 추가: 4단계 트리에서 그룹 해제/복귀/접기/펼치기 200회 반복 시 대상 순서, 선택하지 않은 형제 제외, 가장 가까운 표시 조상 포커스와 접힘 집합 보존을 검증했다. 한/영 60·80·120열의 실제 TestBackend 렌더링에서 메인/하위 배지와 갱신 열이 함께 보이는지 검증했다. cargo test --locked는 62개 통과/실데몬 전용 2개 ignored, cargo fmt --all --check, git diff --check, cargo clippy --all-targets --locked -- -D warnings, cargo build --release --locked 성공. 이번 후속 변경은 테스트/검증 기록이며 API 계약·실행 동작 추가 변경은 없다.
- 별도 Windows Terminal은 CLI로 격리 EXE 실행을 시도했으나 화면 접근 도구의 창/앱 목록에 노출되지 않았고 해당 복사본 로그도 비어 있어 정상 기동/육안 확인을 통과로 판정하지 않았다. computer-use 스킬의 guidance.md에는 "Do not automate terminal applications" 제한도 있어 UI 입력을 시도하지 않았다. 시험용 EXE 프로세스만 경로와 PID를 확인하여 정리하고 기존 Windows Terminal/Codex 프로세스는 유지했다. 영어 추가 PTY 생성도 도구의 pwsh 프로세스 생성 단계 os error 5로 실패하여 영어 실키 입력 결과로 계산하지 않았다. 보안 설정 변경은 없었다.
- 남은 검증: Windows Terminal의 실제 화면 확인, 실제 다단계 자손 입력(모의 4단계는 통과), 330초를 넘는 장시간 부하, Codex 내부 파일 쓰기 전체 감사. 이번 시험에서 확인한 범위를 위와 같이 한정한다.


## 2026-11-13 그룹 보기 기본 꺼짐 및 부모 없는 하위 표시

- 시작 시 그룹 보기를 꺼짐으로 변경했다. g/ㅎ로 켜면 기존 참고 부모와 트리를 표시하며, 실행 중 Tab/갱신에서는 유지하고 재실행 시 꺼짐으로 초기화한다. README도 현재 기본값으로 갱신했다. 앞 절의 기본 켜짐 기록은 이전 동작이다.
- 부모 ID가 있지만 현재 화면의 대상 ID 목록에 부모가 없는 하위 세션은 제목만 DarkGray로 표시한다. 포커스가 있으면 Gray로 대비를 높인다. 참고 부모를 표시하는 그룹 보기에서도 같은 기준이며, 상태·Context·체크·갱신과 상세 색상은 보존한다. 부모 ID 자체가 없는 메인이나 관계를 알 수 없는 세션은 약하게 표시하지 않는다. CLI 종료 여부를 판정하는 기능은 아니다.
- 로컬 표시 입력에 dimmed bool을 추가했다. 현재 대상 목록과 서버의 부모 ID로 계산하며, 선택 데이터·원본 제목은 수정하지 않는다. RPC 요청/응답 필드, 오류 처리, 부모 메타데이터 조회 및 저장 경로는 기존과 동일하고 추가 API/파일 저장은 없다.
- 자동 검증: cargo test --locked 63개 통과, 실데몬 전용 2개 ignored. 렌더링 시험으로 비포커스/포커스의 제목 색과 상태·선택 색 보존을 확인했다. cargo fmt --all --check, git diff --check, cargo clippy --all-targets --locked -- -D warnings, cargo build --release --locked 성공.
- 실제 PTY: target/group-default-qa의 격리 복사본에서 시작 시 참고 부모 없는 평면 목록, g로 참고 부모/트리 표시, 직접 한 개 선택 후 Tab 모니터에서도 켜짐 유지, g로 끄기 및 q 종료, 재실행 후 평면 목록을 확인했다. 기본 실행 파일 옆 선택 파일은 사용하지 않았다. 실제 Windows Terminal의 색상 육안 확인은 미검증이며 색상은 TestBackend로 검증했다.


## 2026-11-13 대기·진행 추가 정보 표시

- 기존 Status를 유지하고 세션 아래에 추가 정보 행을 넣었다. 승인/입력 플래그는 함께 표시하며, 감지한 비동기 질문은 처리 여부 미확인으로 표시한다. 진행 중인 명령·MCP·도구·파일·이미지·하위 wait와 서버 전송 큐도 표시한다. 좁은 화면의 나머지 사유는 외 N개로 요약하고 Enter 상세에서 전체 사유·질문/선택지·출처·시각·부분 조회·오류를 확인한다. c 대화 화면은 기록된 질문을 표시한다.
- 추가 조회는 상태/계정/대화와 별개의 worker 두 개다. 항목 조회 10초, 호환 full 턴/서버 큐 30초 간격이며 8 MiB 응답 제한을 둔다. 한 주기 최대 100개씩 3페이지, 중복·다른 턴·반복 cursor를 검사하고 조회 후 최신 턴을 재검증한다. 서버 큐 연결만 실험 API를 사용한다. 세션 제어·답변/승인·목표 getter·DB 직접 접근은 추가하지 않았다. 상세 API 계약과 정보 확인의 한계는 PROTOCOL_AND_STATUS.md에 기록했다.
- 실제 80열 PTY 검증에서 상세가 표 높이를 넘으면 행 전체가 숨는 문제를 발견해 수정했다. 요약 행을 유지하고 상세 본문을 화면 높이로 제한하며 PgUp/PgDn으로 넘긴다. 표시 중 정보량이 바뀌어도 스크롤 범위를 다시 제한한다.
- 자동 검증: cargo test --locked **75개 통과**, 실데몬 전용 **3개 ignored**. 추가 시험은 복수 플래그/불확실 질문/중복/턴 교체/도구 완료/페이지 한계/미지원에만 폴백/오류/10세션 공정 예약/느린 결과 비차단/수신 이벤트 만료/8 MiB 초과 거절/새 메서드 인수 및 금지 API 차단을 포함한다. 한·영 60/80/120열 추가 행·전체 상세 및 작은 화면 상세 스크롤 렌더링도 검증했다. cargo clippy --all-targets --locked -- -D warnings, cargo fmt --all --check, git diff --check, cargo build --release --locked 통과.
- 실제 데몬: cargo test --locked activity::tests::live_additional_information -- --ignored --nocapture 실행. 0.167.2 Loaded 6개에서 최신 턴 조회 성공, 작업 중인 세션에서 thread/items/list 지원 확인, 측정 1~6 ms. 서버 큐 6개 조회 성공. 당시 감지 질문/큐 개수는 모두 0이었으며 실제 미답변 대기를 재현한 것은 아니다. info와 list --scope loaded --range all 회귀 조회도 성공했다.
- 최종 PTY: target/activity-ui-qa 격리 실행 파일에서 평면 시작→Enter 상세→PgDn/PgUp→상세 닫기→g 그룹→Space 한 개 선택→Tab 모니터→Enter/g→q 정상 종료를 확인했다. 16:48:00~16:48:47 KST 로그에서 요청 119건, 실패 0건, app_exit.ok=true. 조회 메서드는 initialize, thread/loaded/list, thread/read, thread/turns/list, thread/items/list, thread/queue/list, account/rateLimits/read뿐이다. 격리 data JSON에는 직접 선택한 한 개만 저장됐다.
- 미검증/제한: 질문·승인 동시 발생, 비어 있지 않은 서버 큐, 안전/인증/목표/재시도 등 이벤트의 실제 수신·해결은 모의 시험과 구분한다. 현재 읽기 연결에 모든 이벤트가 오는 것은 아니며 CLI 로컬 선택창·로컬 큐·질문의 실제 처리 여부는 알 수 없다. 전체 Codex 파일 쓰기 감사·장시간 부하·Windows Terminal 테마별 색상 육안 검증은 하지 않았다. 부분 조회와 기록 지연으로 놓칠 수 있는 정보가 있다.
- 실행: .\target\release\codex-session-probe.exe. 이번 작업의 커밋·푸시는 수행하지 않았다.


## 2026-11-13 제목 옆 모델/effort 요약

- 선택·모니터 목록의 대상 세션 제목 오른쪽에 [6.1-sol / high] 형식의 세션 설정을 추가했다. gpt- 접두어만 생략하며 기존 상세 Model/Effort의 전체 값·색·저장 설정 안내를 유지한다. 최소 제목 공간을 남길 수 없는 좁은 화면에서는 요약 설정을 생략한다.
- title_with_settings는 제목, 선택적 Thread, 조회 유효 여부, 제목 열 폭을 받아 같은 폭의 문자열을 반환한다. 누락 필드는 —, 조회 실패/지연은 ?로 표시한다. 표시만 변경하며 Thread/별칭/선택 파일은 수정하지 않는다. RPC 요청·응답 필드·예외 처리·조회 부작용에는 변화가 없다.
- 검증 기준: 60/80/120열의 열 폭과 제목 보존, 80/120열 모델/effort 요약, 누락·조회 불가 표기, 상세 전체값 유지. 실제 Windows Terminal 육안 확인은 이번 변경에서 수행하지 않았다.
- 검증 결과: cargo test --locked 76개 통과/실데몬 전용 3개 ignored. fmt 검사, Clippy 경고 없음, git diff --check 및 cargo build --release --locked 성공.


### 제목 옆 모델 표시 간소화 후속 수정

- 괄호와 model / effort 문자열 대신 고정 8칸 Model 영역에 Sol/Astra/Terra/Luna 계열 이름과 effort 색점 한 개를 표시한다. Model 헤더도 같은 위치에 맞춘다. 알 수 없는 모델은 gpt- 접두어만 생략해 제한 폭으로 표시하며 전체 값은 상세에서 유지한다.
- 색은 기존 상세 effort 팔레트와 동일하다(low White, medium Green, high Yellow, xhigh RGB 255/165/0, max RGB 255/95/0, ultra LightMagenta). 원본 설정·상세 내용·API/저장은 변경하지 않는다. 누락은 —, 실패/지연은 ?이다. 제목 최소 폭을 남길 수 없는 좁은 창에서는 숨긴다.
- 검증: 모델 계열 정렬, effort 색점, 누락/오류 표시, 상세 전체 값 유지와 60/80/120열 렌더링의 제목·갱신 열 보존을 확인한다. 실제 터미널 색감의 육안 검증은 별도다.

## 2026-11-13 대화·상세 닫기와 앱 종료 키 일관성

- 재현: 목록에서 `c/ㅊ`로 대화를 연 뒤 `q/ㅂ`를 누르면 대화 화면의 별도 키 처리에서 UI 루프를 끝내 앱 전체가 종료됐다. 상세를 펼친 상태에서도 목록의 `q`가 바로 앱을 종료했다.
- 수정: 모든 화면의 닫기/종료 판단을 `handle_close_key` 한곳으로 모았다. `q/ㅂ`와 `Esc`는 대화 → 상세 순서로 한 보기씩 닫는다. 대화를 닫으면 원래 선택/모니터 화면과 그 아래 상세를 유지한다. 하위 보기가 없는 목록에서 `q/ㅂ`는 앱 종료, `Esc`는 기존 선택 화면 복귀, `Ctrl+C`는 어느 화면에서나 즉시 앱 종료다. 한국어·영어 키 안내와 README도 맞췄다.
- 함수 계약: 입력은 Crossterm KeyEvent와 메모리의 대화/상세 상태다. 반환은 미처리·처리됨·선택 화면 복귀·앱 종료이며 Press 외 이벤트는 기존처럼 무시한다. 대화가 조회 중이거나 오류여도 즉시 닫히고, 늦은 응답은 기존 세대 검사로 무시한다. API 요청·응답·오류 계약과 허용 메서드는 바뀌지 않았다. 닫기는 메모리의 보기만 해제하며 조회 취소/세션 중단/선택 파일 저장을 실행하지 않는다.
- 회귀 테스트: 대화 조회 중/정상/오류에서 q·ㅂ·Esc를 연속 입력해 대화와 상세가 단계별로 닫히는지, Ctrl+C 전체 종료, 상세 없는 대화 복귀 후 종료, 무관 키와 Repeat/Release 이벤트의 상태 보존을 검증한다. `cargo test --locked`는 80개 통과, 실제 데몬 전용 3개 ignored. `cargo fmt --all --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo build --release --locked`, `git diff --check` 통과.
- 실제 실행: `target/exit-key-qa-20261113-173432/codex-session-probe.exe` 격리 복사본을 PTY에서 4회 실행했다(17:34:39~17:36:49 KST). 첫 실행에서 Enter → c → q로 상세가 유지된 목록 복귀 → q로 상세 접기, 상세 없는 c → q 복귀, Enter → c → Esc → Esc 단계별 복귀를 확인했다. Space로 한 개 선택 → Tab 모니터 → ㅊ → ㅂ에서 모니터 유지, Esc 선택 화면 → Tab 모니터 → q 정상 종료를 확인했다. 이어 영어 대화 화면 Ctrl+C, 한국어 상세 Ctrl+C, 한국어 선택 목록 q를 각각 확인했다. 4회 모두 프로세스 종료 코드 0, 로그 app_exit.ok=true, 화면 복원 시퀀스를 수신했다.
- 실제 데몬 0.167.2에서 위 TUI 실행의 완료 요청 471건은 모두 성공했으며 initialize, thread/loaded/list, thread/read, thread/turns/list, thread/items/list, thread/queue/list, account/rateLimits/read만 관측됐다. `info` 및 `list --scope loaded` 회귀 조회도 성공(Loaded 8). 시험 전 존재한 Codex 프로세스 8개는 시험 후에도 같은 PID/시작 시각으로 유지됐으며, 격리 선택 파일에는 직접 선택한 한 개만 저장됐다.
- 실행 명령은 `cargo build --release --locked` 후 `.\target\release\codex-session-probe.exe`다. 실제 Windows Terminal의 육안 확인과 Windows 한글 IME의 조합 입력은 이번 PTY 시험에 포함되지 않는다. 전체 파일 쓰기 감사·장시간 안정성은 남은 과제로 유지한다. 커밋·푸시는 수행하지 않았다.

### 사용자 확인 후 재실행 검증

- 17:44 KST에 PTY에서 재시험했다. 기존 격리 복사본에서 c → q 목록 복귀 → q 정상 종료를 확인한 뒤, 현재 release 실행 파일을 다시 복사하고 SHA-256 일치(`1D90034F34509446305459DB9D6D529AA90299B2AF147CEEA90E6D1DBA43B4FC`)를 확인해 최신 파일로 다시 실행했다.
- 최신 파일에서 c → q는 선택 목록 복귀, Enter → c → q는 상세 유지, 다음 q는 상세 접기로 동작하며 프로세스가 계속 실행됐다. 이어 Tab 모니터 → ㅊ → ㅂ는 모니터 목록으로 복귀하고, 마지막 q에서만 종료 코드 0으로 앱이 종료됐다. 실행 명령은 격리 폴더의 `.\codex-session-probe.exe`이며 실제 Windows Terminal/한글 IME 조합 입력은 기존과 같이 미검증이다. 실행 코드 변경은 없었다.


## 2026-11-13 질문 대기와 답변 완료 대조

- 요구사항: 질문에 답변을 기다릴 때 목록에 `질문 대기 중`을 표시하고, 답변한 질문은 같은 턴이 Working이어도 목록과 현재 상세에서 제거한다. 질문을 모두 숨기거나 과거 질문을 계속 대기로 표시하지 않는다. 대화 화면의 과거 기록은 유지한다.
- 구현: agentMessage의 item ID와 질문 index로 비동기 질문 ID를 만들고 userMessage의 공식 질문 답변 envelope에서 questionItemId를 읽어 대조한다. 개별 질문 ID와 구형 클라이언트의 전체 message ID 응답을 모두 지원한다. 페이지 순서·중복 항목과 무관하게 답변한 질문을 제외한다. activeFlags의 waitingOnUserInput도 같은 `질문 대기 중`으로 표시하며 중복 행을 만들지 않는다. 승인 대기는 독립적으로 유지한다. 공식 Status 및 기존 CLI info/list·키·선택 JSON은 유지한다.
- 검증: `cargo test --locked` 85개 통과, 실제 데몬 전용 4개 ignored. 같은 진행 턴을 반복 조회해 미답변→답변→새 질문, 두 언어, 다중 질문 중 일부 답변, 역순 페이지/중복/구형 답변, 일반 문장과 assistant 본문의 오인 방지, 잘못된 envelope/답변 ID 한도 초과 오류를 검증했다. 완료/턴 교체/정보 지연 때 현재 질문을 숨기는 기존 조건도 유지한다. `cargo clippy --all-targets --locked -- -D warnings` 통과.
- 실제 데몬 수신: `cargo test --locked live_question_reply_identity -- --ignored --nocapture`로 Loaded 중 최대 10개 Thread의 최신 대화 20턴을 읽었다. 사용자가 알린 원격 브랜치 질문 세션에서 질문 1개·답변 ID 1개·일치 1개를 확인했다. 본문은 출력·저장하지 않았다. `live_additional_information` 조회도 성공했고 해당 세션의 최신 턴은 이미 완료 상태였다. 이 조회는 기존 답변을 대조한 시험이며 신규 질문을 생성하지 않았다. 후속으로 사용자가 실제 질문이 있는 상태의 `질문 대기 중 (1개)` 화면을 제공하고, 답변한 뒤 표시가 사라졌다고 확인했다. 19:11:26 갱신 화면에도 같은 세션이 Working인 채 질문 행이 사라진 것을 확인했다. 이 전후 화면 시험은 사용자 제공 캡처·처리 확인에 근거하며 에이전트의 직접 TUI 조작 시험과 구분한다.
- 한계: CLI에서만 수행된 건너뛰기·자동 만료·전송 전 로컬 큐는 기록에 없을 수 있다. 이들 로컬 상태까지 복원한 것은 아니다. 항목 조회는 10초, full 호환 조회는 30초 간격이므로 답변 반영은 다음 정상 조회 때 이루어진다. 사용자 제공 화면에서는 질문 표시와 제거를 확인했으며 전체 Terminal 레이아웃·색상 시험을 대체하지 않는다.
- 실행: `cargo build --release --locked` 후 `.\target\release\codex-session-probe.exe`. fmt/Clippy/전체 테스트/릴리스 빌드/diff 검사와 실제 `info`/`list --scope loaded` 회귀 조회를 통과했다. Codex 작업 변경 API와 답변 전송은 추가하지 않았다.

## 2026-11-16 질문 기록과 실제 입력 대기 표시 구분

- 사용자 보고: 답변 전 `not test`로 작업이 계속됐으나 원래 Codex CLI 질문창과 모니터의 `질문 대기 중 (1개)`가 남았다. 후속 화면에서는 이 수정 대화에 답변한 질문만 사라지고 S22+ 질문은 남았다. CLI의 로컬 만료/건너뛰기나 모델이 답변 없이 진행한 이유를 확인한 것은 아니다.
- 원인과 수정: 이전 표시는 매칭 답변이 없는 기록을 대기로 단정했다. 입력 대기 플래그가 없는 기록은 `질문 기록 · 답변 미확인 (N개)`로 표시하고 확정 대기 강조를 제거했다. 질문과 선택지는 유지하며, 상세에 현재 CLI 대기/건너뛰기/만료를 알 수 없음을 안내한다. 플래그가 있으면 기존 대기 표시를 유지한다. 답변 ID 매칭과 턴 교체/완료/지연 폐기, 공식 Status와 CLI 동작도 유지한다. API와 부작용 계약은 PROTOCOL_AND_STATUS.md 참고.
- 모의 검증: 질문 이후 assistant가 계속 진행하고 명령이 실행 중이어도 답변 없는 기록을 대기로 확정하지 않음, 이후 실제 입력 대기 플래그가 있으면 중복 없이 대기 표시, 답변 일치 후 제거를 한·영에서 확인했다. `cargo test --locked` 89개 통과/실데몬 전용 4개 ignored. `cargo fmt --all --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo build --release --locked`, `git diff --check` 통과.
- 실제 수신: `cargo test --locked live_additional_information -- --ignored --nocapture`에서 S22+ 질문 세션은 진행 턴 질문 기록 1/미매칭 1/activeFlags 빈 배열, 이 수정 대화는 질문 기록 1/미매칭 0/activeFlags 빈 배열을 수신했다. 본문을 출력하거나 저장하지 않았다. 초기 조회에는 ephemeral thread의 turns/queue 미지원 오류도 수신했으며 이를 성공으로 판정하지 않는다. 이후 Loaded 2개 조회에서는 두 세션 모두 정상 수신했다. 릴리스 EXE의 `info`와 `list --scope loaded --range all` 성공, 서버 버전 표시는 0.167.2였다.
- 배포/실행: `..\codex-session-probe.exe`는 실행 중 파일 잠금으로 교체하지 못했다. 프로세스 종료 없이 `..\codex-session-probe-question-fix.exe`에 수정본을 복사했고 릴리스 파일과 SHA-256 일치를 확인했다. 같은 상위 폴더이므로 기존 EXE 옆 data/logs 경로를 사용한다. 실행 명령은 `..\codex-session-probe-question-fix.exe` 또는 `.\target\release\codex-session-probe.exe`다. 기존 실행 중 EXE는 이전 코드다.
- 미검증/범위: 수정본의 실제 터미널 화면 육안 확인, CLI 로컬 질문창 수명, 모델의 답변 대기 강제는 검증/구현하지 않았다. 자동 답변·건너뛰기·작업 중단·질문창 닫기는 수행하지 않았다. 커밋·푸시는 하지 않았다.

### OBS-004 알려진 문제로 유지 (2026-11-16)

사용자 요청에 따라 답변 전 작업 진행과 원래 CLI 질문창 잔존은 **알려진 문제 / 미해결 / 추가 조사 보류**로 기록한다. [OBS-004 전체 재현 경로](troubleshooting/OBS-004-async-question-work-continues.md)에 10:18:19 → 10:19:05 → 10:20:23 → 10:23:18 화면 순서, 실제 수신 데이터, 원본/수정본 EXE와 미확인 조건을 정리했다. 마지막 Ready 화면은 사용자 제공 관측이며 원래 CLI 문제 해결이나 수정본 실행 확인으로 판정하지 않는다. 이전 표시 보완 코드는 유지하며 이번 요청에서는 문서만 갱신했다.


## 2026-11-16 하단 안내를 ? 도움말로 이동

- 선택/모니터 하단의 상시 설명 6줄을 `? 도움말` 한 줄로 축소했다. 그룹 켜짐/꺼짐과 `g/ㅎ 전환` 단축키는 목록 아래 테두리에 유지한다. 저장/연결/로그 오류와 조작 결과 안내는 하단에 계속 표시한다.
- 목록·상세·대화에서 `?`로 도움말을 열고 `?`/Esc/q/ㅂ로 도움말만 닫는다. 방향키/PgUp/PgDn으로 스크롤하며 도움말의 다른 키는 아래 화면에 전달하지 않는다. Ctrl+C 종료와 백그라운드 조회는 유지한다. 대화의 긴 키 안내도 `? 도움말`로 대체했다.
- 요청/응답 필드와 API는 추가·변경하지 않았다. 도움말은 메모리의 표시/스크롤만 변경하며 조회·선택 저장을 직접 요청하지 않는다. 기존 조회 오류 처리는 유지한다.
- 자동 테스트로 도움말 토글·닫기 우선순위·스크롤·선택/필터/갱신 키 차단·Ctrl+C 전달을 확인한다. 실제 Windows 터미널의 키 입력/레이아웃 육안 확인은 미검증이다.
- 검증 결과: `cargo fmt --check`, `cargo test --locked`(90 passed, 4 ignored), `cargo clippy --locked --all-targets -- -D warnings`, `cargo build --release --locked` 통과. 실행: `.\target\release\codex-session-probe.exe`. 이번 UI 변경에서는 실제 데몬 조회/실제 터미널 조작 시험을 별도로 실행하지 않았다.

- 2026-11-16 후속: `?` 도움말의 단축키 표기에서만 한국어 대응 키를 생략했다(예: c/ㅊ → c). 키 처리·그룹 상태 옆 단축키·API/저장 동작은 유지한다. 새 단축키도 영어/한국어 입력을 함께 받는 규칙을 AGENTS.md에 기록했다. 표시 문자열만 변경했으며 실제 터미널 입력 시험은 별도로 실행하지 않았다.
- 후속 검증: `cargo fmt --check` 통과. 기존 `target/release` EXE는 파일 잠금(액세스 거부)으로 교체되지 않았다. `cargo build --release --locked --target-dir target/help-preview`는 통과했으며 새 실행 파일은 `target/help-preview/release/codex-session-probe.exe`다. 기존 프로세스는 종료하지 않았다.


## 2026-11-16 모든 화면 단축키 표기 점검

- 그룹 켜짐/꺼짐의 `g/ㅎ 전환`도 `g 전환`으로 변경했다. 도움말뿐 아니라 모든 화면 안내에서 영어 단축키만 표시한다. 이전 절의 그룹 상태 한국어 단축키 유지 설명은 이 변경으로 대체한다.
- src 전체를 검색해 한국어 단축키 자모가 표시 문자열에 남지 않는지 확인했다. 남은 자모는 입력 처리·개발 주석·입력 테스트다. q/ㅂ, r/ㄱ, f/ㄹ, g/ㅎ, c/ㅊ, n/ㅜ, p/ㅔ 입력 분기는 유지한다. README의 한글 입력 설명은 지원 동작 문서로 유지한다.
- API 요청/응답 필드·예외 처리·CLI 옵션/JSON·선택 저장은 변경하지 않았다. 표시 문자열 변경으로 추가 조회나 쓰기 부작용은 없다. 실제 터미널 육안 검증은 별도 미실시다.
- 최종 검증: `cargo fmt --check`, `cargo test --locked`(90 passed, 4 ignored), `cargo clippy --locked --all-targets -- -D warnings`, `git diff --check` 통과. 별도 help-preview 빌드와 기본 `cargo build --release --locked`도 통과했다. 이번에는 기본 EXE 교체가 성공했으므로 실행은 `.\target\release\codex-session-probe.exe`를 사용한다.


## 2026-11-16 도움말 가독성 개선

- 도움말을 목록 탐색 / 선택과 모니터링 / 닫기와 종료 / 대화 탐색 / 알아두기로 나눴다. 단축키는 노란색·굵게, 구역 제목은 파란색·굵게, 참고 설명은 회색으로 표시하고 체크 기호 색상도 구분한다.
- 도움말 패널은 최대 116칸으로 중앙 정렬한다. 본문 폭 100칸 이상에서는 두 열, 그보다 좁으면 한 열로 전환한다. 설명은 실제 표시 폭으로 줄바꿈하고, 매우 좁은 폭에서는 키 아래로 설명을 배치한다. 닫기/스크롤 키는 하단에 고정하고 스크롤바와 진행률을 유지한다.
- `tui/help.rs::render` 입력은 Frame/표시 언어/이미 수신한 조회 현황/스크롤 위치이며 반환값은 없다. 스크롤 위치만 유효 범위로 제한한다. 네트워크 요청/응답 필드와 조회 예외 처리, 한·영 키 입력·선택 저장·기존 info/list CLI 동작은 변경하지 않았다. API 호출·파일 쓰기 부작용이 없는 표시 함수다.
- 모의 TestBackend에서 한국어/영어, 32/60/80/104/118/160칸 화면의 색상·굵기·고정 안내·끝 스크롤·크기 변경을 검사했다. 본문 폭 24~110칸의 줄 넘침과 단축키 표기 누락도 검사했다. 60×24/118×24 문자 렌더를 확인했으며 실제 Windows Terminal 테마의 육안 확인은 별도 미실시다.
- 최종 실행 결과: `cargo fmt --check`, `cargo test --locked`(92 passed, 4 ignored), `cargo clippy --locked --all-targets -- -D warnings`, `cargo build --release --locked`, `git diff --check` 통과. 실행 명령은 `.\target\release\codex-session-probe.exe`이며 `?`로 새 도움말을 연다. 실제 데몬 조회와 Windows Terminal의 실화면 키 조작은 이번 검증에서 실행하지 않았다.


## 2026-11-16 Enter 상세 스크롤바와 전체 표시

- Enter로 펼친 상세 본문 오른쪽에 청록색 스크롤 손잡이와 회색 트랙을 표시한다. 한 화면에 들어오면 손잡이가 전체를 채우고 하단에 `전체 표시 · N/N · 100%`를 표시한다. 넘치면 `PgUp/PgDn · 시작–끝/전체 줄 · 위치%`로 현재 범위와 위치를 표시한다.
- 상세 본문에만 두 칸을 예약하고 그 폭으로 한글·설정 줄을 다시 계산한다. 요약의 대상/Status/제목/Model/Context/갱신 폭과 포커스 배경은 유지한다. 스크롤바는 테이블 행 안에 들어 있어 참고 부모/다른 세션/테이블 헤더의 위치에 맞춰 움직인다. PgUp/PgDn과 한·영 단축키, Enter/Esc/q의 기존 동작은 유지한다. 도움말에도 상세의 막대/위치 안내를 반영했다.
- `detail_viewport`는 이미 만든 표시 줄·폭·높이 제한·선택적 스크롤 Cell·언어를 입력받아 표시할 줄들을 반환한다. 스크롤을 유효 범위로 제한하며, 높이가 요약+본문+안내보다 작으면 요약을 보존하고 가능한 경우 높이 확장 안내를 표시한다. 네트워크 요청/응답 필드·API 오류 처리·저장 동작은 변경하지 않고 조회/쓰기 부작용이 없다.
- 전체 줄/전체 표시는 현재 수신한 상세를 줄바꿈한 화면 범위다. API의 partial/조회 실패/미확인 사유를 무시하거나 모든 서버 정보가 수신됐다고 주장하는 지표가 아니다.
- TestBackend에서 양 언어, 32/60/80/118칸, 실제 테이블 헤더·앞 세션이 있는 상태의 위/중간/끝 막대 위치, 갱신 시각 보존, 끝 정보 접근, 높이 확장 후 전체 표시와 스크롤 초기화, Effort 색상 보존을 검증했다. 짧은 본문과 1/2/3/4/10줄의 극소 높이도 검증했다. 80×12 문자 렌더를 확인했으며 실제 Windows Terminal 실화면 키 입력/색감은 별도 미검증이다.
- 최종 검증: `cargo fmt --check`, `cargo test --locked`(94 passed, 4 ignored), `cargo clippy --locked --all-targets -- -D warnings`, `cargo build --release --locked`, `git diff --check` 통과. 실행 명령: `.\target\release\codex-session-probe.exe`. 이번 변경의 실제 데몬 조회/실터미널 키 입력 시험은 별도로 실행하지 않았다.


## 2026-11-16 자동 갱신 시 상세 대상 포커스 보존 및 실제 실행

- 기존 목록 포커스는 행 번호만 저장하여 새 Loaded 항목 삽입/정렬 변화 때 다른 Thread를 가리킬 수 있었다. 화면의 현재 Thread ID를 메모리 anchor로 보존하고 갱신 후 같은 ID의 행으로 복원한다. 그룹 변경·좌우 트리 이동은 이동한 ID를 보존하며 화면/기간 전환은 기존처럼 첫 행에서 시작한다. 빈 목록/대상 누락은 유효한 인덱스로 제한한다. 위/아래 이동은 모두 상세 스크롤을 0으로 맞춘다.
- `restore_session_focus` 입력은 TableState/메모리 anchor/새 표시 행/메타데이터이며 반환값은 없다. 표 포커스와 anchor만 갱신한다. API 요청·응답 필드/조회 오류 처리/체크 선택/저장/API 허용 목록에는 변경이 없다. 실제 사용자 보고의 모든 원인을 재현한 것으로 단정하지 않는다.
- 회귀: 새 행 앞 삽입/재정렬/빈 목록 이후 복구에서 Enter 대상 ID 유지, 실제 테이블 스크롤 offset을 유지하며 첫/끝 세션의 긴 상세를 번갈아 표시하는 테스트를 추가했다.
- 실행 명령: `cargo test --locked`(96 passed, 4 ignored), `cargo clippy --locked --all-targets -- -D warnings`, `cargo build --release --locked`, `cargo fmt --check`, `git diff --check` 통과.
- 직접 실행: 새 EXE를 `target/enter-verification-20261116-110928/`로 복사하고 그 폴더에서 `.\codex-session-probe.exe tui`를 PTY 80×24로 실행했다. 기존 데몬의 Loaded 2개를 실제 수신하고 첫 세션 Enter 상세(전체 표시), ↓ 후 둘째 세션 Enter 상세(범위 표시), PgDn 100%/PgUp 복귀, r 갱신 후 같은 상세 유지, ㅂ 상세 닫기, ↑ 후 첫 세션 Enter 재진입/다시 Enter 접기, q 정상 종료(exit 0)를 실제 출력으로 확인했다. 테스트 복사본의 선택은 0개로 유지했고 사용자 선택 파일은 변경하지 않았다.
- 종료 후 같은 복사본으로 `.\codex-session-probe.exe info`가 정상 응답했다(응답 userAgent 0.169.0). 기존 데몬/다른 CLI를 종료·재시작하거나 새 세션을 생성하지 않았다. 새 세션 삽입은 모의 검증이며 실환경 삽입/터미널 폰트·색상 육안/모든 세션 변형은 미검증이다. 과거 Stored 0 vs Loaded 2 관측은 별개로 미해결이다.


## 2026-11-16 전체 스크롤 검토 및 목록 문맥 보존 (최신 동작)

앞선 포커스 수정만으로는 표 시작 행이 남는 문제가 해결되지 않았다. 긴 상세가 표 높이를 전부 차지한 뒤 접혀도 Ratatui TableState의 offset이 그대로여서 앞의 세션이 없는 것처럼 보일 수 있었다. 이번 변경이 앞선 스크롤 배치 설명을 대체한다.

- `detail_height_budget`는 표 본문의 높이와 행 수를 받아 최대 두 이웃 세션(각 최대 2줄의 요약/활동)용 공간을 남기고 상세 높이를 제한한다. 다른 세션이 없으면 전체 높이를 쓴다. 극소 높이에서는 상세보다 요약을 우선한다.
- `session_row_lines`에서 표시 줄을 만들고 높이를 함께 계산한다. `backfill_table_offset`은 현재 offset·포커스·실제 행 높이를 보고 남는 공간에 앞의 행을 다시 채운다. 포커스가 창 밖이면 Ratatui의 기본 포커스 이동에 맡긴다. 행이 2줄보다 작은 화면 공간에 들어가야 할 경우 활동 미리보기보다 요약 한 줄을 우선한다. `visible_session_count`는 실제 행 높이로 보이는 세션 수를 계산한다.
- 긴 목록에는 표 오른쪽 테두리에 별도 목록 스크롤바를 표시한다. 상세의 막대는 상세 본문 안에 유지한다. 상세를 접거나 데이터가 줄거나 창이 커졌을 때 offset을 복원한다. ID anchor는 자동 갱신 중 포커스를 계속 보존한다. 트리 접기로 상세 대상이 표시 행에서 사라지면 보이지 않는 상세 스크롤 상태를 닫는다. 체크 선택/저장된 ID는 바꾸지 않는다.
- 목록(상세 닫힘) PgUp/PgDn은 보이는 세션 수, 상세/대화/도움말 PgUp/PgDn은 각 실제 본문 높이를 사용한다. Home/End는 각 대상의 처음/끝으로 이동한다. 기존 n/p 서버 이력 페이지·방향키·한·영 별칭·Ctrl+C·q/Esc 닫기 순서는 유지한다. 도움말과 README에 구분을 반영했다. 마우스 캡처/휠은 추가하지 않았다.
- 위 함수들은 화면의 줄/높이/표 상태를 다루는 순수 계산 또는 메모리 상태 변경이다. RPC 요청/응답 필드·오류 처리·5초 조회·세션 수명·파일 저장 정책은 변경하지 않았다. 기존 공식 읽기 API 외 추가 호출이나 상태 변경 API 사용은 없다.

검증:

- `cargo test --locked`: 99 passed, 4 ignored. `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo build --release --locked`, `git diff --check` 통과.
- 회귀에서 이전 offset=1/선택=1에 2개의 짧은 행이 남는 상황을 재현해 offset=0 복원을 검사했다. 20행/부분 viewport에서도 포커스를 숨기지 않는 backfill을 검사했다. 실제 표 렌더를 유지한 첫/끝 세션의 상세 열기/접기 왕복을 검사한다.
- 양 언어 × 폭 32/60/80/132 × 표 높이 10/12/20/24/40 × 첫 상세/끝 상세/접힘 조합 120개에서 두 세션의 갱신 열과 가시성·offset을 확인했다. 가장 좁은 폭은 기존처럼 제목을 축약하므로 ID 문자열 대신 갱신 열 2개를 확인한다. 기존 help/대화의 끝 스크롤·줄바꿈·리사이즈·색상·저장·모의 재접속 회귀도 포함한다.
- 직접 실행: `target/scroll-review-20261116-111958/`에 새 EXE 복사본을 만들고 `mode con cols=132 lines=22; .\codex-session-probe.exe tui`로 PTY를 실행했다. 실제 Loaded 2개(Needs input/Working)를 수신했다. 각 세션 상세 열기 시 다른 세션을 함께 표시, 닫은 후 두 행 복원, 상세 PgDn/End 100%·Home 복귀, r 갱신, 도움말 End/Home 복귀, 대화 End(412줄의 끝)/PgUp, q 대화 닫기, 복사본에서만 두 대상 선택/Tab 모니터/Enter/ㅂ 닫기/Tab 선택 복귀/g 전환/Home/End/q 정상 종료(exit 0)를 확인했다. 질문에 답하거나 승인하지 않았다.
- 두 번째 직접 실행: 같은 복사본에서 `mode con cols=80 lines=18; .\codex-session-probe.exe --lang=eng tui`. 좁고 낮은 화면에서도 첫/끝 상세에서 두 세션 요약 보존, PgDn 1–4→5–8 및 End 100%, 도움말 End, 원래 상세로 복귀 후 ㅂ/q 정상 종료(exit 0)를 확인했다. 종료 후 같은 복사본의 `info`가 정상 응답했다(userAgent 0.169.0).
- 실환경 대화 `n`은 후속 cursor가 없어 이동하지 않았다. 실제 여러 서버 페이지 이동/실환경 새 세션 삽입/장시간 부하/모든 Windows 터미널 테마·폰트는 이번 실행으로 검증했다고 주장하지 않는다. API 페이지·새 세션 삽입·재접속은 기존/추가 모의 검증과 구분한다. 기존 데몬/다른 CLI는 생성·종료·재시작하지 않았다. 사용자 선택 파일은 그대로이며 검증 복사본의 data/와 logs/만 사용했다. 과거 Stored 0 vs Loaded 2 원인은 미해결이다.

## 2026-11-16 1안 결정 기록 — 실행 미착수

- 확정: Adapter는 Rust로 작성하고 std::process::Command로 네이티브 claude.exe의 공식 JSON 조회를 호출한다. 별도 JS/TS helper와 cmd/PowerShell 경유는 사용하지 않는다.
- 공식 문서에서 agents --json 목록 조회의 존재를 확인했다. 로컬 설치 버전의 동작·coverage·supervisor 무시작·파일 부작용은 아직 검증하지 않았다. 구현 경로는 AP0 조건 통과 전 비활성으로 둔다.
- 이번 변경은 문서뿐이다. Claude 실행·세션 생성/재개·supervisor 시작/종료·새 API·코드 수정은 하지 않았다. 기존 작업 트리의 선행 정리 변경은 유지했다.
- 검증: git diff --check. 코드 테스트는 이번 문서 변경으로 재실행하지 않았다. 사용자 지시에 따라 업데이트 후 대기한다.

## 2026-11-17 미니 모니터링

Tab은 선택 ↔ 미니 모니터링 왕복을 유지한다. 기본 행은 아이콘·상태명·Context 막대와 비율·갱신 시각 한 줄이며 Enter로 모델/Effort/활동 등 기존 상세를 펼친다. 미니 상단은 모드·선택 수·갱신 여부로 압축하고 주간 한도는 선택 화면에서 확인한다. 제목은 목록 열에서 빼고 포커스된 세션 제목을 대상 고정 · Tab 안내 옆에 표시한다. 폭 42 미만은 갱신 시각을 생략하고 Context를 우선한다. 그룹·참고 부모·선택 잠금·대화·도움말의 키 처리와 메모리 선택 정책은 유지한다.

기호는 ● Working / ✓ Ready / ? Needs input / × Error / ○ Inactive / ! Unavailable / ~ Stale다. 선택 체크 [✓]와 Ready 기호는 구분하며 한·영 도움말에 범례를 둔다. 화면 안내에는 영어 키만 표시하고 두벌식 입력은 유지한다.

조회 메서드·요청 필드·응답 필드·예외 처리·조회 부작용 경계는 변경하지 않는다. 추가 API, 파일 저장, 기본 로그, 새 의존성은 없다. 이전 일반 모니터 화면 설명은 이 절로 대체한다.

### 미니 모드 검증 결과

- `cargo test --locked`: 105 통과, 실환경 opt-in 4개 ignored. 미니 상태 7종·폭 32/40/59/60/80/118의 열 생략·폭 제한, 접힌 행의 활동 숨김/펼친 상세, 기존 도움말 렌더링·스크롤 회귀 포함.
- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo build --release --locked`, `git diff --check`: 통과.
- `.\target\release\codex-session-probe.exe info`: 기존 데몬 연결 성공. `list --scope loaded --range all --json`: 실제 Loaded 2개 수신. Stored 조회 및 과거 Stored 0 원인 검증은 하지 않음.
- `tui` 직접 PTY 실행은 도구의 PowerShell 생성 액세스 거부로 실패. 별도 Windows ConPTY 시험도 앱의 interactive terminal 검사에서 종료되어 실제 Tab/Enter/도움말 키 입력·글꼴 육안 검증은 미완료다. 보호 정책은 변경하지 않았다.
- 실행 명령: `.\target\release\codex-session-probe.exe tui`. `--debug-logs` 없이 실행했으며 기존 데몬/CLI를 종료하거나 재시작하지 않았다.

### 미니 제목·Context 후속 수정

미니 제목 열을 제거하고 현재 포커스 제목을 대상 고정 · Tab 안내 옆으로 이동했다. Context는 15칸의 막대·비율을 유지하며 폭 42 미만에서는 갱신 시각을 숨긴다. 극소 폭에서는 Context도 가용 폭으로 잘린다. 제목·막대·비율·폭 제한 테스트를 갱신했다. cargo test --locked: 106 통과, 4 ignored. fmt --check, Clippy -D warnings, release 빌드 통과. 실제 터미널 키 입력은 앞선 실행 제약으로 미검증이며 이번 수정은 렌더링 테스트로 확인했다. API/CLI/저장 정책 변경 없음.

미니 화면 후속 변경: 별도 상단 박스를 없애고 목록 상단 테두리에 `미니 모니터링 · 선택: N`을 표시한다. 세션 제목과 대상 고정 안내는 표시하지 않는다. 하단 그룹 상태 테두리 안내를 제거하고 `g 그룹 전환  ? 도움말`만 남긴다. Tab/Enter/c 등 입력 동작과 Context 막대·%는 유지한다. 이 설명이 이전 미니 헤더·제목 표시 설명보다 우선한다.

### 2026-11-17 실제 미니 TUI 실행 검증

앞선 미검증 기록을 보완한다. 새 release EXE를 Windows ConPTY(118×30)에서 실제 기존 데몬에 연결해 한·영 각각 실행했다. 콘솔 입출력 핸들을 읽기/쓰기 모드로 연 시험 launcher를 사용해 종전 대화형 검사 문제를 해결했다. 제품 코드의 검사나 보호 정책을 우회·변경하지 않았다. 시험 launcher/스크립트/VT 해석용 pyte는 gitignored target/ 안에만 두었다.

Space로 기존 Loaded 2개 직접 선택 → Tab 진입에서 한·영 모드·선택 2개 테두리, 별도 상단 박스/대상 고정/세션 제목 제거, Context 막대·% 두 행, 하단 g와 ?만 표시됨을 실제 터미널 출력의 VT 화면으로 확인했다. g 그룹 전환, ? 도움말 열기, q 도움말 닫고 복귀, Enter 상세 열기/접기, Tab 선택 복귀, q 정상 종료(exit 0)도 각각 통과했다. 조회 중 상태 변화(Working/Ready)도 수신했다. 세션 시작·중단·답변·승인은 하지 않았다. 실제 글꼴의 픽셀 화면 검증과는 구분한다.

실행 경로: `.\target\release\codex-session-probe.exe --lang eng tui`, `--lang kor tui` (시험 launcher 경유). 재현 도구: `python target/mini_smoke.py` 및 `python target/mini_smoke_ko.py` (launcher 언어를 해당 실행에 맞춤). 로그 옵션은 사용하지 않았다.

하단 전환 안내 보완: 미니 하단은 `Tab 선택  g 그룹 전환  ? 도움말`, 선택 하단은 `Tab 미니 모니터링  g 그룹 전환  ? 도움말`이다. 선택 화면 상단의 긴 Tab 전환 문구는 제거하고 모드·기간·선택 수·화면 밖 선택 수는 유지한다. 키 처리/API/저장 정책은 동일하다.

하단 Tab 안내 검증: cargo test --locked 106 통과(4 ignored), Clippy 통과. 기존 EXE 사용 중 빌드 실패 후 사용자가 종료하여 기본 target/release 재빌드 성공. 새 EXE 실제 ConPTY 실행에서 선택 상단 화살표 제거/선택 하단 Tab 안내/미니 하단 Tab 선택·g·? 표시, 그룹·도움말·상세·Tab 복귀 및 정상 종료를 확인했다.

미니 최종 표시 변경: 상단 테두리는 선택 수 대신 기존 주간 한도 표시(막대·남은 비율·초기화 날짜, 복수 버킷 포함)를 사용한다. 미수신·오류는 기존 한도 안내를 유지한다. Tab/g/? 안내는 하단 테두리에 표시하며 오류 안내는 별도 유지한다. 이전 선택 수/외부 하단 안내 설명보다 우선한다.

v0.4.1 최종 실측: 118×30 ConPTY에서 `미니 모니터링 · 주간 한도 11/18 19:28 [██░░░░░░░░] 21%` 상단과 `└Tab 선택  g 그룹 전환  ? 도움말` 하단 테두리 표시를 확인했다. Context 두 행, 그룹·도움말·상세·Tab 복귀·정상 종료 통과. 배포 빌드는 target/release-v0.4.1/release/codex-session-probe.exe이다.
