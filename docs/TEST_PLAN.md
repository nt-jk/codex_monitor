# 검증 계획 (Windows / Codex daemon 0.167.0)

> **2026-11-16 개발 로그 옵션(과거 자동 로그 설명보다 우선):** 파일 로그는 기본 꺼짐이다. 전역 CLI 옵션 `--debug-logs`를 명시한 실행에서만 기존 진단 이벤트를 EXE 옆 logs/에 기록한다. 옵션이 없으면 폴더 생성·기존 로그 접근·보존 개수 정리를 하지 않는다. API 계약과 조회 동작은 그대로이며 data 저장은 계속 금지한다.


> **2026-11-16 저장 정책 변경(이전 저장/복원 요구보다 우선):** `data` 저장·복원 기능을 모두 제거했다. 선택 ID·순서·표시 이름·기간 필터는 현재 실행의 메모리에서만 유지한다. 매 실행 시 빈 선택·전체 기간으로 시작한다. 뷰어가 저장하는 파일은 EXE 옆 `logs/`의 진단 로그뿐이다. 기존 선택 JSON은 읽거나 수정·이관·자동 삭제하지 않는다. 아래 선택 JSON/v1→v2 이전·재실행 복원·저장 오류 관련 설계 및 시험 기준은 과거 기록이며 현재 요구사항에서 제외한다. Space 선택, 필터 전환 중 선택 유지, 새 세션 자동 선택 금지, 기존 CLI/API 경계는 유지한다. 빌드 전체 정리 도구는 기존 사용자 파일을 보호하기 위한 구버전 data 보존만 유지하며 새로운 data는 생성하지 않는다.


## 2026-12-23 · Windows 11 x64

PowerShell의 비승격 콘솔에서 실행한다. Chrome과 WebView2가 필요하다. 마지막 명령은 모의 세션으로 실제 창 두 개를 연다.

```powershell
.\build.bat
cargo fmt --all -- --check
cargo test --locked
cargo test --locked --features desktop
cargo clippy --all-targets --locked --features desktop -- -D warnings
python -m pip install --target target/portable-tests/m3-tools playwright==1.60.0 websockets==15.0.1
$env:PYTHONPATH = "target/portable-tests/m3-tools"
python -B tests/dashboard.py
python -B tests/desktop.py --show-windows
```

Windows Python의 AF_UNIX 주소 변환 제약 때문에 모의 서버만 Winsock bind/accept를 사용한다. 시험 경로는 UTF-8 기준 소켓 이름 포함 108바이트 미만이어야 한다. 웹·앱은 기존 Ctrl+C와 함께 Ctrl+Break로도 종료된다. 검사는 별도 그룹으로 시작한 모니터에만 Ctrl+Break를 보낸다. 데몬 요청·응답 필드, 예외 처리와 읽기 전용 조회 범위는 그대로다.

Windows 11 Pro 10.0.26300, Rust 1.100.1 MSVC, main e199f89 기반 변경분에서 기본 및 desktop 각각 132개 통과, 4개 제외. 포맷·Clippy·릴리스 빌드와 Chrome 외부 한국어·내장 영어 UI 검사 통과. WebView2 두 창에서 한글·공백 UI 경로, 인증, 선택 분리, 대화, 재로드, 종료를 확인했다. ConPTY에서 TUI 기간 전환과 종료도 확인했다.

실제 데몬 0.179.0은 info로 연결했다. 웹은 세션 2개, 선택 0개, 약 5초 뒤 갱신과 한도 수신을 확인했다. 독립 EXE는 연결됨·0개 선택을 표시하고 창 닫기 후 코드 0으로 종료했다. WebView2 자체 폴더 생성은 관측했지만 전체 파일 감사, 장시간 부하와 OS 입력기 조합은 미검증이다. 과거 Stored 0 vs Loaded 2는 미해결이다.

## 2026-12-21 · M3.1 독립 창

기본 검사와 아래 명령은 GUI 창을 열지 않는다. `desktop`을 켠 테스트도 도움말·잘못된 UI 경로를 확인하고, 격리한 로컬 서버에 SSE 연결이 남아 있어도 종료 신호가 포트를 해제하는지 검사한다.

```sh
./build.sh
cargo test --locked --features desktop
cargo clippy --all-targets --locked --features desktop -- -D warnings
plutil -lint 'target/release/Codex Monitor.app/Contents/Info.plist'
codesign --verify --strict 'target/release/Codex Monitor.app'
```

**선택 검사에는 실제 창 두 개가 열린다. 다른 앱에서 입력 중일 때 실행하지 않는다.** [독립 창 검사](../tests/desktop.py)는 Mac의 릴리스 실행 파일과 M3의 테스트용 `websockets` 패키지를 사용한다. 창 검사를 명시한 경우만 실행한다.

```sh
PYTHONPATH=target/portable-tests/m3-tools python3 -B tests/desktop.py --show-windows
```

- 실행별 모의 소켓과 UI 복사본에서만 동작한다. 검사 코드는 복사본에만 추가한다. 초기 SSE, 키 없는 요청 거부, URL·웹 저장소, 세션 선택, 두벌식·영문 키 이벤트, 세로 화면, 대화, 외부 CSS 수정, 문서 재로드 후 선택 유지와 상세 요청을 검사한다.
- 두 번째 프로세스 종료 후 첫 번째가 살아 있는지 확인한다. 테스트가 생성한 자식에만 SIGINT를 보낸다. 표준 출력에 링크가 없고 오류 출력에 키가 없는지 확인한다.
- 수동 검증 항목은 Finder 더블클릭, 다른 앱 입력 중 강제 활성화 여부, 최소화 후 복귀, 실제 한글 입력기, `⌘R`, `⌘W`, `⌘Q`다. 기존 데몬이나 다른 모니터를 테스트 종료 대상으로 삼지 않는다.

## 2026-12-21 · M3 웹 대시보드

아래 M2의 Rust 검사 명령을 그대로 실행한다. [웹 통합 테스트](../tests/web.rs)의 `tree_references_and_private_details_preserve_read_only_boundaries`가 참고 부모, 대기 플래그 우선순위, 독립적인 큐 갱신, 질문과 답변 ID 대조, 필터 적용 후 권한 회수와 공통 응답의 본문 제외를 확인한다. 실행 파일을 최신 소스로 다시 빌드한 후 브라우저 검사를 진행한다.

[브라우저 검사](../tests/dashboard.py)는 macOS·Linux용 선택 테스트다. Python 3.9 이상과 설치된 Google Chrome을 사용한다. Python 패키지는 테스트 전용이며 앱 실행과 UI 수정에는 필요 없다. 프로젝트 루트에서 실행한다.

```sh
./build.sh
python3 -B -m pip install --disable-pip-version-check --no-cache-dir --target target/portable-tests/m3-tools 'playwright==1.60.0' 'websockets==15.0.1'
PYTHONPATH=target/portable-tests/m3-tools python3 -B tests/dashboard.py
```

- `--demo`를 마지막 명령에 붙이면 합성 세션 7개와 누락 부모를 제공하는 외부 UI가 열린다. 출력된 로컬 주소를 직접 브라우저에서 열고 `ui/` 수정 후 새로고침한다. 종료는 실행한 터미널의 Ctrl+C다. 데모만 실행할 때는 websockets만 필요하다.
- 자동 검사는 모의 소켓과 웹 프로세스를 직접 띄운다. 실제 데몬을 사용하지 않는다. Chrome 샌드박스를 켠 상태에서 외부 한국어 UI와 내장 영어 UI를 각각 새로 시작한다. 빈 목록과 한도 미제공 → 목록 조회 → 접기·선택 → 오늘·7일 필터 → 세로 보기 → 목록 전환 → 상세·질문 → 대화 페이지 → 연결 단절·복구를 확인한다. 선택 변경은 서버 응답 후 컨트롤이 다시 활성화될 때까지 기다린다.
- 다른 탭의 선택과 독립 상세를 비교한다. 두 탭에서 같은 활동을 열면 진행 턴 확인과 마지막 재확인만 발생한다. 대기 플래그가 없어진 경우의 답변 미확인 표시, 실제 합성 답변이 추가된 뒤 질문 제거, 지연된 대화 닫기와 다른 세션 열기를 검사한다.
- 영문 키와 두벌식 이벤트, 조합 중과 키 반복, 도움말, 긴 한글과 HTML 모양 문자열, 320~1320px 폭, 강제 색상 모드와 기본 글꼴 200%, 브라우저 저장소 및 외부 요청을 확인한다. 조합 이벤트 주입과 OS 입력기 시험은 구분한다.
- 실제 데몬 확인은 별도로 기본 소켓에서 `./target/release/codex-monitor web`을 실행해 목록과 한도의 수신, 빈 선택과 다음 갱신을 확인한다. 테스트한 프로세스만 종료한다. 실제 제목·본문·접근 키가 포함된 화면은 예시나 검사 기록에 남기지 않는다.

## 2026-12-21 · M2 로컬 웹 서비스

의존성을 처음 받을 때는 `--offline`을 생략한다. 대상별 컴파일 검사는 해당 Rust 타깃이 필요하다. 아래 자동 테스트는 모의 소켓만 사용한다.

```sh
cargo fmt --all -- --check
cargo test --locked --offline --lib web::
cargo test --locked --offline --test web
cargo test --locked --offline
cargo clippy --all-targets --locked --offline -- -D warnings
cargo check --all-targets --locked --offline --target x86_64-pc-windows-msvc
cargo check --all-targets --locked --offline --target x86_64-unknown-linux-gnu
./build.sh
```

- [웹 모듈](../src/web/tests.rs)에서 파일 교체, 인코딩과 경로 이탈, 링크, 외부 파일 누락, 알 수 없는 필드, 주간 한도 만료와 0%, 64 KiB UTF-8 경계를 검증한다. [공통 모니터](../src/backend/tests.rs)에서 중복·숨김·사라진 후보, 순서와 선택 잠금을 확인한다.
- [실행 파일 테스트](../tests/web.rs)는 전용 UDS와 루프백을 연다. Host·Origin·키 누락 및 불일치, 실행 간 키 재사용, 임의 메서드·경로, 요청 한도, 연결 실패 노출 범위를 검사한다. SSE 두 개와 스냅샷 조회가 세션 폴링을 추가하지 않는지 5초 주기를 기다려 검사한다. 한 구독자의 읽기를 늦추고 재연결해 같은 최신 상태를 비교한다. 다른 대화 요청의 응답 순서를 뒤집고 반복 커서와 본문 분리를 검사한다.
- 브라우저 수동 검증은 `codex-monitor web --socket <절대 모의 소켓 경로>`와 여기에 `--ui ./ui`를 붙인 실행에서 같은 합성 응답을 사용한다. 각 주소를 두 탭에서 열고 상태·기간·선택·모니터 전환을 비교한다. 서로 다른 대화·이전 페이지, 제목과 메시지의 HTML 모양 문자열, 좁은 창의 가로 넘침, 변경한 CSS의 외부 모드 반영, 외부 네트워크 요청 및 저장소 사용 여부를 확인한다.
- 실제 데몬 시험은 별도로 한다. 운영 중인 데몬에서 읽기 전용으로 SSE 두 연결의 최초·자동 갱신 결과를 비교한다. 시험용 웹 프로세스만 Ctrl+C로 닫고 포트와 `codex-monitor info` 결과를 확인한다. 링크, 원본 상태와 본문은 기록하지 않는다. [M2 결과](UI_MILESTONES.md)에 실수신과 미검증 항목을 구분해 둔다.

## 2026-12-21 · M1 공통 백엔드 회귀

프로젝트 루트에서 실행한다. 아래 검사는 기본 데몬에 접속하지 않는다. Windows 대상 검사는 해당 Rust 타깃이 설치된 환경에서 실행한다.

```sh
cargo fmt --all -- --check
cargo test --locked --offline --test cli
cargo test --locked --offline --lib backend::tests
cargo test --locked --offline
cargo clippy --all-targets --locked --offline -- -D warnings
cargo build --release --locked --offline
cargo check --all-targets --locked --offline --target x86_64-pc-windows-msvc
cargo check --all-targets --locked --offline --target x86_64-pc-windows-gnullvm
```

- `tests/cli.rs`와 `src/backend/tests.rs`는 [공통 모의 소켓](../tests/support/mod.rs)을 사용한다. 전자는 실행 파일의 표준 출력·표준 오류·종료 코드를 확인하고 후자는 터미널 없이 실제 모니터를 구동한다.
- 후보 3개에서 c, a 순으로 선택한다. 기간을 바꾼 뒤 새 후보와 c 조회 오류를 함께 주입한다. a는 Ready, c는 마지막 성공 시각을 유지한 Unavailable이어야 한다. 재접속 후 후보 목록을 다시 요청하지 않고 c와 a만 읽는지 확인한다. 마지막 성공 후 15초와 16초의 상태를 비교한다.
- `history::tests`에서 대화·페이지를 바꾼 뒤 늦은 응답을 폐기하는지, `tui::conversation::tests`에서 반복 커서와 긴 UTF-8 메시지를 처리하는지 검증한다. 전체 실행에는 TUI 표시, 단축키, 활동·큐, 허용 메서드, 저장 금지와 로그 정책 검증도 포함된다.
- [M1 결과와 별도 가상 터미널 시험](UI_MILESTONES.md)은 운영체제별 실제 데몬 시험과 구분한다.

## 상세 펼침과 포커스 배경

- Enter로 상세를 펼친 상태와 접힌 상태 모두, 포커스된 세션의 기본 목록 한 줄만 회색 배경이어야 한다. Thread ID/Context/상세/줄바꿈된 상세는 기본 배경을 유지한다.
- 한·영에서 첫 세션과 다음 세션으로 포커스를 옮겨 확인한다. 방향키 이동과 스크롤은 상세 줄이 아닌 세션 단위이며 기존 펼침 동작을 유지한다. 체크·상태·Context 전경색도 보존한다.

## TUI 타이틀의 OS 표기

- 선택, 미니 모니터링, 세로 보기의 제목 앞에 실행 환경에 맞는 `[Windows]` 또는 `[Linux]`가 표시되는지 확인한다. 한국어와 영어를 각각 사용하고 터미널 폭을 24칸으로 줄여서도 확인한다.

## 주간 한도 및 컨텍스트 회귀 기준

- 세션 기록 보완: 데몬이 반환한 path 하나만 읽고 session_meta ID/파일명/저장 범위를 검증한다. 동시 writer, 미완성 마지막 줄, null/음수/형식 오류, 파일 무변경, 끝부분 1 MiB 범위를 시험한다. 양 언어의 출처/기록 시각도 확인한다.
- 기본 테스트는 실제 Codex 데몬이나 실제 기록 파일을 읽지 않는다. 선택 실행인 `cargo test --locked backend::tests::real_readonly_context_snapshots -- --ignored --nocapture`는 기존 데몬의 Loaded 목록과 공통 모니터의 세션 worker로 기록 스냅샷을 읽으며 데몬을 생성/재시작하지 않는다. 기본 실행에서는 ignored이다.
- 주간 창이 primary/secondary 어느 쪽에 있든 기간 10080분으로 식별. 멀티 버킷, null/미제공, API 오류/잘못된 응답, 음수 사용률, 100% 초과 사용률을 구분한다.
- 오래된 응답/초기화 시각 경과 시 이전 잔여 %를 현재 값으로 보여주지 않는다. 한국어·영어의 잔여 비율과 KST 시각을 확인한다.
- 느린 주간 조회 중에도 별도 연결의 세션 상태 조회가 완료된다. 주간 오류 후 다음 요청에서 새 핸드셰이크와 정상 비율을 수신한다. 실제 데몬 중단은 하지 않는다.
- Thread별 토큰 알림 라우팅, 최신 스냅샷 교체, 다른 Thread 분리, 재연결/읽기 실패 후 이전 값 제거, 잘못된 알림 무시를 확인한다.
- 컨텍스트 한도/최근 요청 토큰과 누적 토큰을 혼동하지 않는다. 알림 없음은 미수신이며 0으로 대체하지 않는다. 양 언어의 상세 렌더링을 확인한다.
- 허용 목록에서 세션 변경/승인/계정 변경/한도 reset API 및 includeTurns:true를 차단한다. info/list CLI 결과·포터블 저장 회귀는 유지한다.

## 연결 단절/복구 모의 테스트 (2026-11-12)

`cargo test --locked backend::tests -- --nocapture`로 실행한다. `src/backend/tests.rs`는 공통 모니터의 백그라운드 worker와 `Client::connect`를 그대로 사용하되, `target/portable-tests/<임의값>/mock.sock`에 테스트 전용 UDS/WebSocket 서버를 연다. 기본 소켓 탐색은 사용하지 않으며 실제 Codex 데몬과 연결·중단·재시작하지 않는다. Windows에서는 실제 클라이언트의 상대 사용자/비관리자 토큰 검증도 통과해야 한다.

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

## 실행 명령

```powershell
cargo fmt --check
cargo test
cargo build --release --locked
.\target\release\codex-monitor.exe info
.\target\release\codex-monitor.exe list --scope loaded
.\target\release\codex-monitor.exe list --range today
```

테스트 자동화는 Codex CLI 데몬을 중단/재시작하지 않는다.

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


## ? 도움말 회귀 기준 (2026-11-16)

- 양 언어의 기본 하단은 `? 도움말`/`? for help`이며 그룹 켜짐/꺼짐, 오류·조작 안내는 유지한다.
- 목록/상세/대화에서 ?로 열고 ?/Esc/q/ㅂ로 도움말만 닫는다. 기존 선택·펼침·대화 페이지/스크롤을 보존한다. 도움말에서는 Space/Tab/f/g/r/c가 아래 화면에 적용되지 않으며 방향키/PgUp/PgDn으로 도움말만 스크롤한다. Ctrl+C는 앱 종료다.
- 좁거나 낮은 터미널에서 줄바꿈·스크롤로 키/자동 저장/추가 정보 조회 현황/Loaded 의미/로그 경로를 읽을 수 있어야 한다. 도움말 중에도 기존 폴링은 계속한다.
- `help_consumes_keys_and_closes_before_underlying_view`는 키 처리 모의 검증이며 실제 터미널 육안 검증과 구분한다. 기존 CLI 옵션·JSON·읽기 전용 API는 그대로다.

- 2026-11-16 후속 기준: 도움말뿐 아니라 그룹 상태를 포함한 모든 화면 안내에서 영어 단축키만 표시한다. 한국어 두벌식 별칭은 입력 처리에서 계속 지원한다. 소스 전체의 한글 자모 검색으로 표시 문자열과 입력 처리/주석/테스트를 구분해 누락을 확인한다.


### 도움말 색상·레이아웃 회귀 (2026-11-16)

- `cargo test --locked tui::help`로 표시 폭·색상·굵기·스크롤/크기 변경을 모의 검증한다. 기본 테스트는 데몬 연결 없이 TestBackend만 사용한다.
- 양 언어에서 목록/선택/닫기/대화/참고 구역과 모든 키를 보존한다. 영어 키 표기만 사용하고 실제 한글 입력 분기는 유지한다.
- 본문 폭 24/26/32/54/74/94/100/110에서 설명 줄 넘침과 단축키 강조를 검사한다. 100칸부터 두 열, 그 미만은 한 열이며 좁은 열은 키/설명을 위아래로 배치한다.
- 화면 폭 32/60/80/104/118/160에서 단축키 노란색·BOLD, 구역 제목 파란색, 하단 고정 닫기/스크롤 키, 끝의 로그 안내·100% 도달, 높이 확장 후 스크롤 보정을 확인한다. 실제 터미널의 테마/폰트와 키 입력 시험과는 구분한다.


## Enter 상세 스크롤바 회귀 (2026-11-16)

- `cargo test --locked detail_scrollbar`는 실제 데몬 없이 운영 session_row와 테이블 렌더러를 TestBackend로 시험한다. 헤더와 다른 세션이 있는 표에서 상세 막대가 본문의 오른쪽 안에 배치되고 요약·갱신 시각·포커스 배경을 보존해야 한다.
- 한국어/영어, 폭 32/60/80/118에서 줄바꿈된 본문의 위/중간/끝을 확인한다. 막대가 아래로 이동하고, 끝의 정보에 접근하며, 위치/줄 범위가 유효해야 한다. 막대는 청록, 트랙은 회색이고 기존 Effort 색은 보존한다.
- 높이를 늘려 모두 들어오면 막대 전체가 채워지고 전체 표시·N/N·100%를 표시해야 한다. 짧은 본문/극소 높이/본문 변경·창 크기 변경에서 스크롤 범위를 넘지 않으며 요약은 유지한다. 전체 표시는 수신된 화면 정보의 끝이라는 의미로 API coverage와 구분한다.
- 기존 PgUp/PgDn, 방향키 세션 이동, Enter 접기, q/Esc 닫기, 한국어 대응 입력은 유지한다. 실제 터미널의 키 입력과 육안 시험 여부는 자동 렌더 검증과 구분해 보고한다.


### 갱신 중 Enter 대상 보존 (2026-11-16)

- `refreshed_rows_keep_enter_target_by_id_instead_of_row_number`: 새 Loaded 항목이 앞에 삽입되거나 정렬이 바뀌어도 현재 Thread ID와 Enter 대상을 보존한다. 빈 목록/재등장 시 유효한 행을 선택한다.
- `long_details_open_for_first_and_last_session_with_persistent_table_offset`: TableState의 스크롤 offset을 유지한 채 첫/끝 세션의 긴 상세를 번갈아 열어 요약·상세·범위 안내가 실제 렌더되는지 검사한다.
- 직접 PTY 실행으로 실제 Loaded 여러 세션의 Enter/↑/↓/PgUp/PgDn/r/ㅂ/q를 확인한다. 새 세션 생성을 시험 목적으로 요청하지 않으며, 실환경 삽입과 모의 삽입 결과를 구분한다. 최신 실제 실행 결과는 CURRENT_IMPLEMENTATION.md를 참고한다.


## 전체 스크롤 회귀 (2026-11-16 최종)

- 실제 행 높이와 TableState offset을 유지한 채 첫/끝 상세 열기·접기·포커스 이동을 반복한다. 양 언어, 폭 32/60/80/132, 표 높이 10/12/20/24/40에서 이웃 요약을 유지하고 접힘 후 빈 공간을 채워야 한다. 한 줄 공간에서는 활동 미리보기보다 요약을 우선한다.
- offset=1에 첫 행이 숨고 두 짧은 행이 전부 들어갈 공간이 생기는 조건을 재현한다. 자동 backfill은 앞 행을 복원하되 선택된 행을 숨기거나 체크 선택을 바꾸지 않아야 한다. 긴 목록은 목록용 바가 있으며 상세용 바와 영역을 분리한다.
- 목록 PgUp/PgDn은 실제 보이는 세션 수, 상세/대화/도움말은 본문 높이를 사용한다. Home/End는 현재 스크롤 대상의 끝점으로 이동한다. 대화 n/p 서버 페이지와 화면 스크롤을 혼동하지 않는다. 도움말은 목록 키를 소비하고 닫을 때 이전 상세 스크롤을 유지한다.
- 원본 선택 파일과 실행 중 작업에 영향을 주지 않는 EXE 복사본으로 한국어 132×22, 영어 80×18 실제 PTY 키 조작을 확인한다. 모든 터미널/폰트/부하까지 완전 검증됐다고 기록하지 않고 CURRENT_IMPLEMENTATION.md에 수신/모의/미검증을 구분한다.

## 2026-11-16 선행 정리 회귀

- 세션 5초/계정 60초 조회 중 갱신 요청은 하나로 합쳐 완료 직후 실행하고 다음 주기를 지킨다. Tab/Esc도 최신 화면 조건으로 후속 조회한다.
- 선택 화면에서 Loaded에 없는 선택도 표시하고, 메타데이터 없이 Space로 해제한다. 모니터에서는 선택 편집을 계속 잠근다. 새 발견은 자동 선택하지 않는다.
- CLI 옵션·Codex JSON·공식 Status·한영 입력·영어 안내·data 미접근·기본 logs 미접근을 보존한다.
- Claude 회귀표의 저장/복원/v1-v2 항목은 과거 설계다. 현재는 메모리 유지와 재실행 초기화를 검증한다.

## 통합 관측 계획 rev.2 — 허점 회귀 기준 (미구현)

[3가지 후보 계획](OBSERVATION_ARCHITECTURE_PLAN.md)의 T01~T12가 새 관측 경로의 시험 기준이다. 세 후보는 같은 미검증 Claude Mod 경로에 의존하므로 공통 S0 gate 실패를 후보 전환으로 숨기지 않는다.

- Claude 송신의 handler 지연/30초 HTTP/reload·원래 next/result와 이벤트 캡처 시점 session ID, Codex의 소스별 로드·신뢰·neutral exit/stdout·subagent ID를 검증한다.
- snapshot N+후속 >N의 원자 연결, producer/bridge epoch 분리, upstream 유실과 구독 큐 초과 뒤 무이벤트, 캐시가 모두 고정된 경우의 등록 거부를 모의 검증한다. 재동기화가 미수신 과거 이벤트까지 복원한다고 판정하지 않는다.
- endpoint/token 사전 전달·2안 단일 소유자·역할 인증·host/source/peer 검증, 부모 강제 종료·상속 pipe·SSH blackhole과 로컬 5초 정리/원격 lease를 구분한다.
- 성능은 Claude 동등 coverage, Codex Rust/Node 전달기, 전체 배포를 나누고 유실률·제품 지연·cold start를 함께 기록한다. 세션 수만 같은 비교로 우열을 정하지 않는다.

이번에는 공식 문서·현재 코드 대조와 문서 링크/공백 검사를 수행한다. T01~T12 코드·실환경 시험, 플러그인 설치·원격 접속은 아직 수행하지 않았다.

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

미니 최종 표시 변경: 상단 테두리는 선택 수 대신 기존 주간 한도 표시(막대·남은 비율·초기화 날짜, 복수 버킷 포함)를 사용한다. 미수신·오류는 기존 한도 안내를 유지한다. Tab/g/? 안내는 하단 테두리에 표시하며 오류 안내는 별도 유지한다. 이전 선택 수/외부 하단 안내 설명보다 우선한다.

### 세로 보기 검증

- `cargo test --locked` 108개 통과, 실환경 opt-in 4개 제외. 좁은 폭 0~42칸의 제목 말줄임, 한글·이모지 경계, 상태·Context 잔여율·갱신 시각 표시를 확인했다. fmt, Clippy, 릴리스 빌드도 통과했다.
- 44×54 Windows ConPTY에서 릴리스 EXE를 기존 데몬에 읽기 전용으로 연결했다. Space 선택, v 진입, Enter 상세, v 미니 전환, Tab 복귀 후 선택 유지, q 정상 종료를 확인했다. Windows Terminal의 실제 글꼴과 두벌식 IME 조합 입력은 미검증이다.
- 세로 보기는 기존 모니터 조회와 오류 처리를 공유한다. RPC 메서드·필드와 파일 저장 정책에 변경은 없다.
- 네 줄 요약 보완 후 같은 44×54 ConPTY에서 Model·Effort·Context 라벨과 실제 수신한 Context 막대·잔여율을 확인했다. 폭별 모의 시험은 모델명, Effort 값과 색상, 막대와 비율, 제목 말줄임을 함께 검증한다.
- 세션 구분선 추가 후 44×54 ConPTY에서 기존 세션 두 개를 선택해 세로 보기의 가로줄, 상세 펼침, 미니 전환, 선택 유지, 정상 종료를 확인했다. 자동 테스트 108개, fmt, Clippy, 릴리스 빌드도 통과했다.
