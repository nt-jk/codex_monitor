# Codex·Claude 통합 관측 — 3가지 설계 후보

작성일/갱신일: 2026-11-16 KST. 상태: **세 후보 저장, 최종 선택 보류·사용자 재검토 대기.** 미구현·실환경 연동 미검증. 구현이나 설치는 다음 작업 지시 때 재개한다.

이 문서는 사용자가 마지막으로 지정한 번호를 따른다. **1안은 Codex·Claude 공통 Rust 브리지, 2안은 Claude 전용 수집기와 Rust TUI 통합, 3안은 JS/TS 전달 코드 공유형**이다. 3안은 앞서 논의한 “1안의 JS/TS 변형”을 정식 후보로 승격한 것이다. 이전 IMPLEMENTATION_PLAN/PROJECT_HANDOFF의 “1안=Rust에서 Claude CLI 직접 호출”은 과거 결정이며, 이후 방식 선택과 범위는 이 문서를 우선한다. CLI 직접 호출은 각 안에서 필요한 경우 별도로 검증할 조회 후보이며 필수 수집 경로가 아니다.

## 1. 목표와 현재 확인 수준

- 현재 Windows 로컬 전용 Rust TUI를 보존하면서 Claude를 함께 표시하고, 다음 단계에서 원격 PC의 Codex·Claude를 관찰한다.
- 상태·최근 활동을 먼저 지원한다. 대화·Context·계정 한도·부모 관계는 제품별 공식 계약과 실측이 있는 항목만 추가한다. 메시지 전송·승인·세션 생성/재개/중단은 제외한다.
- 로컬 CLI 도움말에서 `codex-cli 0.169.0`과 `codex plugin` 명령을 확인했다. Hooks 이벤트 수신이나 플러그인 설치 성공을 확인한 것은 아니다.
- 공식 문서상 Claude Mod는 Claude 내부에서 실행되는 JS/TS 확장이다. 이벤트 관찰과 HTTP 전송 API를 제공하며 터미널 지원은 v2.1.287 이상이다. 설치 버전·실제 가용성은 별도 확인한다.
- 공식 문서상 Codex는 lifecycle Hooks와 plugin-bundled Hooks를 제공한다. command/MCP tool handler 방식이며, Claude Mod와 같은 내부 JS 실행이라고 가정하지 않는다. CLI/플러그인 형식별 실제 지원을 확인한다.
- Claude 설치 경로·실응답·Mod 로드·Hooks 수신·원격 연결·자원 비교는 미검증이다. 셸 PATH에서 실행 파일을 찾지 못한 것을 PC 전체의 미설치 증거로 취급하지 않는다.
- 기존 원격 검토의 Linux 소켓/SSH 정보는 과거 관측이다. 주소·계정·PID·소켓을 코드에 고정하지 않고 연결 시험 때 다시 확인한다.

## 2. 세 후보의 구조와 선택 기준

### 1안 — Codex·Claude 공통 관측 브리지

```text
각 PC
  기존 Codex 데몬 ── 공식 소켓 조회 ──────────┐
  Codex 관측 Hooks ── 작은 Rust 전달기 ───────┤
  Claude 관측 Mod(JS/TS) ── 로컬 HTTP 이벤트 ┤
                                            ↓
                                 공통 Rust Observer Bridge
                                            ↕
                          로컬 연결 / SSH 터널로 보호한 연결
                                            ↕
                                    중앙 Rust TUI
```

- PC마다 사용자 권한의 Rust 브리지 한 개를 실행한다. 초기에는 사용자가 별도 실행하는 프로세스이며 OS 서비스 등록·자동 시작은 하지 않는다.
- Codex는 기존 데몬 조회가 초기 상태와 정규 Status의 기준이다. Hooks는 조회로 부족한 활동을 보완하고, 이벤트를 받으면 필요한 metadata 조회를 합쳐 예약한다. Hook 이벤트 하나를 공식 Status로 단정하지 않는다.
- Codex command Hook은 작은 Rust 전달기를 사용한다. 전달기는 stdin 이벤트에서 필요한 식별자·분류·시각만 추려 브리지에 보내고, 제어 출력 없이 끝낸다. Node 런타임을 추가하지 않는다. MCP Hook은 필수 경로로 삼지 않는다.
- Claude는 관측 Mod가 이벤트/결과를 변경하지 않고 다음 handler로 통과시킨다. Mod는 공식 HTTP API로 같은 PC의 브리지에 이벤트를 보낸다. Mod 자체의 Node API나 직접 WebSocket 지원을 가정하지 않는다.
- 브리지는 loopback HTTP의 이벤트 수신, 현재 메모리 snapshot 조회, SSE 이벤트 스트림을 제공한다. 중앙 TUI는 호스트별 연결을 유지한다. 브리지 포트·소스 ID는 실행 인수로 지정하며 설정 파일을 새로 저장하지 않는다.
- Claude의 초기 snapshot은 Mod가 해당 빌드에서 공식적으로 제공하는 세션 정보 범위로 만든다. 다른 세션 목록을 내부 API로 스캔하지 않는다. 중간에 로드한 Mod가 현재 턴을 복원하지 못하면 NotObserved로 표시하고 다음 관측을 기다린다.
- 모니터 종료는 브리지에 대한 관측 연결만 닫는다. 공유 중인 브리지나 제품 프로세스를 종료하지 않는다. 브리지가 없어도 제품 작업이 계속되도록 전송 시간·큐를 제한하고, 장애 시 이벤트를 버리되 다음 연결에 누락을 알린다.
- 적합: Codex·Claude를 같은 PC별 단위로 묶고 여러 원격 호스트까지 확장하려는 경우. Codex command Hook의 이벤트당 프로세스 비용은 실제 측정하며 필수 이벤트만 등록한다.

### 2안 — Claude 전용 수집기를 실행하고 Rust TUI에 통합

```text
Claude 관측 Mod ── 로컬 HTTP 이벤트 ── Claude Collector(TS → JS / Node.js)
                                                ↕ stdin/stdout JSONL
                                       기존 Rust TUI의 Claude Adapter
                                                +
                                       기존 로컬 Codex 소켓 조회
```

- 여기서 수집기는 Claude 전용 별도 프로세스다. TS로 개발하고 배포 시 JS로 빌드한다. 수집기 하나를 계속 실행하며 조회마다 Node를 다시 띄우지 않는다.
- 기본 실행 책임은 Rust 모니터가 가진다. 검증한 절대 경로의 `node.exe`와 `collector.js`를 `std::process::Command`로 실행하고 stdio를 연결한다. 개발용으로 수집기 단독 실행도 제공한다. 설치된 Node 또는 함께 배포한 런타임이 필요하다.
- collector는 Mod HTTP 이벤트 수신과 Claude 전용 상태 보관을 담당한다. Rust는 stdout JSONL을 받아 공통 모델로 변환한다. stdin은 hello/snapshot/shutdown 같은 관측 제어 요청, stderr는 본문 없는 진단 전용이다. Node 전용 process.send IPC를 Rust에 구현하지 않는다.
- 공식 SDK의 listSessions/getSessionMessages는 저장 이력 조회다. 실시간 상태 수집을 대신하지 않으며 초기 버전의 필수 의존성으로 넣지 않는다. 후속 이력 기능으로 추가할 때 읽는 범위와 부작용을 별도 검증한다.
- `claude agents --json --all`은 무시작·파일 부작용·버전 조건을 통과한 경우에만 명시적 옵션으로 snapshot 보완에 사용한다. Mod 실패 시 CLI를 자동 실행하는 fallback은 만들지 않는다.
- Codex는 현재 로컬 조회를 그대로 유지한다. 이 안 자체로 원격 Codex가 지원되지는 않는다. 원격 Codex에는 별도의 Rust 호스트 Adapter/브리지 또는 검증된 SSH 소켓 전달이 필요하다.
- 원격 Claude 후속 단계는 이미 배포된 collector를 SSH로 실행하고 같은 stdio 규약을 사용하는 방식이다. 요청마다 SSH를 새로 연결하지 않는다. 수집기 종료·reader 취소·SSH 단절을 검증하며 제품 수명과 분리한다.
- Rust는 자신이 만든 collector만 명시적으로 종료·수거한다. 부모가 비정상 종료하면 collector는 stdin EOF로 정리한다. 이 동작과 재연결 누락 처리는 Windows/Linux에서 모의 검증한다.
- 적합: Claude 수집 코드를 JS/TS 패키지로 독립 개발하고 Rust 수정 범위를 줄이려는 경우. Node 런타임·배포물·자식 수명 관리가 추가된다.

### 3안 — JS/TS 전달 코드 공유형

```text
Codex Hook → Node.js 전달기(JS/TS) ──┐
                                    ├→ 공통 Rust Observer Bridge → Rust TUI
Claude 내부 Mod(JS/TS) ──────────────┘
                                           ↕
                                 로컬 연결 / 원격 SSH 터널
```

- 1안의 호스트별 Rust 브리지를 유지하되 Codex Hook 전달기를 Rust 대신 JS/TS로 작성한다. 2안처럼 Claude 전용 Node 수집기를 상주시키는 안과 구분한다.
- 공통 TS 코어는 이벤트 자료형·검증·식별자/시각 변환·정규화 규칙을 공유한다. Claude와 Codex의 플러그인 manifest·등록·빌드 진입점은 제품별로 분리한다. 같은 설치 파일을 그대로 양쪽에 로드한다고 가정하지 않는다.
- Claude Mod는 Claude 내부 실행과 공식 HTTP API를 사용한다. Codex command Hook은 Node.js 전달기를 실행하고 Node HTTP API로 브리지에 보낸다. 전송 함수는 제품별 Adapter로 주입하며 공통 코어에 Node 전용 API를 넣지 않는다.
- TS는 배포 전에 각 실행 환경에 맞는 JS로 빌드한다. Codex 호스트에는 검증된 Node 런타임이 필요하고, Claude Mod에는 별도 Node 프로세스가 필요하지 않다.
- Codex의 초기 상태·공식 Status는 기존 데몬 조회를 유지한다. JS 전달기는 이벤트만 보완하며 메타데이터 전체를 Hook만으로 복원하지 않는다. Claude 초기 coverage와 미관측 처리는 1안과 같다.
- Codex Hook마다 Node를 실행하는 비용, burst 때 프로세스 수, 전송 시간·출력 상한을 측정한다. 비용을 숨기려고 무단 상주 데몬·저장 큐·CLI fallback을 추가하지 않는다. 구조 변경이 필요하면 별도 설계로 재검토한다.
- 원격은 1안과 같은 PC별 Rust 브리지/SSH 경로를 사용한다. 제품별 관측·설치·인증과 원격 실측을 각각 통과해야 하며 로컬 성공이 원격 지원 완료는 아니다.
- 적합: Codex·Claude 관측 코드의 JS/TS 공유와 제품별 이벤트 확장 속도를 우선하는 경우. 추가 Node 의존성과 이벤트당 실행 비용이 비교 대상이다.

### 후보 비교와 검토 상태

| 기준 | 1안 | 2안 | 3안 |
|---|---|---|---|
| 수집 단위 | 호스트별 Codex+Claude | Claude 전용 프로세스 | 호스트별 Codex+Claude |
| Codex 이벤트 전달기 | Rust | 현재 로컬 API 유지 | JS/TS → Node.js |
| Claude 연결 | 내부 JS/TS Mod → Rust 브리지 | Mod → Node 수집기 → Rust TUI | 내부 JS/TS Mod → Rust 브리지 |
| 별도 JS 런타임 | 불필요 | Node.js 필요 | Codex 전달기에 Node.js 필요 |
| 원격 Codex 확장 | 공통 브리지 경로 | 별도 경로 추가 필요 | 공통 브리지 경로 |
| 수집기 공유 | 여러 TUI가 호스트 브리지 공유 | 초기에는 TUI 소유 collector 1개 | 여러 TUI가 호스트 브리지 공유 |
| 코드 공유의 중심 | Rust 브리지/공통 모델 | Claude 수집기의 TS 코드 | TS 이벤트 코어+Rust 브리지 |
| 주된 추가 비용 | 브리지·연결·Rust Hook 전달기 | Node·상주 수집기·연결·제품 조회 | 브리지·연결·이벤트당 Node 전달기 |
| 검토 관점 | 자원·원격 통합 | Claude 분리 개발 | JS/TS 코드 공유 |

**세 후보를 동등한 검토 대상으로 보존하고 최종안은 정하지 않는다.** 이전의 “1안을 장기 목표로 둔다”는 문구는 이번 사용자 지시로 해제한다. 자원 우열은 같은 이벤트 수·세션 수·호스트 수에서 측정한 뒤 판단한다. 세 안을 동시에 구현하거나 장애 시 암묵적으로 전환하지 않는다. 사용자의 업무 후 재검토를 기다리며 현재는 문서 저장·커밋·푸시까지만 수행한다.

## 3. 공통 계약과 보존 경계

- SessionKey는 `(host_id, provider, source_id, id_kind, native_id)`로 한다. host_id/source_id는 실행 인수로 지정한 논리 ID이며 PID·IP·제목·cwd로 세션을 병합하지 않는다. 같은 소스에서 실제 응답이 함께 제공한 alias만 사용한다.
- 공통 wire 메시지는 버전이 있는 hello/snapshot/event/heartbeat/error다. request ID, host/source, 관측 epoch·sequence, 관측 시각, complete/partial 및 capability를 전달한다. 1안/3안은 HTTP+SSE, 2안은 JSONL로 운반하되 자료의 의미는 동일하게 유지한다.
- Snapshot에는 원시 상태, 확인된 정규 상태, 복수 대기 이유, 정보별 freshness/지원 여부를 둔다. 수신하지 못한 정보를 0 또는 Ready로 채우지 않는다. 턴 완료·승인 요청 이벤트가 현재 전체 상태를 확정한다고 가정하지 않는다.
- 첫 연결에 snapshot을 보내고 이후 변경을 전달한다. 재접속은 새 epoch/snapshot으로 동기화한다. 중복·역순·이전 세대 결과를 무시한다. sequence 누락 또는 큐 초과는 resync가 필요함을 알리고 복구되지 않은 항목을 Stale/NotObserved로 둔다.
- heartbeat는 관측 연결의 생존만 증명한다. 제품 상태나 마지막 성공 시각까지 갱신하지 않는다. 연결 단절은 작업 Error/종료와 구분한다. 선택한 항목은 누락돼도 자동 해제하지 않는다.
- 선택·별칭·순서·필터·캐시·재전송 큐는 메모리 전용이다. data/임시/스풀/복원 파일을 만들지 않는다. 재시작 뒤 과거 이벤트 복구를 약속하지 않는다.
- 기본 파일 로그 off와 명시적 --debug-logs일 때만 EXE 옆 logs/ 허용을 보존한다. collector도 기본 파일 로그가 없고 Rust가 선별한 진단만 기록한다. 본문·전체 tool 인수/출력·credential·환경변수를 이벤트/로그에 싣지 않는다.
- 외부 문자열의 제어 문자·길이를 제한한다. 큐·메시지·snapshot 크기 및 전체 요청 deadline은 구현 때 유한 상수로 제한하고 초과를 오류/partial로 표시한다. 무제한 read/join 또는 reader 누적을 허용하지 않는다.
- 기존 info/list/tui/인수 없는 실행, socket/lang/debug-logs, Codex list JSON, 공식 0.167.0 Status, KST 날짜, 그룹·트리·질문 답변 반영·대화·Context를 보존한다. 공통화해도 Codex DTO 직렬화는 바꾸지 않는다.
- 한·영 단축키 입력과 모든 안내의 영어 키 표시를 유지한다. 호스트·제품 선택은 후보 표시 필터이며 disabled 제품을 시작하거나 발견한 세션을 자동 선택하지 않는다.
- 관측 trait/wire에는 send_message/approve/resume/interrupt/delete 등을 넣지 않는다. 모니터·설치기가 Codex DB/설정/메모리/rollout을 직접 쓰지 않는다. 기존 rollout 읽기 예외를 Claude 파일 파싱으로 확대하지 않는다.

## 4. 로컬 설치와 원격 연결

- Claude Mod는 PC별 User scope를 기본 배포 대상으로 한다. repo마다 설정을 넣지 않고, PC 간 계정 자동 동기화에 의존하지 않는다. 기존 세션의 로드/재로드는 사용자가 공식 기능으로 수행하며 모니터가 강제 재시작하지 않는다.
- Codex 플러그인/Hook의 사용자 범위·패키지 형식·CLI 지원을 먼저 검증한다. 설치·신뢰는 공식 기능으로 처리하고 모니터가 config.toml 또는 trusted hash를 직접 조작하지 않는다. trust 우회 옵션을 사용하지 않는다.
- Mod/Hook 등록에는 제품 설정 변경이 수반된다. 이전 “Hooks 설치·제품 설정 변경 제외” 설계와 달라진 범위다. 이번 작업에서는 설치하지 않는다. 모니터의 자동 설치/설정 쓰기는 여전히 금지한다.
- 브리지 ingress는 127.0.0.1에만 바인딩하고 같은 사용자가 제공한 인증 정보를 검증한다. 토큰은 런타임 환경 등 명시적 입력으로 전달하고 URL·로그·계획 예시에 실값을 남기지 않는다. 포트 충돌 시 다른 주소/외부 인터페이스로 우회하지 않는다.
- 원격은 사전에 설정한 SSH 인증·host key 검증을 사용한 터널을 기본으로 한다. 공개된 무인증 HTTP/WebSocket 포트를 만들거나 Codex 데몬의 listen 설정을 바꾸지 않는다.
- 모니터가 생성한 터널/collector만 정리한다. 기존 SSH·브리지·Codex/Claude 프로세스는 종료하지 않는다. SSH 자체의 부수 파일 동작도 기존 설정과 함께 감사하며 불필요한 ControlPath·세션 저장 파일을 만들지 않는다.
- 로컬 Mod 접속 성공과 원격 접속 성공은 별도 완료 조건이다. Windows→Linux부터 확인하고 Windows 원격은 소켓·프로세스·pipe 동작을 별도 검증한다.

## 5. 구현 순서와 단계별 완료 기준

| 단계 | 작업 | 완료/중단 기준 |
|---|---|---|
| S0 계약 실측 | 후보 선택 후 필요한 런타임·빌드·버전·도움말·공식 schema, Mod 관찰/HTTP·Codex Hooks/소켓·설치 범위, snapshot coverage·부작용 확인 | 각 경로를 가능/부분/불가로 기록. 지원하지 않는 경로를 내부 파일/소켓 조작으로 대체하지 않음. CLI 안전성만을 공통화 진입 조건으로 삼지 않고 선택안의 실제 관측 경로를 검증 |
| S1 공통 모델 | host/source 복합 키, Snapshot/Event/Observation/Capability와 얇은 Adapter, Codex 기존 worker 경계 분리 | Codex-only 회귀 통과. 외부 프로세스·원격·플러그인 설치와 섞지 않음 |
| S2 최소 수직 구현 | 선택한 한 안으로 Claude 이벤트 1종 → 브리지/collector → Rust 테스트 화면 연결 | 작업/이벤트 변경 없이 수신, 장애 때 제품 작업 유지, 한 세션 ID 대조. 실제 수신과 합성 fixture 구분 |
| S3 로컬 TUI | Codex+Claude 후보/선택/활동, host/product 표시, snapshot+stream·재연결·지원 안내 | 두 제품 같은 ID 충돌 없음. 임의 선택만 표시, Codex 조회·키 입력이 Claude 지연에 영향받지 않음 |
| S4 원격 | 1안/3안은 원격 브리지, 2안은 원격 Claude collector와 별도 Codex 경로 검증 | 실제 원격 PC의 기존 Codex 세션 조회와 Claude 이벤트 수신을 각각 확인. SSH·스트림 단절/복구 및 Windows/Linux 차이를 구분 |
| S5 자원·종료 | 동일 조건에서 비교 측정, 문서/계약/회귀 결과 반영 | 아래 테스트 충족, 알려진 미검증 명시. 과거 10분 결과를 새 구조의 성능 증거로 쓰지 않음 |

기존 미커밋 선행 정리(누락 선택 해제·폴링 예약)는 별도 변경이다. 이 설계 문서 커밋에 구현을 섞지 않는다. AP/P5~P8 과거 기록은 보존하되 현재 방식 선택은 이 문서를 따른다.

## 6. 검증 계획

- 기본: cargo fmt --check, cargo test --locked, cargo clippy --locked --all-targets -- -D warnings, git diff --check. CLI 출력·allowlist·저장/로그 정책·한영 입력·대화/질문 회귀를 유지한다. 2안은 JS 수집기의 프로토콜/수명, 3안은 공통 TS 코어와 양쪽 제품 Adapter·Node 전달기 종료/시간 제한 테스트를 추가한다.
- 관측: 합성 fixture에서 시작/완료/승인·질문/중단/도구 실패, 이벤트 중복·역순·누락, epoch 변경, partial snapshot, 미지원 필드, 동일 ID의 다른 제품/호스트를 검증한다. 승인 이벤트만으로 현재 승인 대기 상태를 계속 유지하지 않는다.
- 장애: 브리지 부재·느림·잘못된 토큰·포트 충돌·과대 JSON·잘못된 JSON·stdio EOF·reader pipe 유지·SSH 단절·자식 비정상 종료를 모의 시험한다. 전송 실패가 제품 실행/응답/승인 결정을 바꾸지 않아야 한다.
- 초기 상태: 이미 실행 중인 세션에 Mod/Hook을 로드한 경우와 처음부터 로드된 경우를 구분한다. 누락된 과거 이벤트와 미등록 세션을 전체 목록처럼 표시하지 않는다. 미확인 시각은 현재 시각으로 대체하지 않는다.
- 자원: 같은 2개 호스트·총 10개 세션의 합성 workload, 같은 갱신 주기와 이벤트량에서 세 안의 idle/burst/단절/복구를 비교한다. 1안과 3안은 같은 Codex 이벤트 집합으로 Rust/Node 전달기 실행 비용을 비교한다. RSS/private memory·CPU·핸들/FD·스레드/프로세스·네트워크량·화면 반영 p50/p95·큐 최대치를 15분 이상 측정한다. 하나/여러 TUI 조건을 분리한다. 수치 목표는 기준선 측정 후 정하고 더 가볍다고 선결론 내리지 않는다.
- 실환경: 기존 사용자 작업을 시작·중단·재시작해 조건을 만들지 않는다. 허용된 세션에서 실제 수신과 화면을 확인하고, 종료 후 원래 작업이 유지되는지 및 모니터·수집기의 파일 부작용을 감사한다.
- 보고: 문서 확인 / 모의 시험 / 실제 로컬 수신 / 실제 원격 수신 / 제품 작업 유지 / 파일 감사 / 미검증을 구분한다. Stored 0 vs Loaded 2는 별도 미해결 관측으로 유지한다.

## 7. 공식 근거

- [Claude Mods overview](https://code.claude.com/docs/en/plugins/mods/overview): 실행 위치·지원 버전·설치/로드.
- [Claude Mod events](https://code.claude.com/docs/en/plugins/mods/events): 원본 이벤트/결과를 통과시키는 관찰 패턴.
- [Claude Mod API](https://code.claude.com/docs/en/plugins/mods/api): HTTP 전송, 일반 Node API와의 차이.
- [Claude plugin 설치 범위](https://code.claude.com/docs/en/discover-plugins#choose-an-install-scope): PC별 사용자/프로젝트/로컬 범위.
- [Codex Hooks](https://learn.chatgpt.com/docs/hooks): 지원 이벤트·command/MCP handler·신뢰 검토·plugin-bundled Hooks. 실제 CLI 빌드와 패키지 형식 호환성은 S0 대상.
- [Codex App Server](https://learn.chatgpt.com/docs/app-server): 기존 공식 조회 프로토콜.
- [OpenSSH](https://man.openbsd.org/ssh.1): 암호화 통신과 TCP/Unix 소켓 전달. 실제 Windows→원격 조합은 미검증.

이번 문서 저장·커밋·푸시는 실행 코드, 제품 설치/설정, 원격 장비 또는 데몬 상태를 변경하지 않는다.
