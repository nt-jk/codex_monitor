# Codex App Server 조회 프로토콜과 Status 정의

> **2026-11-16 설계 보완:** 플러그인/수집기 경로는 [통합 관측 계획 rev.2](OBSERVATION_ARCHITECTURE_PLAN.md)의 coverage·식별자·유실·snapshot/stream·인증 계약을 따른다. 아래 Claude CLI/AP0 절은 CLI 조회 후보에 대한 과거 설계이며 새 세 후보의 공통 필수 수집 경로가 아니다. 현재 실행 코드의 RPC 계약은 변경하지 않았다.

> **2026-11-16 개발 로그 옵션(과거 자동 로그 설명보다 우선):** 파일 로그는 기본 꺼짐이다. 전역 CLI 옵션 `--debug-logs`를 명시한 실행에서만 기존 진단 이벤트를 EXE 옆 logs/에 기록한다. 옵션이 없으면 폴더 생성·기존 로그 접근·보존 개수 정리를 하지 않는다. API 계약과 조회 동작은 그대로이며 data 저장은 계속 금지한다.


> **2026-11-16:** data 저장·복원은 제거했다. 선택/표시 이름/기간 필터는 실행 중 메모리에만 유지하며 뷰어 파일은 EXE 옆 logs만 저장한다. 아래 과거 선택 JSON 저장 관련 설명은 현재 동작에서 제외한다. API 메서드·요청/응답 계약과 읽기 전용 제약은 변경하지 않았다.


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

기존 `thread/read {threadId, includeTurns:false}` 응답의 `thread.reasoningEffort`가 `persistent`이면 Model 색점과 Effort 값에 청록색(`#2DD4BF`)을 적용한다. 이 값은 GPT-6.3 Astra의 장시간 작업 모드를 나타낸다. 누락·`null`·알 수 없는 문자열은 기존 기본색을 사용하고, 요청 실패·지연은 기존 조회 상태를 따른다. 새 RPC나 세션 설정 변경은 없다. [App Server Thread 스키마](https://github.com/openai/codex/blob/main/codex-rs/app-server-protocol/schema/typescript/v2/Thread.ts), [Codex 추론 설정 소스](https://github.com/openai/codex/blob/main/codex-rs/protocol/src/openai_models.rs)

미니 모니터링의 제목은 기존 `thread/read {threadId, includeTurns:false}` 응답의 최신 `thread.name`과 `thread.preview`를 사용한다. 둘 다 비어 있으면 기존 서브에이전트 식별 정보 또는 Thread ID를 사용한다. 조회가 실패하면 마지막으로 성공한 메타데이터와 조회 오류 표시를 유지한다. 제목 갱신으로 인한 추가 요청이나 Codex 상태 변경은 없다.

thread/turns/list를 조회 허용 목록에 추가했다. threadId/cursor/limit:20/sortDirection:desc/itemsView:full을 전송하고 data[].items 및 nextCursor를 읽는다. 별도 연결로 요청하고 서버/형식 오류는 그대로 화면에 표시한다. includeTurns:true/resume/구독/상태 변경/파일 직접 읽기 폴백을 추가하지 않는다. 대화는 메모리에만 보관하고 진단 로그에는 본문을 넣지 않는다. 조회는 디스크 이력을 읽는 I/O를 유발할 수 있으며 서버 내부 무변경을 파일 감사로 보장한 것은 아니다.

## 2026-11-13 입력·추가 대기 누락 조사 (구현 변경 아님)

사용자 캡처의 `Queued follow-up inputs / 1 question / shift+← to answer`를 설치 CLI 0.167.2의 스키마와 공식 소스 `rust-v0.167.2`에 대조했다. **작업을 막는 요청과, 작업 중 답변할 수 있는 비동기 질문은 별개**다. 캡처 당시의 원시 API 응답을 수집한 것은 아니므로 그 순간 Thread.status까지 실측했다고 해석하지 않는다.

### 현재 모니터가 놓치는 부분

| 대기 유형 | 서버/CLI 표현 및 현 모니터의 한계 |
|---|---|
| 비동기 후속 질문 | `agentMessage.questions[]`의 title/options로 전달되고 CLI가 로컬 질문 목록에 보관한다. 캡처와 같은 후속 입력 영역에 표시한다. 그 자체로 기존 두 대기 플래그에 포함되지 않으므로 Working 중에도 질문이 있을 수 있다. 현재 메타데이터 폴링은 includeTurns:false이며 대화 파서도 text만 취하고 questions는 버린다. |
| 동기 사용자 질문 | `item/tool/requestUserInput`은 서버에서 waitingOnUserInput을 설정하므로 기존 Needs input 매핑 대상이다. 0.167.2 스키마에는 필수 isBlocking과 deprecated autoResolutionMs가 있다. 현재는 차단 여부·질문 수·내용을 표시하지 않는다. 비동기 agentMessage 질문과 같은 요청으로 취급하지 않는다. |
| 명령·파일·권한·네트워크 승인 | 명령/파일 승인 및 `item/permissions/requestApproval`은 waitingOnApproval에 포함된다. 네트워크 승인은 명령 승인 요청의 networkApprovalContext로 구분된다. 현재는 포괄적인 승인 사유만 표시한다. |
| MCP 입력·앱 승인·사용자 확인 | `mcpServer/elicitation/request`의 form/URL/사용자 확인 경로도 서버에서 승인 플래그를 설정한다. 현재 Needs input은 감지할 수 있지만 구체적인 요구 사항은 구별하지 못한다. 플래그만으로 어떤 앱·어떤 URL의 확인인지 복원하지 않는다. |
| 승인과 질문 동시 대기 | 서버는 두 플래그를 함께 반환할 수 있다. 현재 waiting_reason은 Approval을 먼저 반환하므로 입력 대기 사유가 가려진다. |
| 후속 메시지·steer 전송 대기 | CLI에 다음 도구 호출 뒤 보낼 메시지, 턴 끝에 재전송할 메시지, 일반 후속 입력 대기열이 각각 있다. 현재 모니터는 CLI 로컬 대기열을 읽지 않는다. 실험적 thread/queue/list는 서버의 별도 큐이며 모든 CLI 로컬 대기열을 반영한다고 가정할 수 없다. |
| 하위 에이전트·도구·hook 완료 대기 | 작업 항목/이벤트에는 협업 wait, 도구 실행, hook 진행 정보가 있지만 메타데이터의 두 플래그만으로 원인을 식별할 수 없다. 현재는 보통 Working 범주만 보인다. 부모에 자식의 Needs input을 자동 전파하는 구현도 없다. |
| 재시도·연결 복구·안전 검사 | 서버의 error.willRetry, model/safetyBuffering/updated 및 CLI 재연결 화면은 작업/연결의 진행 상황이다. 현재는 이런 대기 사유를 해석하지 않는다. 모니터 자신의 Unavailable/Stale과 원래 CLI의 재연결 대기를 혼동하면 안 된다. |

### 확인 근거와 읽기 전용 확장의 경계

- 설치 바이너리에서 `codex app-server generate-json-schema --out target/wait-state-research/schema` 및 `--experimental --out target/wait-state-research/schema-experimental`을 실행했다. 기본 스키마의 ThreadActiveFlag는 기존 두 값뿐이다. Thread 메타데이터에는 CLI의 미답변 질문 목록/개수나 로컬 전송 대기열 필드가 없다. 실험적 thread/queue/list는 threadId/cursor/limit → data/nextCursor 계약이며 현재 모니터에서 호출하지 않았다.
- 공식 소스의 `tui/src/bottom_pane/pending_input_preview.rs`는 질문이 있을 때 캡처의 후속 입력 헤더를 표시한다. `tui/src/chatwidget/streaming.rs`는 실시간 agentMessage의 questions를 질문 편집기로 전달한다. `tui/src/bottom_pane/async_questions/state.rs`는 로컬 응답/건너뛰기/만료·복원 상태를 관리한다. 과거 messages의 questions 개수를 그대로 현재 미답변 개수로 표시하면 오탐할 수 있다.
- `app-server/src/bespoke_event_handling.rs`의 RequestUserInput은 사용자 입력 guard, Exec/ApplyPatch/RequestPermissions/Elicitation은 승인 guard를 설정한다. `app-server/src/thread_status.rs`는 두 guard의 개수로 기존 대기 플래그를 만든다. 상태 변환 규칙 자체에 새 enum이 빠진 문제는 아니다.
- 현재 `client::notification`은 토큰 알림만 해석하며, 서버 요청은 응답하지 않고 해당 조회를 오류로 종료한다. thread/read/turns/list로 상세 요청을 구독·재생받는다고 가정하지 않는다. 상태는 조회 완료 후 5초 간격이므로 사이에 생겼다가 해소된 짧은 대기도 놓칠 수 있다.
- 후속 개선 시 공식 Status는 유지하면서 질문/승인/내부 대기를 보조 표시하는 방향이 적절하다. 질문 존재와 **현재 미답변 확정**을 구분해야 한다. 안전한 읽기 API만으로 확인할 수 없는 CLI 로컬 상태는 미확인으로 남긴다. 구독/권한 참여/resume/응답 전송은 이번 조사에서 수행하지 않았다.
- 공식 문서: [App Server의 이벤트·승인·사용자 입력](https://learn.chatgpt.com/docs/app-server). 문서보다 설치 스키마가 더 자세한 비동기 질문/isBlocking 정의를 제공하므로 두 근거를 구분했다.
- 검증 범위는 코드·스키마 대조다. 연결 도구로 현재 세션 목록도 읽었지만 캡처 당시의 대기를 재현하지 않았으며, 실제 질문/승인 생성·답변·해결 시험과 전체 이벤트 전달 검증은 하지 않았다. 실행 코드 변경이 없어 테스트/빌드 재실행은 하지 않았다.

### 세 가지 표시 예 외에 확인한 추가 유형

앞서 제시한 Working / Working·답변 대기 / Needs input·승인 대기는 전체 상태 목록이 아니다. 다음은 설치 0.167.2 스키마와 공식 소스의 추가 표시 후보이며, 새 TUI 구현이나 실제 수신 성공을 뜻하지 않는다.

| 추가 유형 | 필요한 구분 / 근거 |
|---|---|
| 작업을 막는 질문 | Needs input·답변 대기. 작업과 병행하는 비동기 질문과 별개다. item/tool/requestUserInput의 isBlocking을 확인해야 한다. |
| 여러 대기 동시 존재 | 질문·승인을 동시에 표시한다. 플래그 두 개가 동시에 올 수 있으므로 한 사유로 덮지 않는다. |
| 계획 실행 여부 선택 | CLI의 Implement this plan? / Plan 유지 / 새 컨텍스트 구현 선택창. tui/src/chatwidget/plan_implementation.rs의 로컬 UI이며 서버 대기 플래그로 반드시 노출되는 상태가 아니다. 계획 항목이 있다는 이유만으로 현재 선택창이 열렸다고 판정할 수 없다. |
| 인증·외부 확인 | model/verification, MCP elicitation의 URL/사용자 확인 요청. 일반 답변이나 명령 승인과 요구 행동이 다르다. 실제 확인 요청을 확보해야 세부 사유를 표시할 수 있다. |
| 하위 작업 완료 대기 | CollabAgentTool=wait 및 collabAgentToolCall의 진행 상태. 일반 Working과 구별 가능한 활동 정보이나 자식이 존재한다는 이유만으로 부모를 대기 중으로 판정하지 않는다. |
| 도구·hook·MCP 준비 | commandExecution/mcpToolCall/dynamicToolCall의 inProgress, 동기 hook/started→completed, MCP starting→ready/failed/cancelled. 작업 진행 정보이며 사용자 답변 대기로 잘못 표시하지 않는다. 비동기 hook도 별도로 구별한다. |
| 자동 심사·안전 처리 | item/autoApprovalReview/started→completed와 model/safetyBuffering/updated. 자동 심사는 사용자의 승인 입력과 별개다. tui/src/chatwidget/safety_buffering.rs는 계속 기다리는 기본 동작과 선택적인 빠른 모델 재시도 메뉴를 구별한다. |
| 재시도·연결 복구 | error.willRetry 및 CLI reconnect 상태. 자동 복구가 진행되는지 최종 오류로 끝났는지 구분하며, 모니터 자체 연결 오류와 섞지 않는다. |
| 후속 입력 전송 보류 | 다음 도구 호출 이후/턴 종료 이후/일반 입력 큐를 구분한다. CLI 로컬 큐와 서버 thread/queue/list는 동일한 범위가 아니다. |
| 목표 실행의 정지·막힘 | ThreadGoalStatus의 paused/blocked/usageLimited/budgetLimited. 목표의 상태이며 Thread.status와 독립이다. ThreadGoalGetResponse.goal은 null일 수 있으므로 목표가 없는 일반 세션에 적용하지 않는다. |

- 한도 부족으로 실패/목표 제한이 발생한 경우와 **한도에 접근했다는 안내 메뉴**는 다르다. tui/src/chatwidget/rate_limits.rs의 Approaching rate limits / Switch to ... / Keep current model 메뉴가 보인다는 이유만으로 작업이 멈췄다고 판단하면 안 된다. 한도 수치만으로 대기 상태를 만들지 않는다.
- 기본 상태 Ready(다음 지시 가능), Inactive(미로드 또는 하위 종료/오류), Error와 모니터 관측 상태 Unavailable/Stale/Unknown도 기존처럼 별도로 필요하다. 이것들은 사용자 요청 대기 건수와 같은 개념이 아니다. 목표 상태에도 complete가 있으나 세션의 영구 종료와 같지 않다.
- 표시 설계는 공식 Status + 복수의 대기/활동 사유 + 정보의 확인 수준을 분리하는 방향이다. 사용자 조치가 필요한 질문·승인·인증을 먼저 보이게 하되, 수신하지 않은 CLI 로컬 상태는 추정해 확정 표시하지 않는다.
- 추가 대조 근거: 기본/실험 스키마 ServerNotification, ThreadTurnsListResponse, ThreadGoalGetResponse와 rust-v0.167.2의 tui/src/chatwidget/{goal_status,mcp_startup,safety_buffering,plan_implementation,rate_limits}.rs. 신규 RPC 호출·세션 변경·UI 자동 조작은 하지 않았다. 문서 변경에 git diff --check를 적용했으며 실행 코드 변경이 없어 테스트/빌드는 재실행하지 않았다.


## 2026-11-13 추가 정보 표시 구현 계약

- 재검토 보완: waitingOnUserInput guard는 isBlocking 값과 별개로 설정된다. 플래그만으로 모든 실행이 중단됐다고 판단하지 않는다. 비동기 질문의 로컬 30초 만료/확장 시 만료 해제/답변·건너뛰기는 현재 메타데이터로 복원할 수 없다.
- thread/goal/get은 GoalAccess::Read라도 미로드 경로에서 find_thread_path_by_id_str을 호출할 수 있다. rust-v0.167.2 rollout/src/list.rs의 이 탐색은 read_repair_rollout_path에 도달할 수 있으므로 자동 조회 허용 목록에 넣지 않았다. 목표 상태는 실제 수신 알림만 사용한다.
- 기본 연결의 initialize는 experimentalApi:false를 유지한다. 서버 큐 전용 추가 연결만 true를 사용하며 다른 capability는 설정하지 않는다. 같은 사용자·비승격 소켓 검증을 그대로 적용한다. 추가 정보 두 연결의 WebSocket frame/message 한도는 각각 8 MiB, 기존 연결은 기존 한도다.
- thread/turns/list: 최신 한 건에 threadId/cursor:null/limit:1/sortDirection:desc/itemsView:notLoaded를 전송한다. data[].id/status로 현재 턴을 찾는다. 진행 턴만 항목을 조회하고 조회 후 최신 턴을 다시 확인해 교체/완료된 턴의 표시를 버린다.
- thread/items/list: threadId/turnId/cursor/limit:100/sortDirection:desc만 허용한다. data[].turnId/item과 nextCursor를 읽고 턴 불일치·형식 오류·빈/반복 cursor는 실패로 처리한다. 최대 세 페이지이며 그 뒤 cursor가 남으면 부분 조회다. 신규 메서드의 잘못된 필드/범위는 전송 전 거절한다.
- 항목 조회의 -32601만 최신 full 턴 호환 조회로 전환한다. 일반 API 오류·연결 오류·응답 한도 초과에는 full 폴백하지 않는다. 호환 경로는 저장 이력 전체 재구성 I/O를 유발할 수 있어 30초 간격으로 제한하며, 8 MiB 초과면 조회 실패로 표시한다.
- thread/queue/list: 전용 실험 연결에서 threadId/cursor:null/limit:100만 사용한다. data[].id를 중복 검사하고 개수와 nextCursor 존재만 보관한다. 100개 이후는 +로 표시한다. 서버 큐 본문은 표시/로그/파일에 보관하지 않는다. 미지원 또는 큐 비활성은 현재 앱 실행 중 재요청을 억제한다. CLI 로컬 큐와 동일한 것으로 해석하지 않는다.
- 정보 worker는 한 번에 한 ID를 처리하며 총 두 worker다. 호출 완료 후 항목 10초, 호환/큐 30초에 다시 예약한다. 세션별 due 시간으로 순회하며 대상 목록 밖 캐시를 제거한다. 상태 5초/계정/대화의 기존 worker와 독립이다. 참고 부모는 추가 조회 대상이 아니다.
- ActivitySnapshot은 턴 ID/진행 여부, 감지 질문, 종류별 inProgress 항목, 최근 활동, 부분 조회, 출처/시각을 메모리에 보관한다. 질문은 item ID 중복을 제거하고 최대 300개, 본문/옵션은 각각 1024자·20개 옵션으로 제한한다. 감지 수와 미답변 수는 구분한다. 질문/활동은 최신 턴이 진행 중이고 메타데이터도 Active일 때만 현재 표시한다.
- 실제 수신 알림은 최대 128개로 제한하고 thread/turn 식별자를 대조한다. error.willRetry, 동기 hook, autoApprovalReview, safetyBuffering, verification, goal, MCP startup, environment 연결 알림만 해석한다. 종료 상태는 이전 시작을 대체하고 30초 지난 알림은 현재 표시하지 않는다. 구독/start/resume을 추가하지 않으므로 모든 이벤트 수신은 보장하지 않는다. 서버 요청에는 응답하지 않고 기존대로 조회 오류 처리한다.
- 메타데이터 오류/지연이면 확정 대기 및 현재 활동을 숨긴다. 항목은 조회 주기 3배(30/90초), 큐는 90초 초과 시 현재 표시를 숨긴다. 추가 조회 오류를 기본 세션 상태 오류로 바꾸지 않는다. 빈 정상 조회/부분 조회/미수신/오류를 구별한다.
- 세션 아래 추가 행과 Enter 상세에만 정보를 추가하고 기존 CLI info/list·선택 JSON 형식은 유지한다. 로그는 기존 EXE 옆 logs에 메서드·결과·소요 시간만 남긴다. 질문/본문/원시 응답을 디스크에 저장하지 않는다. 선택·필터·별칭 저장 이외의 작업 제어 API는 추가하지 않았다.


## 2026-11-13 질문 대기와 답변 완료 판정

- 기존 thread/items/list 및 최신 full thread/turns/list 응답의 `agentMessage.id`, `questions[]`와 `userMessage.content[]`의 text를 사용한다. 신규 RPC·구독·상태 변경은 없다. 요청 필드·8 MiB 응답 한도·최대 3페이지·미지원 메서드에만 full 호환 조회하는 조건은 유지한다.
- 비동기 질문 식별자는 JSON.stringify와 같은 compact JSON 문자열 `["request_user_input_async", messageId, questionIndex]`다. userMessage text 전체가 `<send_user_message_question_reply>`와 닫는 태그로 감싼 JSON 배열인 경우에만 `questionItemId`와 문자열 `answer`를 검증한다. 개별 질문 ID 또는 구형 클라이언트의 message ID가 일치하면 현재 대기에서 제외한다. 제목 유사도·후속 일반 문장·assistant/tool 본문으로 답변을 추측하지 않는다.
- answered_question_ids는 content JSON 배열을 받아 답변 ID 집합을 반환한다. 답변 본문은 보관·출력·로그 기록하지 않는다. ID는 비어 있지 않고 512바이트 이하, 한 스냅샷의 고유 답변 ID는 최대 300개다. 인식한 envelope의 JSON/ID/answer 형식 오류나 한도 초과는 추가 조회 오류로 전달해 잘린 답변 목록을 대기로 오인하지 않는다. 일반 메시지는 빈 집합이다. API 본문·계정 정보의 파일 저장은 추가하지 않았다.
- 최신 진행 턴과 Active 메타데이터가 모두 유효할 때, 답변과 매칭되지 않은 질문은 목록에 `질문 기록 · 답변 미확인 (N개)`와 상세 본문/선택지로 표시한다(2026-11-16 보완). 질문 기록만으로 대기를 확정하거나 주의 색으로 강조하지 않는다. 매칭된 질문은 현재 목록/상세에서 제거한다. waitingOnUserInput 플래그가 있을 때는 `질문 대기 중`으로 표시하며 이 경우 비동기 질문 요약을 중복하지 않는다. 승인 플래그와 공식 Status 매핑은 유지한다. 완료·턴 교체·정보 지연·조회 실패의 기존 폐기 조건도 유지한다.
- 대조 근거: [공식 App Server 문서](https://learn.chatgpt.com/docs/app-server), 설치 0.167.2 JSON 스키마와 같은 버전의 [질문 ID 생성·응답 처리](https://github.com/openai/codex/blob/rust-v0.167.2/codex-rs/tui/src/bottom_pane/async_questions/state.rs), [답변 envelope](https://github.com/openai/codex/blob/rust-v0.167.2/codex-rs/context-fragments/src/answered_question.rs). 질문 1개와 실제 답변 ID 1개가 일치하는 실제 수신도 확인했다.
- 기록과 별개인 CLI 로컬 건너뛰기·만료·전송 전 입력 큐는 여전히 관측할 수 없다. 로컬 창의 전체 상태와 일치한다고 보장하지 않는다. 후속으로 사용자가 실제 질문 대기 화면과 답변 후 질문 행이 사라진 화면을 제공했다. 해당 세션은 답변 후에도 Working이었다. 이 사용자 확인, 에이전트의 기존 답변 수신 대조, 모의 상태 전이 시험을 구분한다.

### 2026-11-16 질문 기록과 대기 확정의 분리

- 사용자 관측: 답변하지 않았는데 작업이 `not test`로 진행됐으며 원래 CLI 질문창과 모니터 질문 행이 남았다. 후속 화면에서는 이 수정 대화의 답변한 질문만 제거됐다. 원래 CLI의 건너뛰기/만료 발생 여부나 모델이 진행한 이유는 확인되지 않았다.
- `make_view` 입력은 기존 Thread의 `status.activeFlags`와 ActivitySnapshot의 질문·답변 ID·fresh/running이다. 반환 View는 플래그가 있을 때 대기 행과 confirmed/attention을 유지하고, 플래그 없이 기록만 있을 때 미확인 행과 상세 한계 안내를 반환한다. 후속 assistant 문장·도구 실행·질문 나이로 답변이나 만료를 추정하지 않는다.
- 요청/응답 필드, RPC 허용 목록, 페이지/응답 한도와 조회 오류·지연 폐기 조건은 변경하지 않았다. 신규 조회/구독/질문 답변·상태 변경 API 호출, 내부 파일 접근·저장은 없다. 원래 CLI의 질문창을 닫거나 모델 실행을 멈추는 기능은 추가하지 않았다.

## 2026-11-13 대기·활동 내용 미리보기

- RPC·구독·allowlist·요청 필드는 추가하거나 변경하지 않았다. 기존 thread/items/list 및 최신 full thread/turns/list 응답과 실제 수신 알림에 이미 있는 필드만 표시한다. thread/goal/get은 계속 호출하지 않는다. 서버 내부 조회 부작용 경계와 조회 주기는 기존 계약과 같다.
- EventNote::parse는 thread/goal/updated의 goal.status와 goal.objective, 동기 hook의 run.statusMessage(없으면 eventName), 자동 심사의 review.rationale, model/verification의 verifications 첫 항목을 제한된 메모리에 보관한다. 기존 threadId/turnId·종료 이벤트·30초 만료 조건을 유지한다. 미수신 내용은 추정하지 않는다.
- 목표 상태 active/paused/blocked/usageLimited/budgetLimited/complete는 한·영 문구로 표시하고 알 수 없는 값은 원문을 유지한다. 목표는 Thread.status와 독립이며 완료를 세션 종료로 바꾸지 않는다. 예: `목표 상태: 진행 중 · 문서 통합…`.
- 현재 미답변 질문의 첫 title을 목록에 붙인다. waitingOnUserInput과 함께 감지해도 요약 행은 중복하지 않는다. 기존 질문 ID·답변 envelope 대조와 답변/턴 변경/조회 지연/실패 시 폐기를 유지한다. 플래그만 있고 질문 본문이 없으면 CLI 확인 안내를 표시한다. 승인 플래그도 요청 본문을 확보했다고 추정하지 않고 CLI 확인을 안내한다.
- item_context는 inProgress 항목의 commandExecution.command, mcpToolCall.server/tool, dynamicToolCall.namespace/tool, fileChange.changes 첫 path, imageGeneration.revisedPrompt를 읽어 종류별 대표 한 건만 보관한다. 종류별 전체 감지 개수는 기존대로 유지한다. 완료된 항목은 현재 미리보기에 넣지 않으며 도구 arguments·실행 출력·파일 diff 본문은 새 표시 자료에 보관하지 않는다.
- preview(label, detail)는 제어문자 정리와 공백 합치기 후 본문을 표시 폭 최대 36칸(생략 `…` 포함)으로 줄여 `종류/상태: 내용`을 만든다. 원본 필드는 각각 최대 1024자이며 Enter 상세는 이 한도 안의 내용을 유지한다. 한·영, 한글/UTF-8, 창 폭에 따른 기존 한 줄 요약과 `외 N개`를 보존한다. 기본 Status·모델·Context·선택/키/CLI JSON은 변경하지 않았다.
- 누락/잘못된 선택적 설명 필드는 설명 없이 기존 라벨/개수를 표시한다. 기존 필수 필드 오류·추가 조회 실패 처리는 유지한다. 본문·명령·목표·사유는 메모리 표시용이며 로그/선택 JSON/새 파일에 저장하지 않는다. 추가 API나 제품 파일 직접 읽기·쓰기를 도입하지 않는다.
- 필드 근거는 설치 CLI 0.167.2에서 이미 추출한 ThreadItemsListResponse, ThreadGoalUpdatedNotification, HookStartedNotification, ItemGuardianApprovalReviewStartedNotification, ModelVerificationNotification 스키마다. 실제 목표/사유 수신과 모의 화면 검증은 CURRENT_IMPLEMENTATION.md에서 구분한다.

## Claude Code 관측 계약 — 설계 (2026-11-13)

**확인 수준:** 현재 `98c547d`의 실행 코드는 Codex 전용이다. 아래는 전달 명세의 공식 링크를 다시 열람해 확인한 문서 계약과 Adapter 설계다. 설치된 Claude의 버전/실응답/파일·프로세스 부작용을 측정하거나 Claude 명령을 실행하지 않았다. 구현 단계와 진행 조건은 [IMPLEMENTATION_PLAN.md](IMPLEMENTATION_PLAN.md#claude-code-관측-adapter-확장--검토-통합-2026-11-13)를 따른다.

### 조회 후보와 응답

| 용도 | 명령/입력 | 문서상 출력 | 오류·부작용·지원 경계 |
|---|---|---|---|
| 설치 정보 | 절대경로 `claude.exe --version` | 설치 버전 문자열 | 명시적 활성화 뒤에만 진단. 자동 설치·로그인·업데이트 없음 |
| Supervisor 진단 | `claude daemon status` | 상태·버전·소켓 위치·worker 수의 사람용 텍스트 | 미실행 시 exit 1. 안정적인 JSON으로 파싱하지 않으며 진단만으로 다음 조회의 무시작을 보장하지 않음 |
| 세션 snapshot | `claude agents --json --all` | 세션 항목의 JSON 배열 | 실제 지원 버전과 무시작 계약 확인 전에는 호출 경로를 활성화하지 않음. exit 0의 빈 stdout은 오류, 유효한 `[]`와 구분 |

공식 문서는 JSON 목록에 살아 있는 세션과 프로세스가 없어도 working/blocked인 background 작업을 포함하고, `--all`이 완료된 background 작업까지 포함한다고 설명한다. 전체 종료 interactive 대화나 내부 subagent 이력을 뜻하지 않는다. `--cwd` 범위 축소 기능은 있으나 초기 Adapter는 고정 CWD에서 전체 반환을 한 번 받아 선택 키를 추출한다. 공식 근거: [Agent view의 JSON 목록·스크립트 조회](https://code.claude.com/docs/en/agent-view#list-sessions-as-json), [CLI reference](https://code.claude.com/docs/en/cli-reference).

| 필드 | 문서상 제공 조건·의미 | 파싱/표시 기준 |
|---|---|---|
| cwd, kind, startedAt | 기본 필드, interactive/background, Unix 밀리초 | 단위 검증 후 UTC로 변환. resume/job 전환 후 최초 시작시각 보존 여부는 미실측 |
| id, state | background 작업의 짧은 ID와 작업 상태 | session UUID와 구분. 같은 문자열의 다른 제품/소스와 결합 금지 |
| pid, status | 프로세스가 살아 있을 때. busy/waiting/idle | PID를 영속 선택 ID로 쓰지 않음. 필드 없음은 생존 Unknown |
| waitingFor | status=waiting일 때의 사유 | 승인/질문·MCP 입력/sandbox/worker/dialog 등 원문과 분류 보존; 요청 payload나 응답 권한을 확보했다는 뜻이 아님 |
| sessionId, name | 제공되는 경우 대화 UUID·이름 | 제목·cwd로 식별자를 대체하지 않음 |

형식/필수 필드 오류는 전체 실패 또는 명시적인 partial로 처리한다. 행을 무음 누락하고 complete로 표시하지 않는다. 추가 필드는 수용하며 새 enum 값은 Unknown으로 남긴다. 부분 성공 시 반환되지 않은 선택의 캐시/선택을 삭제하거나 마지막 성공 시각을 새로 쓰지 않는다. 실제 fixture는 AP0에서 비식별화해 확보한다.

### 작업·프로세스·관측 상태

| Claude 원본 state | 공통 Status 제안 |
|---|---|
| working | Working |
| blocked | Needs input |
| done | Ready |
| failed | Error |
| stopped | Inactive |
| 알 수 없는 값 | Unknown |

이 매핑은 모니터 정책이며 Claude 실측 결과가 아니다. 공식 의미에서 done은 프로세스가 없어도 다음 지시를 기다릴 수 있고, blocked는 사용자 개입이 필요한 상태다. state 없는 interactive 행은 문서상 status 값과 실응답을 대조한 뒤 별도 정책으로 매핑한다. 예를 들어 busy→Working, waiting→Needs input, idle→Ready는 구현 시 검증할 정책이다. state/status가 모순되면 원시 값과 모순을 표시하고 임의 우선순위로 숨기지 않는다. [공식 state 설명](https://code.claude.com/docs/en/agent-view#read-session-state-from-a-script).

원시 state/status/waitingFor, 프로세스 생존, 관측 Fresh/Stale/Unavailable/NotObserved, capability Supported/Unsupported/Unverified를 분리한다. 목록 누락은 종료가 아니며 조회 오류는 작업 Error가 아니다. 원본 source_updated_at와 모니터 observed_at도 구분한다.

Codex는 공식 0.167.0 매핑을 그대로 유지한다. 특히 비동기 질문은 Working 중에도 존재할 수 있으므로 위 공통 Status에 흡수하지 않고 기존 `activity` 채널을 유지한다. 질문 ID와 답변 envelope 대조, 승인과 질문의 동시 표시, 완료/턴 교체/지연 때 폐기는 앞 절의 현재 계약이 기준이다.

### 관측 부작용과 활성화 조건

1. 모니터는 제품 내부 파일을 직접 쓰거나 상태 변경 명령을 보내지 않는다.
2. 공식 조회 CLI 자체가 로그/캐시를 쓰거나 Supervisor를 시작하는지는 별도로 확인한다. 조회라는 이름만으로 제품 폴더 전체의 무변경을 주장하지 않는다.
3. Agent view 진입 시 Supervisor가 시작된다는 공식 설명은 JSON 분기의 무시작 보장이 아니다. JSON 분기의 설치 버전 계약/구현 근거와 격리 검증을 확보한다. 기존 Supervisor가 있다는 사전 확인이나 한 번의 전후 프로세스 목록만으로 중간 종료 시의 동작까지 증명하지 않는다.
4. 자동 시작이 확인되거나 안전한 조회를 확인하지 못한 경로는 ObservationUnsafe/미확인으로 차단한다. 실제 작업을 종료하거나 설정을 바꿔 검증하지 않는다. AP0에서 안전한 경로를 확보하지 못하면 AP1 이후 공통화 구현도 보류한다.

공식 근거: [Supervisor 수명주기](https://code.claude.com/docs/en/agent-view#the-supervisor-process). 직접 외부 Rust 클라이언트용 안정적인 Supervisor 소켓 계약은 이번 검토에서 확보하지 못했다. 내부 DB/파일 파싱으로 우회하지 않는다.

### CLI runner 설계

- 명시적으로 활성화된 제품만 probe/poll한다. 네이티브 claude.exe의 신뢰할 수 있는 절대경로를 고정하고 인수 배열로 실행한다. `.cmd`/`.bat`/별칭·PowerShell/cmd fallback은 별도 지원 대상이며 암묵적으로 실행하지 않는다.
- stdin은 닫고 stdout/stderr를 각각 pipe로 동시에 읽는다. CWD는 EXE 하위의 검증된 뷰어 소유 위치로 고정한다. 제품 환경은 출력/저장하지 않으며 소스에 영향을 주는 CLAUDE_CONFIG_DIR는 source_id 바인딩과 일치시킨다.
- 초기 제안값은 전체 deadline 10초, poll 5초, stdout 4 MiB/stderr 64 KiB다. 공식 제한이 아니며 AP0 실측 후 조정한다. 같은 소스의 poll을 중첩하지 않는다.
- 무제한 read_to_end/wait_with_output 뒤에 timeout을 검사하지 않는다. deadline은 실행·양쪽 pipe 읽기·종료·수거에 적용하며, 출력 초과·빈 stdout·malformed JSON·비정상 exit·유효한 빈 배열을 구분한다.
- 시간/크기 초과나 앱 종료 시 자신이 생성한 조회 helper만 정리하고 wait/reap한다. 상속된 pipe 핸들을 다른 프로세스가 보유해도 reader 취소와 회수가 가능해야 한다. 무제한 reader join 또는 detach한 reader의 누적을 허용하지 않는다. 가능한 취소 방식과 정리 시간 한도를 Windows runner 구현에서 검증한다.
- 제품 서비스/세션 PID나 이름으로 종료하거나 프로세스 트리를 무차별 종료하지 않는다. helper와 제품 수명주기를 분리할 수 없는 경로는 미지원이다.
- 허용 명령은 검증한 --version, daemon status, agents --json --all뿐이다. claude 단독 실행·프롬프트·-p·--bg·attach·resume·respawn·stop·rm·daemon 시작/종료·권한 우회 옵션은 포함하지 않는다.
- 전체 출력·제목·cwd·본문·credential을 로그에 넣지 않는다. 외부 문자열의 ANSI/OSC/제어문자와 길이를 제한한다. 저장 경로·제품 파일 보호·CLI/JSON 호환성은 통합 계획의 경계를 따른다.

### 기능 지원 범위

목록 coverage와 세션별 capability를 함께 표시한다. Codex Loaded/Stored·대화·모델/Effort·트리·Context·계정 한도는 기존대로 유지한다. Claude는 확인된 snapshot/날짜만 초기 목표이며 대화 페이지·관계·사용량은 계약/실측이 없으면 Unsupported다. `logs` 출력을 전체 대화 API로 취급하거나 같은 ID의 Codex 조회로 fallback하지 않는다. 미지원 수치는 `—`이며 0%가 아니다. 제품·계정/소스 한도는 서로 합산하지 않는다.

## 2026-12-24 · TUI / APP의 공통 EXEC 조회

- 선택 화면의 5초 갱신에서 기존 Loaded 및 선택 ID 조회 후 `thread/list`를 호출한다. 요청 필드는 `sourceKinds=["exec"]`, `modelProviders=[]`, `useStateDbOnly=true`, `sortKey="updated_at"`, `sortDirection="desc"`, `limit=100`, `cursor=null`이다. 응답의 `data[]`에서 source가 exec인 항목의 id, createdAt, name, model, reasoningEffort, status, path 등을 읽는다. 다음 갱신에서도 첫 페이지와 진행 중인 다음 페이지 한 개까지 읽는다. 빈 커서·반복·1000개 초과 후속 커서·과대 페이지·역직렬화 오류는 EXEC 검색 오류로 표시하며 직전 목록과 성공한 CLI 결과를 보존한다. DB 전용 옵션으로 로그 스캔 복구 요청을 피한다. 서버 내부 부작용까지 무변경임을 보증하지 않는다.
- 후보는 Loaded와 EXEC를 ID로 합치고 기존 선택을 유지한다. CLI 유형 필터는 비 EXEC 후보를 표시하며 기간은 기존 생성일 기준이다. 실행 유형 필터는 선택 화면에만 적용된다. APP의 `/api/selection`은 선택적 source(all/cli/exec)를 받으며 모니터 화면에서 변경을 거부한다. 공통 목록에 exec, officialStatus, contextSize, contextUsed, totalTokens가 추가된다. 선택·필터는 메모리에서만 유지한다.
- 선택 전에는 별도 읽기 전용 연결에서 필터를 통과한 EXEC 후보의 최신 턴 한 건을 확인한다. 완료 시각과 결과가 확인된 턴은 항목 조회를 생략한다. 나머지는 thread/items/list의 limit=1, cursor=null, sortDirection=desc로 최신 항목 한 건을 확인하고 턴을 재검증한다. 응답의 본문·명령·출력은 즉시 제거한다. 대기열 API의 기존 limit=100 제한은 그대로 유지한다. 최근 변경된 후보는 약 10초 간격으로 조회한다. 오래된 후보는 updatedAt 변경 또는 5분 경과 시 재확인한다. 화면에서 상세를 닫아도 후보 관측을 이어가며 상세 만료만으로 Unavailable을 표시하지 않는다. 상단 Working*에는 활동 추정 건수가 포함된다.
- 사용자 선택 또는 상세 열기 시 별도 연결에서 약 10초마다 `thread/turns/list`(threadId, cursor=null, limit=1, sortDirection=desc, itemsView=notLoaded) → `thread/items/list`(threadId, turnId, cursor=null, limit=100, sortDirection=desc) → 최신 턴 재확인 순으로 조회한다. 최신 턴 id/status가 달라지거나 항목의 turnId가 다르면 해당 관측을 버린다. 조회 오류 및 30초가 지난 활동 스냅샷은 현재 활동으로 재사용하지 않는다. 더 오래된 메시지는 대화 페이지에서 확인한다. EXEC에는 큐 조회를 요청하지 않는다.
- 턴 startedAt/completedAt은 초, 항목 startedAtMs/completedAtMs는 밀리초 단위이다. `notLoaded` EXEC의 공식 상태는 기존 Inactive로 보존한다. 별도의 활동 표시는 유효한 완료 시각과 completed/failed가 함께 있을 때 최신 턴 결과를 우선한다. 그 외는 최신 기록 시각 또는 연속 조회에서 확인한 최신 턴·항목 ID/상태 변화 시각으로 Working* (30초 이내), Recent (120초 이내), Unknown을 구분한다. 프로세스와 PID는 조회하거나 연결하지 않는다. 0.180.0 실측에서는 실행 중에도 interrupted, completedAt=null이 관측됐다.
- 최근 agentMessage.text, commandExecution.command/status/exitCode/aggregatedOutput은 제어문자를 정리하고 각각 최대 1024자만 상세에 표시한다. APP은 권한을 확인한 상세 응답에만 본문을 포함한다. 공통 SSE, 디스크 및 진단 로그에는 본문을 추가하지 않는다. 별도 실행기 파일을 읽지 않는다.
- Context는 기존 API 알림 last.totalTokens와 modelContextWindow를 사용한다. 누적량은 별도 total.totalTokens이다. 기존 읽기 전용 보완 경로에서는 검증된 세션 기록의 last_token_usage.total_tokens, model_context_window, total_token_usage.total_tokens를 구분한다. 후보 중 최근 EXEC 5건까지 미리 확인하고 선택된 ID는 thread/read(includeTurns=false) 단계에서 기존 정책을 따른다. 통계 부재 시 미제공으로 둔다. 제어 요청, 세션 재개, DB 직접 접근 및 파일 쓰기를 추가하지 않았다.
