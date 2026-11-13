# Codex App Server 조회 프로토콜과 Status 정의

> 기준 버전: **Codex daemon 0.167.0** (사용자 Windows PC에서 실측).  
> 공식 코드: https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/tui/src/app/agents_overview_view.rs

## 1. 아키텍처 / 조회 경로

2026-11-13: 사용자 요청으로 버전 허용 목록과 버전에 따른 조회 차단을 제거했다. 버전 정보가 없거나 알려지지 않은 버전이어도 기존 조회를 수행한다. 공식 rust-v0.167.1/0.167.2의 연결/상대 검증/Thread·계정 스키마/Status/토큰 정의/계정 처리 소스 9개가 SHA-256 기준 동일하다. [0.167.2 Thread 요청 정의](https://github.com/openai/codex/blob/rust-v0.167.2/codex-rs/app-server-protocol/src/protocol/v2/thread.rs), [계정 요청 정의](https://github.com/openai/codex/blob/rust-v0.167.2/codex-rs/app-server-protocol/src/protocol/v2/account.rs). 기존 메서드의 요청·응답 필드, 오류 처리, 읽기 부작용 경계는 그대로이며 Status 기준은 0.167.0을 유지한다. API 미지원·잘못된 응답·서버 오류는 기존 오류 처리로 표시하며 빈 성공으로 대체하지 않는다. 변경 API 차단 및 DB-only 조회 조건은 유지한다.

```text
Rust TUI / Rust API layer
  └─ 기존 Windows 앱 서버 제어 소켓
       C:\Users\natha\.codex\app-server-control\app-server-control.sock
         └─ UDS(Windows) → WebSocket 업그레이드 → JSON-RPC
            ├─ initialize + initialized (프로토콜 핸드셰이크)
            ├─ thread/loaded/list            (메모리에 로드된 Thread ID)
            ├─ thread/read {threadId, includeTurns:false}
            └─ thread/list {useStateDbOnly:true, ...}  (후속 조사 필요)
```

위 소켓은 **실제 사용자 PC에서 확인된 예시**다. 경로를 코드에 하드코딩하지 않는다. `CODEX_HOME`/공식 경로 로직 또는 검증된 소켓 자동 발견 API를 사용한다.

- 실기기 `info`와 `--scope loaded`는 **성공**.
- JSON-RPC 메시지 구조는 `method`, `id`, `params` / 응답의 `result` 또는 `error`.
- 로컬 UDS/WebSocket 연결은 공식 `codex-rs/app-server-client/src/remote.rs`와 `codex-rs/uds` 구현을 참조한다.
- Windows에서는 **현재 사용자 소켓 상대가 안전한 프로세스인지 검증하는 공식 로직**을 우선 조사한다. 단순히 모든 소켓 경로를 신뢰하지 않는다.

## 2. `codex agents` Status의 공식 매핑

`Thread.status`는 `notLoaded`, `idle`, `systemError`, 또는 `active {activeFlags}`로 표현된다. 0.167.0의 `agents_overview_view.rs`에서 다음처럼 그룹을 정한다.

| 원본 `thread.status` / 플래그 | 공식 화면 `Status` | 표시 의미 |
|---|---|---|
| `active` + `waitingOnApproval` | **Needs input** | 승인 대기 |
| `active` + `waitingOnUserInput` | **Needs input** | 사용자 입력 대기 |
| `active` (위 두 플래그 없음) | **Working** | 현재 작업 중 |
| `idle` | **Ready** | 다음 입력 가능; 현재 턴 진행 안 함 |
| 일반 스레드의 `systemError` | **Error** | 시스템 오류 |
| 서브에이전트의 `systemError` | **Inactive** | 해당 서브에이전트 작업 종료/오류 |
| `notLoaded` | **Inactive** | 현재 데몬 메모리에 로드되지 않음 |

**서브에이전트 판별**: `parent_thread_id`가 있거나 `SessionSource::SubAgent`인 경우(원본 코드). `Error`는 일반 스레드 `systemError`에만 표시한다.

> 유의: `Ready`는 "프로세스가 살아 있음"을 뜻하는 API가 아니다. `Inactive`는 대화 기록이 삭제됐다는 뜻이 아니다. 현재 CLI 터미널 창과 Thread ID는 반드시 분리한다.

### UI 표현 방향

- 공식 `Status` 문구는 그대로 유지한다: `Working`, `Ready`, `Needs input`, `Error`, `Inactive`.
- `Needs input`일 때 부가 필드를 사용해 `승인 대기` vs `답변 대기`를 구분한다.
- 플래그/원본 타입은 디버깅 모드에서 별도로 표시할 수 있다.
- 마지막 조회 실패, 오래된 상태, 현재 데몬 연결 해제는 **별도 표시**한다. 임의로 `Inactive`로 바꾸지 않는다.

## 3. API 요청 안전 등급

| 분류 | API | 지침 |
|---|---|---|
| 조회 | `initialize`, `thread/loaded/list` | 사용 가능; 공식 핸드셰이크 필요 |
| 조회 | `thread/read` (`includeTurns:false`) | 사용 가능; 세션을 **재개하지 않고** 메타데이터 읽기 |
| 조회 | `thread/turns/list`, `thread/items/list` | 후속 단계에서 선택 스레드만 최소 범위 조회 |
| 조건부 조회 | `thread/list` + `useStateDbOnly:true` | 0.167.0에서 필드 지원 및 결과/오류 검증 후 적용. 실패 시 scan-and-repair 폴백을 자동 실행하지 않음 |
| 금지 | `thread/start`, `thread/resume`, `thread/fork` | 세션·작업 상태 변경 가능 |
| 금지 | `turn/start`, `turn/interrupt`, `thread/delete`, `thread/archive`, `thread/revert` | 비침해 모니터 목적과 불일치 |
| 금지 | `thread/readState/update` 등 `.../update`류 | 사용자의 상태를 쓰지 않음 |

`thread/list`의 일반 동작에는 파일 스캔/복구 폴백이 존재하므로 **조회 요청이라고 해서 완전 무변경 보장은 아님**. 공식 문서의 `useStateDbOnly` 모드를 검토하고, DB 조회가 실패하면 `0건`과 `오류`를 구분해야 한다. DB 파일을 프로그램에서 직접 열어 복구하지 않는다.

## 4. 변경 알림과 갱신 전략

### 주간 한도 및 컨텍스트 (2026-11-12 추가)

- 조회 메서드 `account/rateLimits/read`를 허용 목록에 추가했다. 요청은 `{excludeResetCreditDetails:true}`만 허용하며 reset-credit 상세 조회와 실험 노출 capability는 요청하지 않는다. `account/read`, 로그인/로그아웃, 한도 초기화 credit 소비 등은 호출하지 않는다. 로컬 데몬이 계정 서비스 정보를 가져올 수 있는 조회이며 별도 LLM 추론 요청은 하지 않는다.
- 응답의 `rateLimits`와 선택적 `rateLimitsByLimitId`에서 버킷별 `primary`/`secondary`를 읽는다. `usedPercent`, `windowDurationMins`, `resetsAt`만 사용하고 `windowDurationMins == 10080`인 창만 주간으로 표시한다. primary/secondary 순서를 고정해서 해석하지 않는다. 멀티 버킷이 있으면 이를 우선하며 없는 주간 한도를 0% 사용으로 만들지 않는다.
- 남은 비율은 `max(0, 100-usedPercent)`, 초기화 시각은 Unix 초 → KST로 표시한다. 음수 사용률/잘못된 응답은 오류 처리한다. 90초 이상 지난 응답 또는 초기화 시각을 지난 창은 잔여 비율 대신 갱신 지연으로 표시한다. 서비스가 한도 데이터를 제공하지 않는 경우와 API 오류를 구분한다. 잔여 비율 자체로 서비스의 요청 허가 여부를 판단하지 않는다.
- TUI에서만 별도 읽기 연결/worker로 시작 시 1회 및 완료 후 60초 간격 조회하며 r은 두 조회 작업을 갱신한다. 주간 API가 느리거나 실패해도 기존 5초 세션 조회 worker는 계속 동작한다. 실패 후 다음 조회에서 해당 연결만 재접속한다. 기본 `info`/`list` CLI는 추가 계정 조회를 하지 않는다.
- `thread/tokenUsage/updated` 알림의 `threadId`, `turnId`, `tokenUsage.last.inputTokens/outputTokens`, `tokenUsage.modelContextWindow`를 해석한다. 요청 응답 대기 중 수신한 알림만 사용하며 알림을 얻기 위한 start/resume/fork/구독 상태 변경을 하지 않는다. 알림이 없는 현재 읽기 전용 연결에서는 값이 미수신일 수 있다.
- 컨텍스트 한도와 최근 요청 입력·출력은 별개로 표시한다. 누적 `total`은 컨텍스트 점유량 계산에 사용하지 않으며 정확한 점유율/남은 %를 만들어내지 않는다. null/0 한도는 미제공, 알림 없음은 정보 미수신으로 표시한다. 값은 마지막 수신 시각을 붙여 메모리에만 유지한다. 스냅샷은 Thread ID별 최대 1000개로 제한하고 화면 대상 ID에만 전달하며 연결 교체/읽기 오류 시 현재 값으로 재사용하지 않는다.
- 기존 Windows 소켓 상대 검증과 요청 제한을 유지한다. `thread/read`는 `includeTurns:false`만 허용한다. 서버가 승인을 요청해도 응답하지 않는다. 추가 로그는 조회 메서드·성공/실패 분류·주간 창 개수·토큰 알림 수신 Thread ID뿐이며 계정 ID/메일/한도 응답 원문/대화는 기록하지 않는다. 저장 경로는 기존 EXE 옆 data/logs만 사용한다.
- 실제 0.167.1: 주간 창이 primary에 반환됨(10080분, 당시 사용 9%, 초기화 2026-11-18 19:28:38 KST). 두 Loaded Thread의 메타데이터에는 tokenUsage/modelContextWindow가 없고 알림도 미수신이었다. 컨텍스트 숫자 수신·표시는 모의 데이터 시험 결과와 구분한다.

### 컨텍스트의 제한된 세션 기록 보완

- 표시 확장: `last.totalTokens`/`last_token_usage.total_tokens`를 최근 컨텍스트 토큰 수로 읽는다. 남은 %는 baseline=12000, usable=window-baseline, used=max(0,last.total-baseline), remaining=max(0,usable-used)로 계산하고 remaining/usable*100을 반올림한다. window<=12000은 0%, window/last.total 미제공이면 %를 표시하지 않는다. 누적 total_token_usage는 여전히 사용하지 않는다. 이는 Codex CLI의 사용자 제어 가능 컨텍스트 추정치이며 단순 used/window 비율과 다를 수 있다.
- 근거: [protocol.rs](https://github.com/openai/codex/blob/rust-v0.167.1/codex-rs/protocol/src/protocol.rs), [status/card.rs](https://github.com/openai/codex/blob/rust-v0.167.1/codex-rs/tui/src/status/card.rs), [status/helpers.rs](https://github.com/openai/codex/blob/rust-v0.167.1/codex-rs/tui/src/status/helpers.rs). K/M/B/T 단위 반올림과 주간 한도의 12시간제 영문 날짜를 맞추되 시간대는 기존 KST를 유지한다.
- API 응답에 컨텍스트 통계가 없고 읽기 전용 연결에 토큰 알림이 오지 않는 것을 실제로 확인하여 보완한다. AGENTS.md의 "읽기에도 가능한 한 공식 데몬 API" 원칙에 따라 알림을 우선한다. Context 기본 열 표시를 위해 상세 펼침 여부와 관계없이 각 5초 메타데이터 조회에서 정상 수신한 Thread에만 기록 조회를 적용한다. 선택 화면은 Loaded+선택 ID, 모니터 화면은 선택 ID이며 날짜 필터로 숨긴 후보도 메타데이터 조회 범위에 포함된다. 파일별 헤더/꼬리 읽기 한도는 유지하므로 전체 읽기 비용은 해당 세션 수에 비례한다. Enter는 표시만 토글하고 별도 조회를 유발하지 않는다.
- 새 RPC는 없다. 기존 `thread/read {threadId,includeTurns:false}`의 `thread.path`를 내부용 필드로 받아 해당 파일만 연다. 경로를 생성/검색하지 않으며 CLI JSON 출력에는 path를 추가하지 않는다.
- 로컬 절대 경로, CODEX_HOME 아래 sessions/archived_sessions의 canonical 경계, rollout 파일명과 ID, 첫 session_meta.payload.id를 검증한다. UNC/범위 밖/다른 Thread/없는 파일/잘못된 헤더는 거부한다. 열린 파일은 일반 파일이어야 한다.
- OpenOptions는 read만 설정하고 Windows 공유 읽기/쓰기/삭제를 모두 허용하여 기존 writer를 막지 않는다. 헤더 최대 1 MiB, 파일 끝 최대 1 MiB의 완결된 줄만 읽는다. 최신 `event_msg/token_count`의 info.model_context_window와 last_token_usage.input_tokens/output_tokens, record.timestamp만 반환하며 누적 total은 사용하지 않는다.
- 구문/형식이 다른 줄, info:null, 기록 중인 미완성 마지막 줄은 건너뛴다. 정보가 없으면 None, 경로/파일 오류는 별도 로그의 오류 분류만 남긴다. 둘 다 세션 상태 조회 실패로 바꾸지 않는다. 기록이 한도 밖에 있거나 헤더가 너무 크면 수치를 얻지 못할 수 있다.
- 파일은 쓰기/생성/수정/복구/삭제/권한 변경하지 않는다. OS 파일 읽기 I/O와 transient JSON 처리만 추가하며 대화 본문·파일 경로·원문을 viewer JSON/로그에 저장하지 않는다. 상태 변경 RPC와 DB/설정/메모리 직접 접근도 추가하지 않는다.
- 실제 0.167.1의 두 Thread 기록에서 model_context_window=760000을 읽었으며 서로 다른 last 입력/출력과 기록 시각을 확인했다. UI는 API 수신 시각과 기록 시각/출처를 구분한다.

공식 TUI는 `thread/status/changed`, `turn/started`, `thread/closed`, `thread/name/updated` 등 알림을 반영한다. 해당 메서드 이름과 세션 구독 조건은 0.167.0에서 확인한다.

**첫 릴리즈**: 적정 간격의 메타데이터 조회(예: 수 초 간격, 아직 미확정)로 안전하게 시작. 서버와 CLI에 부하나 상태 변화가 없는지 테스트.  
**후속**: 이벤트 알림이 안정적이고 읽기 전용 요구사항에 적합하면 이벤트 중심 갱신으로 전환.

## 5. `Stored 0` vs `Loaded 2` 재현 이슈

- `2026-11-11`: `list --range today` → `scope=Stored` 0개.
- 같은 시점 `list --scope loaded` → 2개(오늘 생성된 `idle`, `active`).

가능성은 **아직 가설**이다. 다음 순서로 조사한다.

1. 기존 프로토타입의 `Stored` 요청에 있는 source, archived, limit, cwd, provider, DB-only 필터를 검사.
2. 서버의 `thread/list` 응답 JSON과 `thread/loaded/list`를 비교하되, 민감한 대화 본문은 외부 공유하지 않는다.
3. DB-only 요청이 실패하는 경우 **명시적 오류**를 출력하고 `0개`로 오인하지 않는다.
4. `thread/list`가 내부적으로 스캔·복구를 수행하는 경로를 피한다.
5. 최종적으로 Stored 목록이 없더라도 **Loaded 기반 모니터 기능을 사용할 수 있도록** 유지한다.

## 6. 근거

- https://learn.chatgpt.com/docs/app-server
- https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/tui/src/app/agents_overview_view.rs
- https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/tui/src/app/agents_overview_threads.rs
- https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/tui/src/app/agent_center/rows.rs
- https://github.com/openai/codex/blob/main/codex-rs/app-server/README.md

## 2026-11-13 조회 확장 계약

thread/read의 선택적 model/reasoningEffort를 상세에 표시한다. Loaded는 현재 설정, notLoaded는 최근 저장 설정이며 per-turn execution telemetry가 아니다. 값 누락은 미제공, 메타데이터 오류/지연은 확인 불가로 표시한다. CLI JSON에는 새 필드를 직렬화하지 않는다.

thread/turns/list를 조회 허용 목록에 추가했다. threadId/cursor/limit:20/sortDirection:desc/itemsView:full을 전송하고 data[].items 및 nextCursor를 읽는다. 별도 연결로 요청하고 서버/형식 오류는 그대로 화면에 표시한다. includeTurns:true/resume/구독/상태 변경/파일 직접 읽기 폴백을 추가하지 않는다. 대화는 메모리에만 보관하고 진단 로그에는 본문을 넣지 않는다. 조회는 디스크 이력을 읽는 I/O를 유발할 수 있으며 서버 내부 무변경을 파일 감사로 보장한 것은 아니다.
