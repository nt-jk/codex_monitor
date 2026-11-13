# 프로젝트 컨텍스트 및 히스토리 — Codex Session Monitor

**현재 코드 상태:** 인계 명세를 바탕으로 v0.2.0 Rust CLI/TUI를 새로 구현했다. 실제 데몬 0.167.1에서 `info`, Loaded 2개, Stored Today 10개 조회를 확인했다. 기존 프로토타입의 복원이나 과거 Stored=0 원인 해결을 의미하지 않는다. 구현·검증·미검증 항목은 [CURRENT_IMPLEMENTATION.md](CURRENT_IMPLEMENTATION.md)를 먼저 확인한다. 아래 내용은 기존 설계·관측 이력이다.

**업데이트:** 2026-11-11 KST  
**원래 문제:** Codex CLI의 `codex agents` 목록에서 **내가 보고 싶은 세션만 따로 골라 지속 관찰할 수 없는 것**  
**개발 환경:** Windows 11, PowerShell, Visual Studio Community 2026 (MSVC + Windows SDK), Rust stable MSVC  
**코드 자산:** 기존 `codex-session-probe` 프로토타입; 원본 ZIP은 별도 Library 링크 (README 참조).

## 2026-11-13 후속 계획

사용자는 여러 CLI(예: 10개)의 상태를 한곳에서 관찰하다가 Ready/Needs input 세션에 지시·답변·승인 결정을 전달하고 목록으로 돌아오는 통합 모니터를 요청했다. 전체 세션 대화 조회, 상태별 개입, 동시 입력·종료 영향과 검증 기준을 [IMPLEMENTATION_PLAN.md의 P5~P8](IMPLEMENTATION_PLAN.md#확장-목표--여러-세션을-관찰하고-필요한-세션에만-개입)에 상세 저장했다. 현재는 계획이며 제어 기능 구현·쓰기 API 시험·AGENTS.md 정책 변경은 하지 않았다. 아래 읽기 전용 목표는 초기 설계 이력으로 보존한다.

## 2026-11-13 Claude Adapter 명세 검토·통합

Claude Code를 같은 Rust TUI에서 관찰하는 전달 명세를 현재 `98c547d` (`v0.2`) 기준으로 검토해 [구현 계획](IMPLEMENTATION_PLAN.md#claude-code-관측-adapter-확장--검토-통합-2026-11-13), [조회 계약](PROTOCOL_AND_STATUS.md#claude-code-관측-계약--설계-2026-11-13), [검증 계획](TEST_PLAN.md#claude-adapter-회귀-계획--미구현-2026-11-13)에 통합했다. 단독 명세는 중복 관리하지 않는다.

현재는 문서 검토만 완료했으며 Adapter 구현·Claude 명령 실행·실환경 검증·AGENTS.md 변경은 하지 않았다. 다음에 착수를 요청받으면 AP0의 관측 가능성부터 확인한다. 안전한 무시작 조회를 확인하지 못하면 AP1 이후 구현은 보류하고 기존 Codex-only를 유지한다. 최근 질문 답변 반영과 대화 닫기 동작도 보존 대상으로 포함했다. P6~P8 제어 기능이나 보류된 원격 접속 작업의 재개를 뜻하지 않는다.

## A. 한 줄 목표

> 현재 실행 중인 Codex App Server 데몬을 읽기 전용으로 조회하여, 세션을 기간 필터로 찾아 체크한 뒤 **선택한 세션의 상태만** Rust TUI에 모아 표시한다. 선택 정보만 별도 JSON에 저장하고 Codex 내부 파일은 바꾸지 않는다.

## B. 결정 사항 (확정)

**2026-11-12 저장 정책 변경:** 뷰어의 모든 저장 파일은 실행 파일 폴더 아래에만 둔다. 선택 ID/별칭/필터와 원자적 저장 임시 파일은 `data/`, 로그는 `logs/`를 사용한다. AppData·시스템 임시 폴더로 저장하지 않으며 기존 AppData 데이터의 자동 접근/이관/삭제 및 저장 폴더 권한 변경을 하지 않는다.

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
