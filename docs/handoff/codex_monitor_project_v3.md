# Codex Session Monitor — 통합 개발 이관 문서

> 2026-11-11 / Windows 11 / Codex CLI daemon 0.167.0 / Rust TUI

**이 문서는 이전에 동작한 Rust 프로토타입의 원본 소스를 포함하지 않습니다.** 기존 `codex-session-probe` 프로젝트의 `Cargo.toml` 및 `src/`를 계속 사용하세요. 이 패키지에는 설계 문서, 다이어그램, Status 변환 참고 코드, 병합 스크립트가 들어 있습니다.

![전체 아키텍처](diagrams/architecture.png)

## 전체 구조 — Mermaid

```mermaid
flowchart LR
    subgraph Viewer["Rust TUI 프로그램 (우리가 구현)"]
      UI["세션 선택/모니터 UI\n오늘 · 7일 · 1개월 · 전체"]
      Selection["선택 관리자\nThread ID 체크 목록"]
      Client["읽기 전용 API 클라이언트\ninitialize + JSON-RPC"]
      JSON[("뷰어 소유 selected-threads.json")]
      UI --> Selection
      Selection -->|선택된 ID만 조회| Client
      Selection -->|선택 및 필터 저장| JSON
      Client -->|상태 표시| UI
    end

    subgraph Codex["기존 Codex (사용자 PC에서 실행 중)"]
      Daemon["Codex App Server daemon 0.167.0\nWindows UDS + WebSocket"]
      Threads["로드/저장 세션\nThread status / flags"]
      Internal[("Codex 내부 저장소\nDB · rollout · 설정 · 메모리")]
      Daemon --> Threads
      Daemon -.-> Internal
    end

    Client -->|"thread/loaded/list · thread/read"| Daemon
    Guard["보호 규칙\nCodex 파일 직접 수정 금지\n세션 생성/중단/재개 금지"]
    Guard -.->|직접 변경 없음| Internal

    classDef own fill:#EAF5FF,stroke:#6AADD6,color:#153D58;
    classDef codex fill:#EBF7EE,stroke:#80BD92,color:#25553C;
    classDef note fill:#FFF7E6,stroke:#E2BE7A,color:#6C5121;
    class UI,Selection,Client own;
    class Daemon,Threads codex;
    class JSON,Internal,Guard note;
```


---

# 시작 안내

<small>원본 파일: `START_HERE.md`</small>

# Codex Session Monitor — 시작 안내

**원본 Rust 소스:** 이전에 받았던 `codex-session-probe-v0.1.0-windows-x64.zip` 파일 또는 이미 압축을 풀어 둔 `C:\Users\natha\Downloads\codex-session-probe`의 `Cargo.toml`·`src/`를 그대로 사용한다. 현재 이관 ZIP에는 원본 소스를 포함하지 않으며, `reference/status_mapping.rs`는 새로 작성한 참고 코드이다.

**문서 이관:** 이 ZIP을 풀고, 아래 명령을 실행한다.

```powershell
.\scripts\merge_handoff.ps1 -RepoPath "C:\Users\natha\Downloads\codex-session-probe"
cd "C:\Users\natha\Downloads\codex-session-probe"
codex
```

**Codex 첫 지시:** `docs/CODEX_PROMPT.md` 내용을 붙여 넣는다.

**그림:** `diagrams/architecture.png` / `diagrams/architecture.mmd`. 이번 설계를 재작성한 이미지이며 이전 임시 채팅의 원본 이미지는 아니다.

**실기기에서 검증 완료:** 기존 데몬 0.167.0 연결·Loaded 세션 2개 조회 (`idle` 1, `active` 1). `Stored Today=0`은 미해결.

**소스 포함 통합 ZIP 생성(선택):** 문서를 병합한 후, 이관 패키지에서 ` .\scripts\export_combined_project.ps1 -RepoPath "C:\Users\natha\Downloads\codex-session-probe"`를 실행한다.


---

# 프로젝트 인수인계

<small>원본 파일: `docs/PROJECT_HANDOFF.md`</small>

# 프로젝트 컨텍스트 및 히스토리 — Codex Session Monitor

**업데이트:** 2026-11-11 KST  
**원래 문제:** Codex CLI의 `codex agents` 목록에서 **내가 보고 싶은 세션만 따로 골라 지속 관찰할 수 없는 것**  
**개발 환경:** Windows 11, PowerShell, Visual Studio Community 2026 (MSVC + Windows SDK), Rust stable MSVC  
**코드 자산:** 기존 `codex-session-probe` 프로토타입; 원본 ZIP은 별도 Library 링크 (README 참조).

## A. 한 줄 목표

> 현재 실행 중인 Codex App Server 데몬을 읽기 전용으로 조회하여, 세션을 기간 필터로 찾아 체크한 뒤 **선택한 세션의 상태만** Rust TUI에 모아 표시한다. 선택 정보만 별도 JSON에 저장하고 Codex 내부 파일은 바꾸지 않는다.

## B. 결정 사항 (확정)

1. **Rust TUI 우선**. 초기에는 TypeScript/JavaScript UI를 만들지 않는다. 향후 프런트엔드 확장 가능성은 남겨 둔다.
2. **기존 Codex 로컬 데몬 연결**. Windows 사용자 데몬의 로컬 제어 소켓/웹소켓을 사용한다. 데몬 DB를 직접 읽는 앱이 아니다.
3. **세션 시작일 필터**: `오늘 / 최근 7일 / 최근 1개월 / 전체`. 시간대는 `Asia/Seoul`. 현재 열린 세션뿐 아니라 선택 후보의 저장 세션 범위는 구현·검증 후 확정한다.
4. **직접 세션 선택**: `Space` 토글. 날짜 필터 전환 시 선택은 유지한다. 모니터 화면에는 선택한 것만 표시한다.
5. **사용자 소유 JSON**: 선택된 Thread ID, 별칭, 날짜 필터만 저장한다. Codex 설정이나 DB에 선택을 기록하지 않는다.
6. **상태 표시**: `codex agents`의 `Status` 문구를 0.167.0 공식 소스 매핑으로 표기한다. 승인/입력 대기는 별도 보조 표시 가능.
7. **기존 Codex 작업 비침해**: 세션을 start/resume/interrupt/close하지 않는다. 종료 시 뷰어만 종료.
8. **데몬과 로컬 내부 상태에 대한 쓰기 금지**: 변경 API 호출 금지; Codex DB/설정/메모리/rollout 직접 수정 금지.

## C. 논의와 검증 경과

| 시점 | 내용 | 상태 |
|---|---|---|
| 초기 구상 | Rust 백엔드 + TS/JS UI 가능성 | **변경됨**: 1차는 Rust TUI |
| 문제 정의 | `codex agents`에서 원하는 세션만 표시할 수 없음 | 확정 |
| UI 흐름 | 세션 검색·기간 필터 → 직접 선택 → 선택 JSON 저장 → 선택 대상만 상태 모니터링 | 설계 확정 / 구현 미완 |
| 자료 수집 방식 | 파일 스캔보다 **기존 로컬 데몬 연결**을 우선 | 확정 |
| 프로토타입 | Rust CLI `info`, `list` 등을 수행하는 ZIP 배포 | 기존 파일 존재, 소스 현 작업환경 재검증 못함 |
| Windows 실행 | 처음엔 Smart App Control 차단; 이후 실행 성공 | 실기기 확인. 차단/허용 원인은 완전히 규명되지 않음 |
| `info` 실행 | 데몬 `0.167.0`, Windows local socket 연결 | **실기기 통과** |
| `list --range today` | `scope=Stored`에서 0건 | **실기기 관측**. 원인 미해결 |
| `list --scope loaded` | 세션 2건 (`idle` 1, `active` 1) | **실기기 통과** |
| 상태의 정확한 의미 | 0.167.0 공식 `agents_overview_view.rs` 코드에서 화면 Status 확인 | 소스 근거 확인 |

### 실기기 출력의 주요 증거

- 데몬 Endpoint: `unix://C:\Users\natha\.codex\app-server-control\app-server-control.sock`
- Daemon version: `0.167.0`
- `loaded` 1: `2026-11-11T10:04:32`, `idle`, 제목 없음
- `loaded` 2: `2026-11-11T10:02:24`, `active`, `repro-service 빌드·SEP 테스트`
- 반대로 `stored --range today`는 0건. **오늘 시작한 세션이 없다는 뜻이 아님**. `loaded`에 같은 날 생성 기록이 있음.

### 기존에 관측한 ID (테스트 데이터 / 고정값 사용 금지)

- `01a1c821-a692-77c0-8ca2-a9863d3b0097`
- `01a1c820-a3ed-7eb2-bdea-8c4af2bd4a42`

이 ID는 실제 응답이 전달되었다는 로그일 뿐, 코드·테스트에 상수로 넣어선 안 된다.

## D. 핵심 개념 구분

- **CLI 프로세스/터미널 창**: 운영체제 수준의 실행 프로세스. **스레드 ID와 1:1 대응한다고 가정 금지**.
- **Thread**: 대화/작업의 식별 대상. 선택 JSON의 기본 키는 `thread.id`.
- **Session tree root**: 서버의 `sessionId`가 스레드 ID와 다를 수 있으므로 구분.
- **Loaded**: 데몬이 메모리에 로드한 스레드, **지금 일하는 CLI 창 수가 아님**.
- **Stored**: 저장 이력 조회 집합. source/filter 및 서버 DB 경로에 의해 `Loaded`와 다른 결과 가능.
- **Ready / Working**: 원시 `idle` / `active`를 UI로 표현한 것. `Idle`은 CLI 프로세스 종료를 뜻하지 않는다.

## E. 전체 플로우

1. Rust TUI 실행 → 사용자 소유 선택 JSON 읽기(없으면 기본값).
2. 기존 Codex 데몬 로컬 소켓 연결 → `initialize` 핸드셰이크.
3. 우선 `thread/loaded/list`로 현재 로드된 ID 확인 → `thread/read {includeTurns:false}`로 메타데이터 및 상태 읽기. 선택 후보를 구성.
4. 저장 세션 검색(`thread/list`)은 `stored 0` 원인을 해결하고 부작용을 검토한 뒤 확장.
5. 사용자가 `오늘/7일/1개월/전체` 필터로 찾고 `Space` 체크.
6. 선택 변경 시 선택한 ID만 뷰어 JSON으로 저장. 필터 변경은 체크 결과를 지우지 않음.
7. 모니터 화면에서 **체크된 ID만 표시**. 상태는 새 데이터/이벤트가 있을 때 갱신.
8. TUI 종료 시 Codex 데몬·다른 CLI 작업에 영향을 주지 않음.

## F. 우선순위

**P0: 현재 프로토타입 보존 및 API 검증** → **P1: Status 매핑 + loaded 화면** → **P2: 세션 체크/JSON 저장** → **P3: 날짜 필터/Stored 이슈 수정** → **P4: 실시간 갱신/장애 처리**.

## G. 미해결 질문

1. `Stored Today=0`인데 `Loaded=2`인 이유: 원래 프로토타입의 출처/source 필터, DB-only 옵션, 페이지네이션, 세션 영속화 시점, API 조건부터 순서대로 조사. **Codex DB 수정으로 고치지 않는다.**
2. `codex agents`에서 보여주는 상세 활동/최근 메시지를 어느 수준까지 표시할 것인가. 첫 릴리즈는 Status만 필수.
3. 로드되지 않은 선택 세션을 어떻게 표시할지: `Inactive/조회 불가` 분리; 자동 선택 해제 금지.
4. `thread/status/changed` 같은 알림을 직접 구독할지, 메타데이터 폴링으로 충분한지. 성능과 읽기 전용 제약을 모두 확인.
5. 개발 PC의 스마트 앱 컨트롤은 현재 보호 정책 시행 상태로 확인됨. **코드 서명/배포는 별도 과제**, 보안 기능을 해제하는 스크립트 금지.

## H. 완료 기준

- 선택한 세션 2개가 있는 경우, 모니터 화면에서 **딱 2개만** 표시한다.
- 새 세션을 데몬이 발견해도 **자동으로 모니터 대상에 추가하지 않는다**.
- `Today → 7d → 1mo → All` 필터를 바꿔도 선택한 세션이 보존된다.
- 종료 후 실행하면 선택한 Thread ID/별칭/필터가 복원된다.
- `Working/Ready/Needs input/Error/Inactive`가 0.167.0 공식 로직과 일치한다.
- 동시 CLI 작업에 영향을 주지 않고 Codex 내부 파일을 직접 수정하지 않는다.
- API 오류, 소켓 연결 실패, 빈 저장 세션 목록에서 안전하게 동작한다.

**주의:** 이 문서는 정확한 원본 코드를 재인용한 것이 아니라, 사용자와 대화로 확정한 사실을 이관하기 위해 정리한 것이다. 원본 코드는 기존 ZIP/로컬 디렉터리에서 확인할 것.


---

# 요구사항

<small>원본 파일: `docs/REQUIREMENTS.md`</small>

# 요구사항 명세 — Codex Session Monitor

## 1. 범위

**목표**: 기존 Codex 데몬으로부터 대화 세션/상태를 읽어 와, 사용자가 선택한 세션만 Rust TUI에 표시하는 **관측 전용** 프로그램.

**포함**: 데몬 상태 확인, 로드된 세션 목록, 날짜 필터, 세션 선택, 선택 JSON 저장/복구, `codex agents` Status 표시, 선택된 대상 상태 갱신, 오류/연결 해제 표시.

**제외**: Codex CLI를 대체하는 채팅 입력기, 새 세션 생성, 메시지 전송, 승인 처리, 권한 변경, 세션 resume/interrupt/delete/archive, DB 또는 Codex 설정 직접 수정, TypeScript/JavaScript UI(후속 가능).

## 2. 기능 요구사항

| ID | 우선순위 | 요구사항 | 검증 |
|---|---|---|---|
| FR-01 | P0 | 존재하는 로컬 Codex App Server에 연결하고 `info`를 조회 | 실제 Windows 0.167.0 통과 |
| FR-02 | P0 | `thread/loaded/list` + 개별 `thread/read`로 목록 메타데이터 조회 | 실제 2개 통과 |
| FR-03 | P0 | `Status`를 공식 UI 규칙으로 매핑 | 규칙 확인, 구현/실기기 미검증 |
| FR-04 | P1 | `Space`로 세션 선택 및 선택 해제 | 미구현 |
| FR-05 | P1 | 선택 대상만 모니터 화면에 보이고 필터와 선택은 독립적 | 미구현 |
| FR-06 | P1 | 뷰어 전용 JSON에 선택 ID, 라벨, 마지막 날짜 필터 저장 | 미구현 |
| FR-07 | P1 | 종료 후 재실행 시 선택 복원, 누락된 세션 선택도 유지 | 미구현 |
| FR-08 | P2 | 시작일 기준 `오늘/최근7일/최근1개월/전체` 필터 | 조회 CLI 일부 존재, TUI 미구현 |
| FR-09 | P2 | Stored 조회가 빈 결과인 경우 원인을 진단하고 안전하게 처리 | 관측됨, 원인 미해결 |
| FR-10 | P3 | 선택한 세션의 상태 주기적 갱신/알림 반영 | 미검증 |
| FR-11 | P3 | 연결 실패, 재접속, 데이터 누락, 상태 확인 불가 시 명시적 메시지 | 미구현 |
| FR-12 | P3 | 세션 검색 및 프로젝트/작업 폴더 확인 | 후속 |

## 3. 필터 의미

- `Today`: **PC 로컬 시간대 Asia/Seoul**의 오늘 00:00부터 지금까지 최초로 생성된 세션.
- `7d`: 오늘을 포함한 최근 일곱 **달력 날짜**. 예: 11월 11일 → 11월 5일 00:00부터.
- `1mo`: 오늘 날짜로부터 한 달 전 같은 날짜 00:00부터(달의 길이 차이는 달력 규칙으로 처리).
- `All`: 시작일 제한 없음.
- 기준 필드: `thread.createdAt`. `updatedAt`·재개 시각으로 바꾸지 않는다.
- 필터로 목록에서 사라진 세션도 **선택된 상태를 잃지 않는다**.

## 4. 선택 JSON — 스키마 초안

```json
{
  "schema_version": 1,
  "timezone": "Asia/Seoul",
  "list_filter": "7d",
  "selected_threads": [
    {
      "thread_id": "01a1c820-a3ed-7eb2-bdea-8c4af2bd4a42",
      "label": "repro-service 빌드·SEP 테스트"
    }
  ]
}
```

이 값은 **설명용 예시**이며 코드에 고정하지 않는다. 선택 저장 시 임시 파일 + 원자적 교체를 검토하고 실패 시 화면에 저장 실패를 표시한다. 상대적으로 민감한 사용자의 프로젝트명/경로를 포함할 수 있으므로 파일 접근 권한을 현재 사용자로 제한한다.

## 5. UI 흐름

```text
[앱 시작] -> [데몬 연결/목록 수집] -> [선택 화면]
                                  기간: 오늘 | 7일 | 1개월 | 전체
                                  Space: 선택/해제
                                  Enter: 모니터로 이동
                                               |
                                               v
                                  [선택 세션만 모니터]
                                  Status / 최근 활동 / 갱신시각
                                  선택 화면으로 돌아갈 수 있음
```

## 6. 비기능 요구사항

- 기존 Codex 프로세스·세션에 영향이 없어야 한다.
- 조회는 최소 범위, 최소 횟수. 전체 메시지 이력은 초기 로딩 필수 아님.
- 세션 상태가 없거나 오래됐으면 확인 시각을 함께 표시하고 추측하지 않는다.
- Codex 내부 DB·설정·메모리·rollout의 파일 쓰기는 금지한다.
- Windows `x86_64-pc-windows-msvc` 우선, Rust 안정 버전 사용.
- 버전 변화에 대비한 프로토콜 버전 점검 및 실패 메시지 필요.
- Smart App Control 보호 해제/정책 우회 기능 구현 금지.


---

# 데몬 프로토콜과 Status 매핑

<small>원본 파일: `docs/PROTOCOL_AND_STATUS.md`</small>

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


---

# 구현 계획

<small>원본 파일: `docs/IMPLEMENTATION_PLAN.md`</small>

# Codex CLI 구현 계획 — 단계별 완료 기준

## P0 — 기존 프로토타입 보존/검증

**목적**: 이미 동작한 CLI를 깨뜨리지 않고 정식 Rust 프로젝트로 시작.

- `Cargo.toml`, `Cargo.lock`, `src/`, 기존 테스트와 README를 확인한다. 버전·코드 구조를 기록한다.
- Rust/Windows MSVC, 데몬 0.167.0, UDS 연결 방식을 확인한다.
- `cargo fmt --check`, `cargo test`, `cargo build --release --locked`를 시행(오류 원인을 기록).
- `info`, `list --scope loaded`의 기존 성공 동작을 회귀 테스트한다.
- `list --range today`의 Stored=0을 *아직 버그 해결로 간주하지 않는다*.

**완료**: 기존 코드가 로컬에서 정상 컴파일·실행되고 실제 데몬 연결 성공을 재현. 실패하면 변경을 멈추고 원인을 분리한다.

## P1 — 공식 Status 매핑과 관측 CLI 강화

- 별도 프로젝션 모듈을 도입한다. `raw ThreadStatus + is_subagent` → `CodexAgentsStatus`.
- 기본 `active`와 대기 플래그를 구분, 시스템 오류/서브에이전트 예외 포함.
- 상태 원본/화면 라벨/마지막 업데이트 시각 구분.
- 기존 CLI 출력에 화면 Status와 선택적 디버그 플래그 표시.
- 상태 매핑을 단위 테스트: WaitingOnApproval / WaitingOnUserInput / Active / Idle / SystemError root/subagent / NotLoaded.

**완료**: 공식 0.167.0 소스와 Status 표기 일치; 기존 `info`와 loaded 조회 정상.

## P2 — Rust TUI + 선택 목록

- `ratatui` + `crossterm` 우선 검토 (공식 TUI에 사용).
- 키 제안: `↑/↓` 목록 이동, `Space` 선택/해제, `Enter` 모니터, `Esc` 이전, `q` 종료.
- `SelectedThreads`는 `HashSet<ThreadId>` 기반으로 설계. 표시 필터와 독립.
- 뷰어 자체 `selected-threads.json`을 load/save. 잘못된 JSON에서는 읽기 오류를 표시하고 사용자 데이터를 묵살·덮어쓰지 않는다.
- 데몬 연결 실패 시 목록이 없어도 뷰어가 크래시하지 않는다.

**완료**: 사용자가 선택한 2개만 모니터에 표시; 재실행 후 정확히 복원; 새 세션은 자동 선택되지 않음.

## P3 — 날짜 필터 / Stored 조사

- `thread.createdAt`을 `Asia/Seoul` 달력 날짜로 계산.
- `today`, `7d`, `1mo`, `all`의 경계 테스트: 자정, 월말(예: 3/31 → 2/28 또는 2/29), 연말, 시간대 전환.
- 필터 밖 세션을 선택 유지하고 `필터 밖 선택 N개` 표시.
- `Stored Today = 0`의 실제 원인을 **원본 요청 파라미터·서버 응답**으로 조사.
- `useStateDbOnly` 경로의 지원 여부/오류 처리 확인. 안전하지 않은 fallback을 자동 사용하지 않는다.

**완료**: Loaded 및 Stored의 차이가 사용자에게 설명되며, 날짜 필터에 선택이 좌우되지 않음.

## P4 — 상태 모니터링 / 신뢰성

- 일관된 갱신 주기와 서버 과부하 방지 (필요한 세션만 최소 조회).
- 신규 이벤트/상태 동기화 시 재진입·중복 업데이트 방지.
- 실패 시 과거 상태를 현재 상태처럼 표시하지 않는다(`마지막 확인 HH:MM:SS`).
- 소켓 끊김·재연결·종료·CLI 중복 실행을 검증.
- 이벤트 구독 시 세션 수명에 영향이 없는지 측정하고 문서화.

**완료**: 여러 Codex CLI 세션이 동시에 작업하는 환경에서 UI 동작이 안정적이고, 뷰어를 종료해도 Codex 작업은 계속됨.

## 설계에서 제외할 항목

- TypeScript/JavaScript 화면, GUI 트레이, 알림 팝업, 작업 실행 제어, 자동 종료/재시작, 관리자 권한 요구, Smart App Control 끄기 등은 이번 범위 아님.
- 단순 조회를 위해 Codex DB·메모리·설정 파일을 수정하는 작업은 이번 범위 밖.

## Codex 리뷰 종료 조건

각 단계마다 **요구사항 → 코드 변경 → 단위 테스트 → 실제 데몬 회귀 테스트 → 안전성 검증**을 한 번에 정리한다. 기능 추가 없이 재리뷰만 반복하지 말고 미충족 조건이 없으면 단계를 종료한다.


---

# 검증 계획

<small>원본 파일: `docs/TEST_PLAN.md`</small>

# 검증 계획 (Windows / Codex daemon 0.167.0)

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


---

# Codex 작업 지침

<small>원본 파일: `AGENTS.md`</small>

# AGENTS.md — Codex Session Monitor 개발 규칙

## 목적

Windows 11의 실행 중인 Codex App Server 데몬에 **읽기 전용으로 접속**하여 사용자가 선택한 Thread의 상태를 Rust TUI에서 모니터링한다.

## 최우선 제약

1. Codex DB/설정/메모리/rollout 파일 직접 쓰기 금지. 읽기에도 가능한 한 공식 데몬 API를 사용한다.
2. `thread/start`, `thread/resume`, `thread/fork`, `turn/start`, `turn/interrupt`, `thread/delete`, `thread/archive`, `thread/readState/update` 등 상태 변경 API 금지.
3. 기존 데몬이나 다른 Codex CLI 프로세스를 임의로 종료·재시작하지 않는다.
4. 세션 선택/필터는 뷰어 자체 JSON에만 저장하고, 새로운 세션은 자동으로 모니터에 선택하지 않는다.
5. `Loaded`는 실행 중인 터미널 창 목록이 아니다. PID와 Thread ID를 혼동하지 않는다.
6. `Status`는 `docs/PROTOCOL_AND_STATUS.md`의 **0.167.0 공식 매핑**을 우선한다.
7. 시험에서 실제 수신한 데이터와 가설을 구분한다. `Stored 0 vs Loaded 2`는 미해결 상태.
8. 스마트 앱 컨트롤이나 다른 Windows 보호 기능을 끄지 않는다.
9. 사용자 지시 없는 `git commit`, `git push`, 광범위한 리팩터링을 하지 않는다.

## 작업 방식

- 코드 수정 전 `docs/PROJECT_HANDOFF.md`와 `docs/IMPLEMENTATION_PLAN.md`를 읽는다.
- 변경할 때는 먼저 테스트 기준과 보존해야 할 기존 CLI 동작을 확인한다.
- 구현한 메서드의 요청 필드, 응답 필드, 예외 처리, 조회 시 부작용 가능성을 문서화한다.
- 최종 보고에는 실행 명령, 테스트 결과, 미검증 항목을 구분한다.
- 개발 중 생성한 빌드 산출물은 `.gitignore`에 넣되 기존 설정을 무단 파괴하지 않는다.


---

# Codex 첫 프롬프트

<small>원본 파일: `docs/CODEX_PROMPT.md`</small>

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


---

# Rust 상태 매핑 참고 코드

<small>원본 파일: `reference/status_mapping.rs`</small>

```rust
//! Reference-only mapping reconstructed from Codex 0.167.0 `agents_overview_view.rs`.
//! This file is NEW reference code, NOT the original codex-session-probe source.
//! No external Rust crates are required. Integrate with actual protocol types
//! in the existing project instead of duplicating these types in production.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActiveFlag {
    WaitingOnApproval,
    WaitingOnUserInput,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ThreadStatus {
    NotLoaded,
    Idle,
    SystemError,
    Active { active_flags: Vec<ActiveFlag> },
}

/// Returns the exact user-facing `codex agents` Status label.
/// `is_subagent` must be derived from parent_thread_id or SessionSource::SubAgent.
pub fn codex_agents_status(status: &ThreadStatus, is_subagent: bool) -> &'static str {
    match status {
        ThreadStatus::Active { active_flags }
            if active_flags.contains(&ActiveFlag::WaitingOnApproval)
                || active_flags.contains(&ActiveFlag::WaitingOnUserInput) =>
        {
            "Needs input"
        }
        ThreadStatus::Active { .. } => "Working",
        ThreadStatus::Idle => "Ready",
        ThreadStatus::SystemError if !is_subagent => "Error",
        ThreadStatus::SystemError | ThreadStatus::NotLoaded => "Inactive",
    }
}

/// Optional supporting detail; not a replacement for the official Status label.
pub fn waiting_reason(status: &ThreadStatus) -> Option<&'static str> {
    if let ThreadStatus::Active { active_flags } = status {
        if active_flags.contains(&ActiveFlag::WaitingOnApproval) {
            return Some("승인 대기");
        }
        if active_flags.contains(&ActiveFlag::WaitingOnUserInput) {
            return Some("사용자 입력 대기");
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_labels_match_codex_0167() {
        let cases = [
            (ThreadStatus::Idle, false, "Ready"),
            (ThreadStatus::NotLoaded, false, "Inactive"),
            (ThreadStatus::SystemError, false, "Error"),
            (ThreadStatus::SystemError, true, "Inactive"),
            (ThreadStatus::Active { active_flags: vec![] }, false, "Working"),
            (ThreadStatus::Active { active_flags: vec![ActiveFlag::WaitingOnApproval] }, false, "Needs input"),
            (ThreadStatus::Active { active_flags: vec![ActiveFlag::WaitingOnUserInput] }, false, "Needs input"),
        ];
        for (status, is_subagent, expected) in cases {
            assert_eq!(codex_agents_status(&status, is_subagent), expected);
        }
    }

    #[test]
    fn waiting_reason_keeps_input_type() {
        let approval = ThreadStatus::Active {
            active_flags: vec![ActiveFlag::WaitingOnApproval],
        };
        assert_eq!(waiting_reason(&approval), Some("승인 대기"));
    }
}
```

