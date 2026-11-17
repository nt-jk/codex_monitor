# 전체 코드 분석·주석 및 일관성 점검 보고서

점검일: 2026-11-13 KST. 대상: `codex-session-probe` v0.2.0, Rust edition 2024.
이번 재점검의 시작 커밋은 `15867f1`, 주석 보완 커밋은 `f6ccda7`이며 첫 커밋의 `origin/main` 푸시를 완료했다. 이 보고서는 해당 주석 커밋의 코드와 이번 실행 결과를 기준으로 한다.

이전 점검(`39ae2a4` → 주석 `abaf892` → 보고서 `d2daf5a`)은 Rust 15개 파일·155개 함수, 기본 테스트 46개 통과·실데몬 시험 1개 ignored, 참고 테스트 2개 통과를 기록했다. 당시 실제 0.167.2에서 Loaded 2개(active 2), Stored Today 4개(active 2/notLoaded 2)를 수신했다. 이는 과거 관측으로 보존하며 아래 최신 결과와 합산하지 않는다.

> 2026-11-16 후속: C-02의 누락 선택 해제와 C-03의 조회 중 갱신 예약을 수정하고 모의 회귀를 추가했다. 현재는 선택 저장을 제거했으므로 C-04의 load/save 재사용 지적은 과거 코드에 대한 기록이다. 최신 구현/미검증은 CURRENT_IMPLEMENTATION.md의 선행 정리 1차 절을 따른다.

## 1. 결과

핵심 실행 경로는 읽기 전용 조회, 명시적 세션 선택, EXE 옆 저장, 공식 상태 매핑이라는 프로젝트 규칙과 일치한다. 기존 자동 테스트와 실제 데몬의 기본 CLI 조회도 통과했다. 다만 **문서 전체와 모든 경계 동작까지 완전히 일관된 상태는 아니다.** 과거 문서의 상충 설명과 선택 해제·갱신 예약 등의 후속 확인 사항을 아래에 구분했다.

이번 변경은 주석과 이 보고서뿐이다. 실행 로직, CLI 옵션/기본값, RPC 요청, JSON 스키마, 의존성, 저장 정책은 변경하지 않았다. 발견한 개선 사항을 이유로 기능 수정이나 광범위한 리팩터링을 하지 않았다.

- Rust 파일 16개를 모두 다시 읽고 **함수·메서드 169개 모두 앞에 한국어 문서 주석이 있음을 확인**했다. 기존 설명은 유지하면서 최근 기능과 불충분하거나 부정확한 설명을 보완했다. 테스트/보조 함수와 독립 참고 코드도 포함한다.
- 모듈 역할, `Option`/`Result`와 `?`, 참조·소유권·수명, 제네릭/trait, 클로저, 채널, `Drop`, Win32 `unsafe` 경계를 검토했다. 세 작업 스레드, 대화의 세대 번호·페이지 커서, UTF-8 바이트 제한, 설정·색상 표시를 추가 설명했다.
- PowerShell 스크립트 3개와 `build.bat`도 검토했다. 명명된 PowerShell 함수 1개의 기존 주석을 확인했고, ZIP 복사 목록이 비밀정보 탐지를 보장한다는 과도한 주석을 실제 범위로 고쳤다. 스크립트 동작은 변경하지 않았다.
- 주석 커밋은 **16개 파일(Rust 15개·PowerShell 1개), 134줄 추가/29줄 삭제**다. 두 worker라는 낡은 설명, 파일 열기·헤더 검증 순서, 제어 문자 공백 치환, 실제 assertion보다 넓게 설명한 테스트 주석도 바로잡았다.
- 소스·스크립트·Cargo 파일 22개를 `15867f1`과 비교했다. 독립 주석·빈 줄을 제외한 코드가 같고 Cargo 설정/잠금 파일도 같다. 전체 Git diff가 주석 변경뿐임을 검토했으며, Clap 도움말을 만드는 기존 옵션/명령 문서 주석과 세 가지 CLI 도움말 출력은 유지됐다.

## 2. 범위와 처음 읽는 순서

운영 코드, 단위/통합 테스트, 독립 참고 코드, 빌드·이관 스크립트, Cargo 설정/잠금 파일을 검토했다. 문서는 AGENTS, PROJECT_HANDOFF, IMPLEMENTATION_PLAN, REQUIREMENTS, TEST_PLAN, PROTOCOL_AND_STATUS, CURRENT_IMPLEMENTATION, README, FEATURE_FEASIBILITY_REPORT와 관련 관측 기록을 대조했다. SOURCE_README/START_HERE/ALL_IN_ONE의 과거 인계 설명도 확인했다. 의존 라이브러리의 소스 전체나 공식 서버 구현을 이번에 다시 감사한 것은 아니다.

`src/lib.rs`의 Rust 기초 설명을 먼저 읽고 아래 순서로 따라가면 된다. 함수 수는 각 파일 안의 테스트 함수까지 포함한다.

| 파일 | 함수 수 | 역할과 읽을 지점 |
|---|---:|---|
| [src/lib.rs](../src/lib.rs) | 0 | 모듈 연결, Rust 기본 표기 설명 |
| [src/main.rs](../src/main.rs) | 6 | 시작점 `main`, 명령 분기 `run`, 한·영 도움말 |
| [src/model.rs](../src/model.rs) | 11 | Thread/Status 자료형, 상태 매핑, KST 날짜 필터 |
| [src/client.rs](../src/client.rs) | 30 | 기존 소켓 연결, RPC 허용 목록, 응답·페이지·알림 처리 |
| [src/windows.rs](../src/windows.rs) | 3 | 소켓 상대 PID의 사용자 SID·비승격 토큰 검증 |
| [src/selection.rs](../src/selection.rs) | 11 | 선택 상태, JSON 복원·원자적 저장, 모니터 행 구성 |
| [src/storage.rs](../src/storage.rs) | 8 | EXE 기준 경로 계산, 금지 영역 검사, 폴더 준비 |
| [src/tui.rs](../src/tui.rs) | 19 | 화면·입력·세 조회 worker·저장, 대화 스크롤·설정 색상 |
| [src/history.rs](../src/history.rs) | 7 | 대화 조회 worker, 세대·커서·메시지 해석·표시 제한 |
| [src/usage.rs](../src/usage.rs) | 9 | 계정 주간 한도와 개별 Thread 컨텍스트 계산 |
| [src/rollout.rs](../src/rollout.rs) | 10 | 데몬이 제공한 단일 세션 파일의 제한된 읽기 |
| [src/i18n.rs](../src/i18n.rs) | 4 | 화면 문구 번역, 프로토콜 값과 표시 언어 분리 |
| [src/logging.rs](../src/logging.rs) | 10 | JSONL 기록·회전·보존·오류 분류 |
| [src/tui/tests.rs](../src/tui/tests.rs) | 35 | 모의 UDS 장애/복구와 메모리 화면 렌더링 시험 |
| [tests/portable_storage.rs](../tests/portable_storage.rs) | 2 | 복사한 EXE·다른 CWD·가짜 환경 변수의 저장 시험 |
| [reference/status_mapping.rs](../reference/status_mapping.rs) | 4 | Cargo 대상 밖의 독립 상태 매핑 예제 |
| **합계** | **169** | 운영 함수와 테스트 함수를 모두 포함 |

`Cargo.toml`은 라이브러리·실행 파일·통합 테스트를 구성하고 `Cargo.lock`을 추적한다. `reference/status_mapping.rs`는 Cargo 모듈 트리에 연결되어 있지 않으므로 별도로 컴파일해 검증했다. 기존 `.gitignore`가 `target/`, `.build-preserve/`, `data/`, `logs/`를 이미 제외하여 추가 변경은 필요하지 않았다.

```mermaid
flowchart TD
    Main[main: 인수 해석] --> CLI[info / list: 한 번 조회]
    Main --> UI[TUI: 표시와 키 입력]
    CLI --> Client[Client: 조회 허용 목록]
    UI -->|Query 채널| Worker[세션 worker]
    UI -->|별도 채널| Quota[계정 worker]
    UI -->|ID·세대·커서| History[대화 worker]
    Worker --> Client
    Quota --> Client
    History --> Client
    Client --> Daemon[기존 Codex 데몬]
    Worker -->|API 토큰 알림이 없을 때| Rollout[검증된 세션 파일 일부 읽기]
    Worker -->|Update 채널| UI
    Quota -->|한도 결과 채널| UI
    History -->|세대·페이지 또는 오류| UI
    UI --> Selection[명시적 선택 상태]
    Selection --> Data[EXE 옆 data JSON]
```

이 그림의 worker는 Rust가 만든 운영체제 작업 스레드다. Codex의 대화 `Thread`와 다르다. 각 worker가 별도 Client/연결을 소유한다. 선택 화면은 Loaded와 선택 ID의 합집합을 **조회**하지만, 후보 **표시**는 Loaded 기반이다. 모니터는 저장된 선택 ID만 표시한다. 대화 화면에서도 세션·계정 조회는 계속되며, 대화 자체는 진입·페이지 이동·수동 갱신 때만 읽는다. UI는 worker의 종료를 join으로 기다리지 않으므로 프로세스 종료 시 진행 중 조회 완료를 보장하지 않는다.

## 3. 일관성이 확인된 동작

| 기준 | 코드·시험 근거 | 판정 범위 |
|---|---|---|
| 기존 데몬 조회만 수행 | `Client::request_inner`의 허용 목록 및 변경 API 거부 테스트 | 운영 요청 경로에 세션 생성/재개/중단/삭제/승인 처리 없음 |
| 안전한 조회 인수 | `includeTurns:false`, `useStateDbOnly:true`, 계정 조회 인수의 정확한 일치 검사 | 잘못된 인수는 전송 전에 거부, DB 오류를 빈 성공으로 숨기지 않음 |
| Loaded와 선택 분리 | `Selection::toggle`, `monitor_ids`, `monitor_rows`, 선택 보존 시험 | 발견된 새 ID 자동 선택 없음, 누락된 기존 선택 유지 |
| 상태 의미 | `Thread::label`과 공식 매핑/참고 코드 시험 | 대기 플래그 우선, 일반 systemError=Error, 자식 systemError=Inactive |
| 조회 오류/오래된 상태 | TUI의 오류 우선 표시, 마지막 성공 시각, 연결 복구 시험 | 상태 확인 실패를 Inactive나 이전 Working 성공으로 바꾸지 않음 |
| 날짜 필터 | `Range::contains`, 자정·월말·윤년·연말 시험 | createdAt 기준 KST 달력 계산, 선택 ID와 독립 |
| 선택 파일 보호 | 스키마/중복 검사, 같은 폴더 임시 파일, 동기화 후 교체 시험 | 손상 파일을 기본값으로 무시해 덮어쓰지 않음 |
| 운영 EXE 저장 경로 | `main → state_path`, `logging::init`, EXE 복사 통합 시험 | 기본 실행은 EXE 옆 data/logs, AppData 우회·ACL 변경 없음 |
| 로그 정보 범위 | 호출부·`logging::failure`·회전 시험 | 대화/제목/전체 응답을 JSONL에 넣지 않음. 호출자가 필드를 선별하는 구조 |
| 사용량의 의미 분리 | `usage.rs`, 토큰 라우팅·컨텍스트 계산 시험 | 계정 주간 한도와 개별 최근 토큰 분리, 누적 토큰을 점유율로 쓰지 않음 |
| UI 표현 | 한·영 TestBackend 시험 | 열 순서, 7칸/10칸 막대, 잠금 색, 상세 줄, 요약만 포커스 배경 유지 |
| 대화 API·본문 처리 | `conversation_page_uses_safe_request`, `filters_and_bounds_messages` | 최초/후속 cursor 전달, 페이지 안 시간순, 사용자/Codex 메시지, 첨부 안내, UTF-8 절단을 모의 데이터로 검증 |
| 대화 응답 수명 | `history::worker`와 UI generation 검사 정적 검토 | 대기 요청 합치기, 화면 변경 후 늦은 응답 무시, 오류 시 다음 요청 재접속. 경쟁 상황을 별도 실행 시험한 것은 아님 |
| 스크롤 표시 | `conversation_scrollbar_tracks_wrapped_content_and_clamps_end` | 두 폭의 긴 한글·짧은 본문 및 위치 제한. 실제 resize 이벤트·극단적 긴 페이지는 미검증 |
| 모델·Effort | 설정 파싱·직렬화 및 한·영 TestBackend 시험 | CLI JSON 제외, 설정 줄 분리, 누락/오류/미로드, 6단계 색상 및 미지 값 기본색 |
| 버전 처리 | 미래/누락 버전 모의 시험 | 버전은 진단 정보이며 조회 차단 조건으로 재도입하지 않음 |

읽기 전용 요청을 보낸다는 사실과 서버 내부 파일이 전혀 바뀌지 않는다는 보장은 다르다. 이번에는 서버 내부 부작용을 파일 감사로 입증하지 않았다.

## 4. 요청·응답·오류·부작용 계약

이번에 새 메서드는 추가하지 않았다. 아래는 실제 구현된 계약이며, 기능 설명 주석도 이 범위를 따른다.

| 메서드/경로 | 요청/입력 | 읽는 응답/결과 | 오류 및 부작용 경계 |
|---|---|---|---|
| `initialize` | `clientInfo{name,title,version}`, `capabilities{experimentalApi:false}` | result 전체를 metadata로 보관, userAgent에서 진단용 버전 추출 | 연결 상태 초기화. 버전 누락 자체는 조회 거부 사유가 아님 |
| `initialized` | method만 있는 알림, id/params 없음 | 응답을 기다리지 않음 | 핸드셰이크 통지이며 Thread 변경 요청이 아님 |
| `thread/loaded/list` | `limit:100`, 후속 `cursor` | `data: ID[]`, `nextCursor` | 잘못된 페이지/반복·빈 cursor/1000페이지 초과는 오류. 터미널 수로 해석하지 않음 |
| `thread/read` | `threadId`, `includeTurns:false` | `thread.id/createdAt/status/name/preview/cwd/source/parentThreadId/path`, 선택적 `model/reasoningEffort` | 필수 필드 오류·ID 불일치 거부. path는 내부 기록 읽기용, model/effort는 세션 설정 표시용이며 세 필드 모두 CLI JSON에서 제외 |
| `thread/turns/list` | `threadId`, `cursor`(최초 null), `limit:20`, `sortDirection:"desc"`, `itemsView:"full"` | `data[].items`, `nextCursor` | 단일 페이지 조회. API·배열/텍스트 형식·빈 cursor 오류 전달, UI에서 방문 cursor 반복 차단. resume·구독·파일 직접 읽기 폴백 없음. 서버의 이력 읽기 I/O 가능, 내부 무변경 감사는 미실시 |
| `thread/list` | `limit:100`, `useStateDbOnly:true`, `sortKey:"created_at"`, `modelProviders:[]`, 후속 `cursor` | `data: Thread[]`, `nextCursor` | API 오류를 그대로 전달, scan-and-repair 폴백 없음. 생략한 source/archived/cwd 조건은 서버 기본값이며 모든 이력을 포함한다고 주장하지 않음 |
| `account/rateLimits/read` | 정확히 `{excludeResetCreditDetails:true}` | `rateLimits`, 선택적 `rateLimitsByLimitId`, 창의 `usedPercent/windowDurationMins/resetsAt` | 음수 사용률·필수 응답 누락 거부. 계정 서비스 조회가 생길 수 있으나 로그인·credit 소비 요청은 없음 |
| `thread/tokenUsage/updated` 알림 | 요청 없음. RPC 응답을 기다리다 수신 | `threadId`, `turnId`, `tokenUsage.last`, `modelContextWindow` | 잘못된 알림 무시, 연결별 최대 1000개 스냅샷. 알림을 얻기 위한 재개·구독 요청 없음 |
| `rollout::context` | 데몬이 반환한 Thread의 path와 ID | 검증된 파일의 최근 완결 token_count, 기록 시각 | 로컬 경로·허용 루트·파일명·헤더 ID 검사. 헤더/꼬리 각각 최대 1 MiB 읽기. 통계 없음과 파일 오류를 분리하고 세션 상태 오류로 전파하지 않음 |

모든 RPC는 오류 응답, 잘못된 JSON, 연결 종료 등을 실패로 전달한다. id와 method가 함께 있는 서버 요청에는 응답하지 않는다. 읽기/쓰기 소켓 제한은 각각 5초, 응답 루프 경과 검사는 10초다. 마지막 블로킹 읽기로 총 경과가 10초를 넘을 수 있으며 별도 connect 타이머는 없다.

주간 창은 위치가 아닌 `windowDurationMins == 10080`으로 식별한다. 주간 표시의 오래됨 기준은 조회 후 **90초 초과** 또는 초기화 시각 경과다. 세션 상태는 마지막 성공 조회 후 **15초 초과**를 갱신 지연으로 표시한다. 컨텍스트는 최근 total에 12000토큰 보정을 적용한 추정치이며 값 누락을 0%로 바꾸지 않는다.

대화는 최신 턴 우선으로 받은 페이지의 턴 순서만 뒤집고, 턴 안의 항목 순서는 유지한다. 사용자·Codex 메시지만 표시하며 도구/reasoning은 제외하고 비텍스트 입력은 첨부 안내로 바꾼다. 메시지마다 원문 본문 최대 **65,536바이트(64 KiB)**에서 UTF-8 문자 경계를 맞춰 표시한다. 이는 글자 수나 응답 수신 메모리 한도가 아니다. 줄바꿈은 보존하고 다른 제어 문자는 공백으로 치환한다. 본문은 메모리에만 두며 오류는 화면에 표시하고 진단 로그에는 본문을 넣지 않는다.

Model/Effort는 요청별 실제 실행 정보가 아닌 세션 설정이다. 누락은 미제공, 메타데이터 오류/지연은 확인 불가, notLoaded는 최근 저장 설정으로 표시한다. Effort 값에만 low=흰색, medium=녹색, high=노랑, xhigh=RGB(255,165,0), max=RGB(255,95,0), ultra=밝은 보라(LightMagenta)를 적용하며 미지 값은 기본색이다. 터미널 테마의 실제 색감 및 서버의 해당 단계 지원 여부와 구분한다.

## 5. 발견한 불일치와 후속 확인 사항

기존 C-01~C-05를 재확인했고 C-06을 추가했다. 아래 동작·문서 불일치는 사용자 선택에 따라 수정하지 않고 기록한다. **정적 확인**은 코드로 확인한 조건/경로이고, 해당 상황을 실제 터미널에서 재현했다는 뜻은 아니다. 주석의 잘못된 설명은 앞 절과 같이 수정했다.

### C-01 · 중간 · 현재 설명과 과거 문서가 섞여 있음 — 문서 대조로 확인

- [REQUIREMENTS.md](REQUIREMENTS.md)의 FR-04~08/11에 미구현 표현이 남아 있고 UI 흐름은 Enter로 모니터에 들어간다고 설명한다. 현재 코드는 Tab 전환, Enter 상세다.
- 같은 문서의 선택 JSON 설명은 현재 사용자로 권한을 제한하라고 쓰지만, 상단 및 AGENTS의 현재 정책은 기존 권한 상속·권한 변경 금지다.
- [TEST_PLAN.md](TEST_PLAN.md)의 ‘현재 확인 수준’ 표에는 선택/저장 미구현·미검증이라는 과거 상태가 남아 있다. 뒤의 최신 회귀 기준 및 현재 자동 시험 결과와 시점 구분이 필요하다.
- [CURRENT_IMPLEMENTATION.md](CURRENT_IMPLEMENTATION.md)의 초기 ‘서버 요청 계약’ 아래에는 ‘이 네 요청 이외는 거부’, ‘Codex 내부 파일을 직접 열거나 수정하는 코드는 없다’가 남아 있다. 현재는 계정 한도·대화 조회까지 여섯 요청을 허용하고 검증된 rollout 파일을 읽는다. ‘대화/turn 조회도 추가하지 않는다’는 이전 변경 설명 역시 뒤에 추가된 대화 구현 기록과 구분해야 한다. 초기 이력이라고 표시된 부분 자체가 현재 동작을 약속하는 것은 아니지만, 최신 계약을 한곳에서 읽기 어렵다.
- [PROTOCOL_AND_STATUS.md](PROTOCOL_AND_STATUS.md)에는 컨텍스트 남은 %를 만들지 않는다는 초기 설명 뒤에 12000토큰 보정 잔여율 확장이 이어지고, 폴링 간격도 뒤쪽에는 미확정으로 남아 있다.
- SOURCE_README/START_HERE/ALL_IN_ONE은 과거 인계 패키지를 설명한다. 원래 프로토타입이 포함되지 않았다는 사실은 유지되지만, 현재 저장소에 새 v0.2.0 구현이 있다는 README와 읽는 시점을 구분할 안내가 부족하다.

영향: 처음 읽는 사람이 최신 사용법·안전 경계를 잘못 이해할 수 있다. 후속 조치는 문서 앞부분의 현재 계약을 한 번에 맞추고 과거 기록은 날짜가 있는 이력으로 분리하는 것이다. 과거 실제 관측 자체를 삭제하거나 최신 결과로 덮어쓰면 안 된다.

### C-02 · 중간 · Loaded에서 사라진 저장 선택을 UI로 해제할 경로가 없음 — 정적 확인

근거: [tui.rs](../src/tui.rs)의 `run_with_language`는 후보를 `loaded.iter()`에서 구성한다. Space 토글은 선택 화면의 후보에 대응하는 Thread에만 적용하고, 모니터에서는 Space를 잠근다.

따라서 저장된 선택 A가 Loaded에서 사라지면 모니터에 남는 것은 의도대로지만, Tab으로 돌아가도 후보에 A가 없어 UI에서 A를 직접 해제할 수 없다. Loaded에 있더라도 메타데이터를 한 번도 얻지 못한 항목은 토글 대상 Thread를 찾지 못할 수 있다. 기존 선택을 자동으로 지우지 않는 규칙과는 별개인 수동 편집 경로의 부족이다.

후속 기준: ‘저장된 선택 관리’ 등 명시적 해제 경로를 추가할 때 ID만으로 해제할 수 있는지 확인한다. 자동 해제나 사용자 선택 파일 삭제를 해결책으로 삼지 않는다. 이번에는 실제 선택 파일과 사용자 세션을 변경하지 않았다.

### C-03 · 낮음 · 조회 중 수동 갱신의 예약 의미가 불명확함 — 정적 분석, 실기기 미재현

근거: `run_with_language`의 목록 화면 r 처리에서는 `next_refresh`와 `next_quota_refresh`를 현재 시각으로 바꾼다. 그러나 이미 busy라면 새 조회를 보내지 않으며, 진행 중인 결과를 받는 코드가 각각 완료 시각+5초/+60초로 다시 설정한다. 목록 화면 Tab/Esc의 즉시 갱신 예약도 세션 조회 중에는 같은 경로의 영향을 받을 수 있다. 대화 화면의 r은 별도 처리이며 busy 동안 무시되고, 조회가 끝난 뒤 누르면 최신 대화 페이지를 요청한다.

따라서 r을 ‘현재 조회가 끝난 뒤 한 번 더 즉시 조회’로 기대하면 그 요청이 유지되지 않을 수 있다. 이미 진행 중인 조회로 합치는 정책인지, 다음 요청을 예약해야 하는지 먼저 정할 필요가 있다. 후속 시험은 느린 모의 응답 중 r 또는 화면 전환을 입력하고 다음 요청 시각·조회 범위를 확인하는 방식이 적절하다.

### C-04 · 낮음 · 저장 함수 자체는 EXE 하위 경계 전체를 강제하지 않음 — 정적 확인

근거: [storage.rs](../src/storage.rs)의 `validate_path`는 절대 경로 및 Codex/AppData 금지 영역을 검사한다. EXE 옆이라는 위치는 `directory`/`state_path`가 선택한다. [selection.rs](../src/selection.rs)의 공개 `load/save`와 TUI 실행 함수는 경로 인수를 받는다.

현재 `main`은 올바른 경로를 전달하고 포터블 통합 시험도 통과한다. 다만 라이브러리를 새 진입점에서 재사용하면서 임의의 절대 경로를 넘기면 금지 영역 밖의 다른 위치도 허용된다. 현재 CLI의 저장 이탈을 관측한 것은 아니다. 후속 확장에서는 경로 생성 책임을 유지하거나 허용 루트를 타입/검사로 전달하는 계약이 필요하다.

또한 `save`는 저장 경로·쓰기 과정을 검사하고 스키마·빈 ID·중복 ID 검사는 `load`가 수행한다. 외부 호출자가 공개 필드로 임의 상태를 구성해 저장하면 다음 load에서 거부될 수 있다. 현재 TUI 경로의 실패를 관측한 것은 아니며 재사용 시 유효한 상태를 넘기는 책임도 명시해야 한다.

### C-05 · 중간 · 과거 ZIP 도구의 저장 정책·포함 범위가 현재 배포 구조와 다름 — 정적 확인, 미실행

근거: [export_combined_project.ps1](../scripts/export_combined_project.ps1)은 `GetTempPath()`에서 작업하고 기본 ZIP 출력은 사용자 Downloads다. 현재 실행 앱과 `clean_full.ps1`의 프로젝트 내부 보관 방식과 다르다. 또 복사 목록에는 `build.bat`·`scripts/`·`.gitignore`가 없다.

이 도구는 과거 인계용이며 뷰어 실행/빌드에서 자동 호출되지 않는다. 따라서 운영 뷰어가 시스템 임시 폴더로 저장한다는 증거는 아니다. 다만 현재 프로젝트 전체 배포용으로 사용한다면 README가 안내하는 빌드 도구가 ZIP에서 빠지고, 저장 정책의 적용 범위도 혼동할 수 있다. 포함 폴더를 재귀 복사하므로 그 안의 개별 파일 내용까지 비밀정보 여부를 검사하는 도구도 아니다.

후속 조치: 현재 지원 도구인지 먼저 명시하고, 지원한다면 작업/정리 경계를 프로젝트 내부로 검증하며 배포 포함 목록을 현재 구조와 맞춘다. 이번에는 ZIP 생성·시스템 임시 폴더 작업·재귀 삭제를 실행하지 않았다.

### C-06 · 중간 · 아주 긴 대화 페이지에서 끝에 도달하기 전에 100% 표시 가능 — 정적 확인, 실기기 미재현

근거: [tui.rs](../src/tui.rs)의 `render_conversation`은 `maximum = total.saturating_sub(height).min(u16::MAX as usize)`로 스크롤 상한을 정하고, 진행률도 이 상한으로 계산한다. 한 API 페이지의 표시 행 수가 화면 높이+65,535를 넘으면 뒤쪽 내용이 남아 있어도 offset이 더 증가하지 않고 진행률은 100%가 된다.

메시지마다 64 KiB 제한이 있어도 페이지에는 여러 메시지와 줄바꿈이 들어갈 수 있어 이 조건을 배제할 수 없다. 기존 스크롤 시험의 본문은 이 상한을 넘지 않는다. 현재 사용자 대화에서 발생했다고 주장하지 않으며 이번에는 재현용 테스트나 동작 수정을 추가하지 않았다.

후속 기준: 65,535행을 넘는 모의 페이지에서 마지막 메시지까지 접근되는지 검증하고, 표시 구간을 나누거나 별도 오프셋을 관리할 때 진행률이 실제 전체 본문과 일치하도록 한다.

### 추가 한계 · 캐시, 대화 크기와 시각

- `run_with_language`의 `threads`와 `observations`는 발견한 ID를 추가하지만 제거/개수 상한이 없다. 토큰 알림 맵의 1000개 상한과는 다르다. 장시간 많은 Thread가 나타났다 사라지는 환경의 메모리 증가는 측정하지 않았다.
- `Client`의 토큰 알림 캐시에 값이 있으면 worker는 파일 보완을 건너뛴다. 캐시에는 별도의 시간 만료가 없고 UI에서 Context를 숨기는 조건은 메타데이터 조회 오류/지연이다. 상세의 수신/기록 시각과 함께 ‘마지막 관측값’으로 해석해야 하며, 최신 메타데이터 응답이 최신 토큰값까지 보장하지 않는다. 오래된 값의 허용 정책은 별도 검토 대상이다.
- 토큰 캐시의 1000개 상한에서 새 ID가 오면 `BTreeMap::pop_first`로 키 순서상 첫 항목을 제거한다. 가장 오래된 수신값을 고르는 정책은 아니다.
- 대화 파서는 JSON 응답과 메시지 원문을 받은 뒤 표시를 줄인다. 64 KiB만큼만 네트워크/메모리를 사용한다는 보장은 없으며, 큰 응답·많은 메시지의 비용은 측정하지 않았다.
- 대화 화면의 `Updated`는 성공/실패 결과를 처리할 때 모두 갱신된다. 세션 상태 목록의 마지막 성공 시각이나 대화의 최종 변경 시각과는 다르다. 오류 내용은 함께 표시되지만 시각의 의미를 더 명확히 안내할 여지가 있다.

## 6. 실행 명령과 검증 결과

환경: Windows/MSVC, `rustc 1.99.1`, `cargo 1.99.1`. 명령은 저장소 루트에서 실행했다. 아래는 이번 작업의 실행 결과이며 과거 문서에 기록된 시험 결과와 분리한다.

| 실행 명령/검사 | 이번 결과 |
|---|---|
| `cargo fmt --check` | 변경 전·후 통과 |
| `cargo test --locked` | 변경 전 계획 조사·변경 후 모두 **52개 통과, 실패 0, 선택 실행 2개 ignored** |
| `cargo clippy --all-targets --locked -- -D warnings` | 통과 |
| `cargo build --release --locked` | 기본 `target/release` 빌드 성공 |
| `$env:RUSTDOCFLAGS='-D warnings'; cargo doc --no-deps --document-private-items --locked` | 경고 없이 통과. 명령 후 기존 환경 변수 복원 |
| `rustc --edition=2024 --test reference/status_mapping.rs -o target/comment-review-20261113/status-mapping-tests.exe` 후 해당 EXE 실행 | Cargo 밖 참고 코드 **2개 테스트 통과** |
| PowerShell `Parser.ParseFile`로 `scripts/*.ps1` 검사 | 3개 구문 오류 없음. 스크립트 본문은 실행하지 않음 |
| `.\build.bat --help` | 도움말 정상, 종료 코드 0 |
| 변경 전/후 `--help`, `--lang=eng --help`, `list --help` 비교 | 세 경우 모두 출력 동일 |
| `git diff --check` 및 주석 제외 비교 | 공백 오류 없음, 실행 코드 줄 변경 없음 |
| `git check-ignore target/comment-review-20261113 target/debug target/release` | 검증/빌드 산출물이 기존 ignore 규칙에 포함됨 |

기본 테스트 52개는 라이브러리 49개 + 실행 파일 1개 + 통합 테스트 2개다. 별도 참고 코드 2개를 더하면 이번에 성공한 자동 시험은 **54개**다. ignored 실데몬 Context·대화 시험 2개는 실행하지 않았고 통과 수에 포함하지 않았다. 기존 테스트를 사용했으며 주석 변경만을 위한 새 테스트는 추가하지 않았다.

주석 제외 비교는 `target/comment-review-20261113/verify_comments.py`로 실행했고 22개 파일의 실행 코드/설정 동일, Rust 16개 파일·169개 함수·함수 앞 주석 누락 0개를 확인했다. 검사 스크립트·빌드 출력·도움말 비교 파일·본문 없는 실제 조회 요약은 ignored `target/comment-review-20261113/`에만 두었다. 이 경로의 자료는 개발 검증 산출물이며 저장소에 배포하지 않는다.

실제 데몬 조회에 사용한 릴리스 명령:

```powershell
.\target\release\codex-session-probe.exe info
.\target\release\codex-session-probe.exe list --scope loaded --json
.\target\release\codex-session-probe.exe list --range today --json
```

관측 시각: **2026-11-13 14:35:41 KST부터 순차 조회**. 세 명령 모두 종료 코드 0.

| 이번 실제 수신 관측 | 결과 |
|---|---|
| `info` | 기존 데몬 **0.167.2** 연결 성공 |
| Loaded | **5개**, 원시 상태 active 2개·idle 3개 |
| DB-only Stored Today | **4개**, active 2개·notLoaded 2개 |
| CLI JSON의 화면/내부 전용 필드 | Loaded/Stored 모두 path·model·reasoningEffort 필드 미출력 확인 |

건수는 조회 순간의 관측값이며 고정 기대값이 아니다. Thread ID·제목·대화·경로 원문은 이 보고서에 복사하지 않았다. `info/list` 검증으로 주간 한도나 실제 Context 표시까지 이번에 검증했다고 주장하지 않는다.

**과거 Stored 0 vs Loaded 2는 여전히 미해결이다.** 이번 Stored 4개 수신은 원인 규명이나 해결이 아니다. [OBS-003](troubleshooting/OBS-003-stored-zero-loaded-two.md)의 상태를 유지한다. 일시적 제목 없는 Loaded 관측 [OBS-002](troubleshooting/OBS-002-transient-loaded-and-saved-selection.md)도 이번에 원인을 재조사하거나 해결하지 않았다.

## 7. 미검증 항목과 작업 경계

- 이번 변경 후 실제 터미널에서 Space/Tab/Enter/Esc/r 및 대화 c/n/p/스크롤의 전체 입력 시나리오, 장시간 실행, 종료·재실행 조합은 다시 수행하지 않았다. 실제 다중 cursor 이동, resize 이벤트, 모든 Effort 색상의 테마별 육안 비교도 미실시다. TestBackend 렌더링·모의 worker 시험과 구분한다.
- ignored `real_readonly_context_snapshots`, `live_readonly_conversation`는 실행하지 않았다. 실제 계정 한도 API/토큰 알림/세션 기록 수치와 대화 본문은 이번 추가 검증 범위 밖이다. 과거 실데몬 대화·설정/PTY 검증 기록은 CURRENT_IMPLEMENTATION의 해당 변경 이력에 있으며 이번 실행 결과로 재사용하지 않는다.
- Windows 사용자 불일치·승격 토큰·소켓 위장, 악의적인 링크 교체/경로 경쟁, 디스크 가득 참, 동시 저장의 모든 부정 조건은 시험하지 않았다.
- 서버 내부 파일 전후 감사, 많은 세션에서의 조회 부하·캐시 메모리, 실제 단절/복구는 측정하지 않았다. 연결 장애 시험은 격리된 모의 서버로 수행했다.
- `build.bat full/clean`, 이관/ZIP 스크립트는 실행하지 않았다. 기존 빌드·선택·로그를 지우는 작업은 하지 않았다. 운영 CLI가 자체 진단 로그를 생성·회전하는 정상 동작은 실행에 포함된다.
- Codex DB/설정/메모리/rollout에 직접 쓰지 않았고, 상태 변경 API·데몬/다른 CLI 종료·재시작·Windows 보호 설정 변경을 수행하지 않았다.
- IMPLEMENTATION_PLAN의 P5~P8 메시지 전송·질문/승인·CLI 개입은 계획 상태다. 이번 주석·보고서 작업에서 구현하거나 쓰기 API를 시험하지 않았다.

주석 작업은 첫 커밋으로 분리해 푸시했으며, 이 보고서는 별도 문서 커밋 대상으로 작성했다. 위 후속 사항은 이번 요청의 점검 결과로 남기며 자동으로 수정 작업을 이어가지 않는다.
