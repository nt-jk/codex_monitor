# Codex App Server 조회 프로토콜과 Status 정의

> 기준 버전: **Codex daemon 0.167.0** (사용자 Windows PC에서 실측).  
> 공식 코드: https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/tui/src/app/agents_overview_view.rs

## 1. 아키텍처 / 조회 경로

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
