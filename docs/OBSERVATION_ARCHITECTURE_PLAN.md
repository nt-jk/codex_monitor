# Codex·Claude 통합 관측 — 3가지 설계 후보

작성일/갱신일: 2026-11-16 KST. 허점 검토 반영: **rev.2**. 상태: **세 후보 저장, 최종 선택 보류·사용자 재검토 대기.** 미구현·실환경 연동 미검증. 이번 작업은 설계 검토·문서 갱신이다. 후속 사용자 지시에 따라 문서만 커밋·푸시하며 구현·설치·원격 접속은 수행하지 않는다.

이 문서는 사용자가 마지막으로 지정한 번호를 따른다. **1안은 Codex·Claude 공통 Rust 브리지, 2안은 Claude 전용 수집기와 Rust TUI 통합, 3안은 JS/TS 전달 코드 공유형**이다. 3안은 앞서 논의한 “1안의 JS/TS 변형”을 정식 후보로 승격한 것이다. 이전 IMPLEMENTATION_PLAN/PROJECT_HANDOFF의 “1안=Rust에서 Claude CLI 직접 호출”은 과거 결정이며, 이후 방식 선택과 범위는 이 문서를 우선한다. CLI 직접 호출은 각 안에서 필요한 경우 별도로 검증할 조회 후보이며 필수 수집 경로가 아니다.

## 1. 목표와 현재 확인 수준

- 현재 Windows 로컬 전용 Rust TUI를 보존하면서 Claude를 함께 표시하고, 다음 단계에서 원격 PC의 Codex·Claude를 관찰한다.
- 상태·최근 활동을 먼저 지원한다. 대화·Context·계정 한도·부모 관계는 제품별 공식 계약과 실측이 있는 항목만 추가한다. 메시지 전송·승인·세션 생성/재개/중단은 제외한다.
- 로컬 CLI 도움말에서 `codex-cli 0.169.0`과 `codex plugin` 명령을 확인했다. Hooks 이벤트 수신이나 플러그인 설치 성공을 확인한 것은 아니다.
- 공식 문서상 Claude Mod는 Claude 내부 JS/TS 확장이며 터미널 지원은 v2.1.287 이상이다. 이 버전 숫자만으로 필요한 API·로드 정책·관찰 coverage를 보장하지 않는다. 처음에는 대화형 터미널 세션만 대상으로 하고 Desktop/VS Code/SDK/-p는 각각 검증 전 Unsupported로 둔다.
- Codex Hooks 문서는 CLI와 plugin-bundled Hooks를 설명하지만 플러그인 패키징 문서는 수동 설치 Desktop 제약도 명시한다. 도움말의 plugin 명령만으로 CLI의 Hook 패키지 로드를 입증할 수 없다. 실제 빌드×Hook 소스×활성/신뢰×수신 이벤트를 S0에서 대조한다. 미지원은 명시하고 다른 설치 방식으로 자동 우회하지 않는다.
- Claude 설치 경로·실응답·Mod 로드·Hooks 수신·원격 연결·자원 비교는 미검증이다. 셸 PATH에서 실행 파일을 찾지 못한 것을 PC 전체의 미설치 증거로 취급하지 않는다.
- 기존 원격 검토의 Linux 소켓/SSH 정보는 과거 관측이다. 주소·계정·PID·소켓을 코드에 고정하지 않고 연결 시험 때 다시 확인한다.

### 세 후보에 공통인 진입 조건

**세 후보는 배포·프로세스 구성의 대안이며, 모두 같은 Claude Mod 관측 경로에 의존한다.** Mod 지원·정책·무간섭 전송이 검증되지 않으면 세 후보 모두 Claude 확장 진입 불가다. 후보를 바꿔 해결됐다고 처리하지 않는다. Codex-only 동작은 유지한다.

| 정보 | v1에서 약속할 관측 범위 | 확인하지 못한 경우 |
|---|---|---|
| Codex 목록·Status | 기존 공식 데몬 조회가 성공한 범위 | 오류/마지막 성공 시각 표시; Hook으로 대체하지 않음 |
| Claude 목록 | Mod가 로드되고 등록한 세션만 | PC의 전체 세션 목록이라고 표시하지 않음 |
| Claude 활동 | 등록 후 실제 수신한 턴/도구 이벤트와 연속성 | 마지막 관측 활동·Partial/NotObserved 표시 |
| Claude 현재 Status·대기 해제 | 설치 빌드에서 현재 상태와 대기 해제 근거를 입증한 항목만 | Unknown; 과거 turn/approval 이벤트만으로 Ready/Needs input 확정 금지 |
| 과거 대화·전체 이력·미등록 세션 | v1 필수 기능 아님 | Unsupported 또는 coverage 미확인 안내 |

S0에서 안정적인 세션 ID, 무간섭 이벤트 한 종류, 재등록과 누락 표시까지 검증해야 S1 이후로 진행한다. 관측된 세션/활동만 제공할 수 있으면 그 제한을 완료 조건과 화면에 명시한다. 전체 현재 상태 지원을 주장하지 않는다.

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
- Codex command Hook은 작은 Rust 전달기를 사용한다. stdin에서 허용한 식별자·분류·시각만 추린다. 성공/실패 모두 이벤트별로 검증한 무영향 exit/stdout 계약을 사용한다(3절). Node 런타임을 추가하지 않는다. MCP Hook은 필수 경로로 삼지 않는다.
- Claude handler는 작은 이벤트를 메모리 큐에 복사한 뒤 원본 이벤트를 next(e)로 한 번만 통과시키며, 결과도 그대로 반환한다. handler 경로에서 HTTP 완료를 기다리지 않는다. 전송은 공식 $.clock 기반 background drain 한 개가 맡는다. Mod에는 Node/일반 timer API가 없으며 HTTP 취소 가능성은 설치 빌드의 타입으로 검증한다(3절).
- 브리지는 loopback HTTP의 이벤트 수신, 현재 메모리 snapshot 조회, SSE 이벤트 스트림을 제공한다. 중앙 TUI는 호스트별 연결을 유지한다. 브리지 포트·소스 ID는 실행 인수로 지정하며 설정 파일을 새로 저장하지 않는다.
- Claude snapshot은 등록된 producer의 캐시다. 브리지 재시작 뒤 Mod가 주기적으로 해당 세션 ID·허용 메타데이터·마지막 관측과 연속성 여부를 재등록한다. 이것을 전체 PC 세션 열거나 과거 누락 복구라고 부르지 않는다. 현재 상태 근거가 없으면 Unknown/NotObserved다.
- 모니터 종료는 브리지에 대한 관측 연결만 닫는다. 공유 중인 브리지나 제품 프로세스를 종료하지 않는다. 브리지가 없어도 제품 작업이 계속되도록 전송 시간·큐를 제한하고, 장애 시 이벤트를 버릴 수 있다. 메모리 유실 계수를 가진 Mod는 다음 연결에 누락을 알리지만 stateless Codex 전달기의 upstream 유실은 미확인으로 남기고 metadata를 재조회한다.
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
- 기본 실행 책임은 Rust 모니터가 가진다. 검증한 절대 경로의 `node.exe`와 `collector.js`를 std::process::Command로 실행하고 stdio를 연결한다. v1은 사전 지정 ingress endpoint당 collector 1개/TUI 1개만 지원한다. 두 번째 소유자는 포트 충돌을 오류로 표시하며 기존 수집기를 종료/인계하지 않는다. 단독 실행은 진단용이며 다중 TUI 공유 모드가 아니다. Node 런타임이 필요하다.
- collector는 Mod HTTP 이벤트 수신과 Claude 전용 상태 보관을 담당한다. Rust는 stdout JSONL을 받아 공통 모델로 변환한다. stdin은 hello/snapshot/shutdown 같은 관측 제어 요청, stderr는 본문 없는 진단 전용이다. Node 전용 process.send IPC를 Rust에 구현하지 않는다.
- 공식 SDK의 listSessions/getSessionMessages는 저장 이력 조회다. 실시간 상태 수집을 대신하지 않으며 초기 버전의 필수 의존성으로 넣지 않는다. 후속 이력 기능으로 추가할 때 읽는 범위와 부작용을 별도 검증한다.
- `claude agents --json --all`은 무시작·파일 부작용·버전 조건을 통과한 경우에만 명시적 옵션으로 snapshot 보완에 사용한다. Mod 실패 시 CLI를 자동 실행하는 fallback은 만들지 않는다.
- Codex는 현재 로컬 조회를 그대로 유지한다. 이 안 자체로 원격 Codex가 지원되지는 않는다. 원격 Codex에는 별도의 Rust 호스트 Adapter/브리지 또는 검증된 SSH 소켓 전달이 필요하다.
- 원격 Claude 후속 단계는 이미 배포된 collector를 SSH로 실행하고 같은 stdio 규약을 사용하는 방식이다. 요청마다 SSH를 새로 연결하지 않는다. 수집기 종료·reader 취소·SSH 단절을 검증하며 제품 수명과 분리한다.
- Rust는 자신이 만든 collector만 종료·수거한다. stdin EOF 외에 독립적인 부모 lease를 둔다. 상속 pipe 보유·부모 강제 종료·SSH blackhole에서도 유한 시간에 관측 프로세스만 정리하는 조건은 4절을 따른다. EOF만으로 원격 collector 종료를 보장하지 않는다.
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
- 공통 TS 코어는 순수 자료형·검증·변환만 공유한다. Node/DOM/require/dynamic import 의존성을 넣지 않는다. Claude Mod와 Node 전달기는 manifest·등록·빌드 진입점·transport를 분리하고 Claude는 설치 빌드용 선언 파일과 공식 validate 기능으로 확인한다. TS 버전만 같다고 양쪽 실행 호환성을 가정하지 않는다.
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

**세 후보를 동등한 검토 대상으로 보존하고 최종안은 정하지 않는다.** 이전의 “1안을 장기 목표로 둔다”는 문구는 이번 사용자 지시로 해제한다. 자원 우열은 같은 이벤트 수·세션 수·호스트 수에서 측정한 뒤 판단한다. 세 안을 동시에 구현하거나 장애 시 암묵적으로 전환하지 않는다. 이번 허점 검토에서도 후보 선택은 바꾸지 않으며 문서만 갱신한다. 구현·설치는 포함하지 않으며 문서 커밋·푸시는 후속 사용자 지시에 따른다.

## 3. 공통 계약과 보존 경계

### 관측 식별과 현재 상태

- SessionKey는 `(host_id, provider, source_id, id_kind, native_id)`다. host/source는 인증한 endpoint·제품 설정 영역에 바인딩한다. PID/IP/제목/cwd 유사성으로 합치지 않는다. 같은 소스의 실제 ID 동시 제공만 alias 근거다. 안정 ID가 없는 정보는 비선택 참고 정보로만 표시한다.
- 원본 session/agent/turn/item 식별자를 보존한다. Codex subagent Hook의 session_id는 부모일 수 있으므로 API Thread ID와 실측 대조 전 행을 보강하지 않는다. 늦은 이전 턴 완료로 새 턴이나 부모 상태를 바꾸지 않는다. hosted tool 등 Hook 미지원 경로가 있으므로 활동은 Partial이다.
- Claude session.start는 Mod 로드/reload와 연관되며 모든 대화 전환을 알리지 않는다. session.end도 /clear·/resume·/branch에서 발생할 수 있다. 각 이벤트는 캡처 시점의 해당 event context에서 검증한 session ID와 agent/turn ID를 함께 고정한다(이벤트 자체의 ID 또는 그 context의 공식 $.session.id()). ID를 확인하지 못하면 기존 선택 행에 귀속하지 않는다. 등록/batch 때의 ID 재확인은 새 producer epoch 등록용이며 큐의 ID를 소급 지정하지 않는다. 대화 ID가 바뀌면 새 epoch로 분리하고 이미 캡처된 이벤트의 원래 ID는 덮어쓰지 않는다. session.end를 프로세스 종료로 해석하지 않는다.
- 실제 Status와 마지막 관측 활동, producer 생존, 연결 생존, capability/coverage를 분리한다. turn.complete/승인 이벤트·heartbeat만으로 Ready/Needs input 해제나 최신 상태를 확정하지 않는다. 상태 근거가 끊기면 Unknown/Stale다. 원격 wall clock은 표시용이며 freshness/lease/backoff는 수신 측 monotonic clock으로 계산한다.

### 무간섭 이벤트 수집

- Claude: handler는 네트워크·디스크·model 호출 없이 bounded queue에 넣고 원본 이벤트/결과를 그대로 통과시킨다. 실제 전송은 $.clock background 작업의 single-flight drain으로 제한한다. v1에서 turn.step 같은 streaming handler는 제외하며 향후 추가 시 일반 next 반환과 구분해 해당 이벤트의 generator 계약을 검증한다. 큐/전송 실패를 handler 밖에서 처리하고 다른 Mod의 API 거부도 Degraded로 기록한다. reload 때 타이머가 중단되므로 재등록·재시작을 검증한다. single-flight는 Mod incarnation별 보장이다. reload가 이미 실행된 HTTP도 취소하는지는 미확인이므로 cross-reload single-flight를 약속하지 않는다. 이전 incarnation의 늦은 전송은 producer epoch로 격리하며 반복 reload의 in-flight 자원 상한을 S0에서 검증하지 못하면 활성화하지 않는다.
- 공식 Mod HTTP API는 전체 fetch 상한이 30초이며 현재 공식 HttpInit에는 timeout/signal 인수가 없다. 짧은 취소를 입증하기 전에는 30초보다 짧은 완료 상한을 약속하지 않는다. Promise.race를 취소로 취급하거나 지연 때 추가 fetch를 무한 생성하지 않는다. session.end에서 최종 전송을 기다리지 않으며 종료 이벤트는 유실될 수 있다. 전송 실패가 제품 흐름을 전혀 지연시키지 않는지는 S0의 측정 항목이다.
- Codex: v1 보조 Hook은 async로 검증한 최소 이벤트만 사용한다. 동기 SessionEnd는 초기 제외한다. 한 세션의 background Hook도 동시 실행·역순 완료·세션 종료 시 취소될 수 있으므로 전달 순서가 발생 순서라고 가정하지 않는다. 통신은 1초 전체 deadline(초기 설계값), 재시도 없이 실패 시 관측 유실로 처리한다.
- Codex 문서에는 성공 시 빈 stdout 허용과 Stop/SubagentStop의 JSON 출력 설명이 함께 있다. 이벤트별로 실제 빌드에서 무영향 exit 0+빈 출력 또는 검증된 빈 JSON을 확정하기 전 활성화하지 않는다. banner·예외 stack·context·systemMessage·decision 출력은 금지한다. 출력 때문에 모델 문맥이 바뀌거나 대용량 임시 파일이 생기지 않는지도 감사한다. 무영향 계약을 통과하지 못한 Hook만 Unsupported로 두고 기존 API 관측을 유지한다.

### Snapshot·stream·유실 처리

- wire는 major version을 협상하고 hello/snapshot/event/heartbeat/error/resync_required와 typed observation-interest 요청만 허용한다. 지원하지 않는 major는 연결 거부, 추가 선택 필드는 무시한다. 1안/3안은 HTTP+SSE, 2안은 JSONL로 운반한다. arbitrary RPC method/params나 실행 명령은 받지 않는다.
- bridge_epoch는 브리지 시작/상태 초기화 때만 바뀐다. 재접속 TUI마다 별도 connection generation을 두고 다른 구독자의 epoch를 바꾸지 않는다. Claude producer_epoch/sequence/dropped_count는 producer 메모리에서 별도로 유지한다. stateless Codex 전달기는 공유 sequence를 파일에 저장하지 않으며, upstream 유실을 완전히 탐지할 수 없음을 표시한다.
- subscribe는 같은 stream 안에서 상태와 기준 bridge_sequence=N을 원자적으로 snapshot한 뒤 같은 epoch의 N보다 큰 변경만 보낸다. 독립 GET snapshot은 진단용이며 stream과 이어 붙여 무손실이라고 주장하지 않는다. 느린 구독자의 큐 초과는 resync_required를 best-effort로 알린 뒤 전달 성공을 기다리지 않고 해당 연결만 닫는다. 재개는 항상 새 원자 snapshot부터 시작하며 유실 알림 전달 자체를 복구 조건으로 삼지 않는다. 수집/다른 구독자를 막지 않는다.
- snapshot의 complete는 지정된 관측 범위에 대한 캐시 복사의 완전성이다. 별도 coverage에 RegisteredProducers/APIListed/Partial 등을 명시하며 전체 Claude 세션 발견 완료와 구분한다. 브리지는 받지 못한 과거 이벤트를 snapshot으로 복구할 수 없다. 재등록도 현재 상태의 독립 증거가 없으면 마지막 관측과 연속성만 전달한다.
- producer 이전 유실과 bridge→TUI 유실을 구분한다. producer 재시작/유실 표시/순번 gap은 해당 활동의 연속성을 끊는다. Codex는 필요한 metadata 재조회만 합쳐 예약한다. 정상 snapshot이 없는 Claude 상태는 계속 Unknown/Stale이고 과거 질문을 현재 대기로 되살리지 않는다.

### 부하·저장·기존 동작

- 1안/3안은 구독자별 candidates/selected 관심 목록의 합집합을 source당 한 번 조회한다. 같은 ID 중복 요청을 합치고 계정 한도도 공유한다. 구독 해제는 관심만 제거하며 다른 TUI의 선택을 바꾸지 않는다. 세션 5초/계정 60초 조회와 history/activity 분리를 보존한다. 2안은 v1 단일 구독자만 지원한다.
- 초기 설계 상한: 이벤트 64 KiB, snapshot 4 MiB, producer/구독자별 큐 256건 또는 1 MiB 중 먼저 도달하는 값, source 캐시/관심 합집합 1,000개. 초과 시 무음 누락 대신 drop 계수·Partial/resync/관심 수락 실패를 표시한다. TUI의 명시적 선택 자체는 제거하지 않는다. 미선택 비활성 캐시만 축출한다. 모두 active/선택으로 고정돼 있으면 새 producer/관심을 추가 할당 전에 거부하고 coverage Partial·미관측 선택을 표시한다. 활성 항목을 무제한 추가하지 않는다. 실측 후 상한 변경은 문서에 기록한다.
- 선택·별칭·필터·캐시·큐는 메모리 전용이다. data/임시/스풀/복원 파일, Mod $.store, 자동 토큰 파일을 만들지 않는다. 설치·validate·제품 로드가 만드는 패키지/타입 파일은 별도 부작용 감사 대상이며 “어떤 파일도 생기지 않음”을 주장하지 않는다.
- 파일 로그는 기본 off다. --debug-logs 실행의 EXE 옆 logs/만 허용하고 collector stderr는 길이가 제한된 비민감 진단으로만 취급한다. 본문·tool 인수/출력·credential·환경변수는 전송/로그 대상이 아니다. wire 필드는 allowlist로 선택하고 임의 원본 JSON을 통째로 넘기지 않는다.
- 기존 CLI와 Codex JSON, 공식 0.167.0 Status(root/subagent 구분 포함), KST 날짜·그룹·질문 답변 반영·대화·Context·한영 입력/영어 안내를 유지한다. 원격 rollout 경로를 중앙 PC에서 열지 않는다. 필요하면 인증한 호스트 내부 Adapter가 기존 허용 범위만 읽고 표시값을 보낸다.
- 관측 경로에 send_message/approve/resume/interrupt/delete를 넣지 않는다. 모니터·설치기가 제품 DB/설정/메모리/rollout을 직접 쓰거나 trust를 우회하지 않는다.

## 4. 설치·주소 전달·수명·원격 연결

### 설치와 bootstrap

- Claude Mod는 PC별 User scope가 기본이나 자동 계정 동기화에 의존하지 않는다. Codex는 CLI 빌드×로컬/플러그인 Hook 소스×enabled/trusted×실제 이벤트를 확인한다. CLI 도움말과 Desktop 문서만으로 지원 완료를 판정하지 않는다.
- 제품 세션에 Mod/Hook을 로드하기 전에 사용자가 endpoint·source 바인딩·인증 정보를 런타임 환경으로 제공한다. 살아 있는 Claude 프로세스에 새 환경 변수를 주입할 수 있다고 가정하지 않는다. 변경 시 사용자의 공식 reload/다음 세션 적용을 안내하며 모니터가 강제 reload·재시작·config 쓰기를 하지 않는다.
- endpoint는 명시적인 고정 loopback 주소/포트다. 미기동 브리지에도 producer는 제한 큐·backoff로 동작하고 동일 endpoint가 돌아오면 재등록한다. 2안 collector 재시작도 같은 endpoint/명시적 credential을 사용하며 새 collector epoch만 발급한다. 모니터 시작마다 임의 포트/토큰을 만들어 기존 Mod가 알아낼 것으로 가정하지 않는다.
- 2안은 endpoint당 collector 소유자 한 개다. 중복 실행은 오류이며 자동 attach/기존 프로세스 kill/다른 포트 우회가 없다. 1안/3안의 공유 브리지는 사용자가 독립 실행하고 TUI가 종료해도 유지한다.

### 인증과 호스트 경계

- loopback bearer 인증은 토큰 소유를 검증하며 Windows SID/동일 사용자 인증을 대신하지 않는다. ingest-only producer와 read-only 구독자의 credential·허용 연산을 분리한다. URL/query/argv/로그에 토큰을 넣지 않고 파일에도 저장하지 않는다. Mod는 지정한 loopback endpoint 외로 전송하지 않으며 redirect를 수집 경로로 채택하지 않는다.
- TUI는 host/source를 승인한 SSH host key·endpoint·제품 설정 영역에 바인딩하고 hello가 다르면 거부한다. 수신 메시지의 host 문자열을 신뢰해 선택 키를 재해석하지 않는다.
- 제품 데몬 상대 검증은 브리지 안에도 유지한다. Windows의 같은 사용자/비승격 peer 검증을 보존하고 Linux는 같은 UID의 peer·소켓 소유 검증을 S4 전에 구현/확인한다. 현재 Unix 소켓 연결 코드가 이를 이미 검사한다고 가정하지 않는다.
- 브리지 밖으로 raw RPC proxy를 노출하지 않는다. 기존 Client allowlist, includeTurns:false/useStateDbOnly:true, 큐 전용 experimental 연결과 안전한 계정 조회 필드 검증을 브리지에서도 통과시킨다.
- 원격은 기존 SSH 인증/host key 검증을 쓰며 loopback 브리지까지 터널링한다. 데몬 listen 설정을 바꾸거나 공개 무인증 포트를 만들지 않는다. 2안 원격 collector 실행은 배포된 고정 경로만 허용하며 source/token 같은 값은 stdio handshake로 보낸다. 로컬 argv 배열만으로 원격 shell 인용이 해결된다고 가정하지 않고 OS별 quoting/개행 주입을 검증한다.

### 종료와 연결 단절

- v1 설계값: bridge/TUI heartbeat 및 2안 부모 lease 갱신은 5초, 연결/lease 만료는 마지막 수신부터 15초. 이 heartbeat는 producer 생존이나 제품 상태의 최신성을 보증하지 않는다. Mod의 송신이 30초 막힌 경우는 별도 Degraded로 처리하며 네트워크 성공을 기다리며 제품을 막지 않는다.
- 2안 collector는 독립 lease 만료로 자신만 정리한다. EOF는 보조 신호다. 정상 shutdown 2초 뒤에도 남은 경우 소유한 로컬 자식 handle만 정리하고 reader 포함 로컬 종료 전체 5초를 상한으로 검증한다. 상속 pipe 유지 때문에 무제한 join하지 않는다.
- SSH blackhole에서는 원격 collector가 lease 만료로 자체 종료하도록 한다. 중앙에서 그 종료를 관측하지 못하면 “종료 미확인”으로 남기며 원격 제품 PID/프로세스 트리를 종료하지 않는다. 공유 브리지는 lease 만료로 종료하지 않고 해당 구독자의 관심만 제거한다.
- 로컬/원격 성공은 별도 완료 조건이다. Windows→Linux 브리지 연결부터 확인하며 Windows 원격과 Linux 배포/권한/로그 경계는 각각 검증한다. 모니터가 만든 SSH만 정리하고 기존 SSH는 건드리지 않는다. SSH 부수 파일·설치 산출물은 기존 제품 파일 감사와 구분한다.

## 5. 구현 순서와 단계별 완료 기준

| 단계 | 작업 | 완료/중단 기준 |
|---|---|---|
| S0 공통 진입 검증 | Claude 빌드용 타입/정책/ID·background 송신·실제 이벤트, Codex 소스별 Hook 로드와 무영향 출력, 설치 부작용 확인 | 세 후보 공통 Mod gate와 1절 coverage 충족. 미충족이면 결과만 기록하고 Codex-only 유지. 공식 조회 CLI를 자동 대안으로 실행하지 않음 |
| S1 공통 모델 | host/source 복합 키, Snapshot/Event/Observation/Capability와 얇은 Adapter, Codex 기존 worker 경계 분리 | Codex-only 회귀 통과. 외부 프로세스·원격·플러그인 설치와 섞지 않음 |
| S2 최소 수직 구현 | 사용자 선택 뒤 한 후보만, 등록·Claude 이벤트 1종·재등록·원자 snapshot → Rust 테스트 화면 | 늦은 구 세션 이벤트 오귀속 없음. 네트워크 장애 때 next/result·제품 흐름 유지. 미지원 상태를 Unknown으로 표시. 모의와 실제 수신 분리 |
| S3 로컬 TUI | 제품/호스트 키·관측 coverage·연속성·원자 snapshot/stream·관심 목록 | 미등록 세션을 전체 목록으로 오인하지 않음. 느린 구독자/Claude 지연 격리, 임의 선택만 표시, 기존 Codex 채널 회귀 |
| S4 원격 | 1안/3안 브리지 또는 2안 Claude collector; Codex 경로는 별도 인증/권한/조회 검증 | peer·host/source 바인딩·lease·SSH quoting·파일 감사와 실제 두 제품 수신 확인. 2안에서 Codex 원격 미검증이면 지원 완료 주장 금지 |
| S5 자원·종료 | 동일 조건에서 비교 측정, 문서/계약/회귀 결과 반영 | 아래 테스트 충족, 알려진 미검증 명시. 과거 10분 결과를 새 구조의 성능 증거로 쓰지 않음 |

기존 미커밋 선행 정리(누락 선택 해제·폴링 예약)는 별도 변경이다. 이 설계 문서 커밋에 구현을 섞지 않는다. AP/P5~P8 과거 기록은 보존하되 현재 방식 선택은 이 문서를 따른다.

## 6. 검증 계획과 합격 조건

문서 검토와 모의/실제 수신을 구분한다. 아래는 앞으로 구현 때 실행할 시험이며 이번 문서 수정으로 통과한 것이 아니다.

| ID | 시나리오 | 합격 조건 |
|---|---|---|
| T01 | Mod 비활성/정책 차단·필수 API 없음, CLI와 Desktop Hook 지원 차이 | 세 후보의 공통 gate 실패를 표시하고 Codex-only 유지; 다른 경로 자동 설치 없음 |
| T02 | HTTP 30초 지연 중 반복 Mod reload·API 거부·전송 실패, Hook 출력/종료코드·세션 종료 | 원본 next/result·모델 문맥·승인 결정 불변. in-flight/큐 상한 유지. 동기 종료 Hook 미사용과 마지막 이벤트 유실 표시 |
| T03 | Mod reload·/clear·/resume·/branch 직후 batch 전 이벤트, Codex subagent·이전 턴 지연 완료 | 캡처 시점 ID를 대조하고 구 이벤트의 대상 유지. 부모/새 턴 상태를 덮어쓰지 않음 |
| T04 | Mod 미로드·중간 로드·브리지 재시작, 이벤트가 없는 idle 세션 | 재등록된 세션만 표시. 전체 PC 발견 완료나 과거 상태 복구를 주장하지 않음. 초기 현재 상태 Unknown 허용 |
| T05 | snapshot 생성 중 이벤트 도착, A 재접속 중 B 구독 유지 | snapshot N과 뒤의 >N에 변경이 빠지지 않음. B의 bridge epoch는 유지 |
| T06 | producer 이전 유실·bridge 이후 유실·역순·중복·구독 큐 초과 후 무이벤트/단절 | source별 연속성/유실 판정을 분리. resync가 과거 이벤트를 복원했다고 표시하지 않음 |
| T07 | 잘못된 token/role/host/source, 다른 사용자/elevated peer, 미신뢰 SSH key | 연결/요청 거부. raw RPC 또는 unsafe read 인수가 제품 transport에 도달하지 않음 |
| T08 | Mod 먼저 로드, endpoint/token 변경, 2안 두 번째 TUI, 고정 포트 충돌 | 재설정 안내 또는 명시적 실패. 임의 token 주입·강제 reload·프로세스 교체·포트 우회 없음 |
| T09 | 부모 강제 종료·상속 pipe 보유·SSH blackhole·자식 shutdown 무시 | 로컬 정리 5초 상한·원격 lease 만료를 검증. 미확인 종료는 구분하고 제품 프로세스 유지 |
| T10 | 같은 ID의 다른 제품/호스트, A/B 관심 중복·해제·느린 B | 키 충돌 없음, source당 중복 조회 합치기, A의 진행/선택 불변. 2안의 다중 구독자는 Unsupported |
| T11 | 잘못된/과대 JSON·source 캐시 1,000개 모두 고정된 뒤 새 등록·시계 앞뒤 변경·장기 세션 교체 | 제한 전 메모리 폭증 없음. Partial/오류가 명시되고 선택 유지. freshness는 수신 monotonic clock 기준 |
| T12 | Codex-only와 원격 경로 회귀 | 기존 CLI JSON·allowlist·peer·root/subagent Status·질문 답변 반영·키·history/activity/quota 분리·data/logs 경계 유지. 원격 rollout을 중앙에서 열지 않음 |

자원 비교는 관측 기능이 다른 후보를 세션 수만 맞춰 평가하지 않는다.

1. **Claude 동등 coverage 비교:** 같은 Mod 이벤트·메타데이터·유실 정책·단일 TUI·네트워크 조건에서 Rust 브리지와 Node collector를 비교한다.
2. **Codex 전달기 비교:** 1안/3안에 같은 Hook 집합·동일 입력 replay를 주어 Rust/Node cold start, burst 동시 프로세스 수·전달률·지연을 비교한다. 실제 Hook runtime의 동시 실행 한도/순서는 설치 빌드에서 확인한다.
3. **전체 배포 비교:** 같은 2개 호스트·총 10개 세션, idle/burst/단절/복구를 15분 이상 관찰한다. TUI+bridge/collector+sender+Node runtime+SSH의 합계와 제품 workload 자체 증가분을 별도로 기록한다. 다중 TUI 비교는 지원 후보만 하고 2안은 미지원으로 적는다.

각 비교에서 RSS/private memory·CPU·핸들/FD·스레드/프로세스·네트워크량·반영 p50/p95·큐 최대치·유실률·실제 coverage를 함께 보고한다. 더 많은 이벤트를 버린 후보를 자원 우수로 판정하지 않는다. 관측 없는 동일 workload를 기준선으로 두고 수치 목표는 기준선 확보 후 정한다. 15분 통과를 누수 부재나 장시간 안정성 증명으로 쓰지 않는다.

기본 회귀 명령은 cargo fmt --check, cargo test --locked, cargo clippy --locked --all-targets -- -D warnings, git diff --check다. 2안은 JS 수집기 수명, 3안은 순수 TS 코어와 제품별 빌드/실행 테스트를 추가한다. 실환경 시험은 기존 작업을 무단 생성·중단·재시작하지 않고 허용된 조건에서 수신·제품 작업 유지·파일 부작용을 각각 감사한다. Stored 0 vs Loaded 2는 별도 미해결이다.

## 7. 이번 허점 검토 결과 — 2026-11-16

| 우선순위 | 기존 계획의 허점 | 반영한 수정 |
|---|---|---|
| 높음 | 세 후보가 독립적인 수집 fallback처럼 읽힘 | 동일 Mod 의존 gate와 등록 producer 한정 coverage 명시 |
| 높음 | HTTP timeout만 있으면 Claude 작업 무간섭으로 간주 | handler 밖 single-flight drain, 공식 30초 한계와 실제 지연 검증 |
| 높음 | Hook을 무출력으로 끝내면 항상 무영향으로 간주 | 이벤트별 neutral output/exit 검증·async 최소 집합·실제 설치 소스별 지원 표 |
| 높음 | session.start/end와 Hook session_id를 프로세스/행 ID로 단순 대응 | Claude 대화 전환 재바인딩과 Codex subagent/turn ID 실측 대조 |
| 높음 | snapshot+재접속이 상류 이벤트 유실도 복구 | producer/bridge epoch 분리, 원자 snapshot N, 재등록과 과거 복구 구분 |
| 높음 | 2안 collector만 실행하면 기존 Mod가 주소/token을 인지 | 명시적 사전 bootstrap·고정 endpoint·단일 소유자·변경 시 사용자 reload |
| 높음 | loopback+token을 동일 사용자 검증으로 해석 | 역할 token·host/source/SSH 바인딩·호스트 내부 peer와 allowlist 유지 |
| 중간 | EOF만으로 부모/SSH 종료 때 자식 수거 보장 | 부모 lease·reader 포함 종료 상한·원격 종료 미확인 구분 |
| 중간 | 같은 세션 수면 세 후보의 자원을 공정 비교 | Claude-only/Codex 전달기/전체 배포 분리, 유실률·coverage 동시 평가 |

이 표는 설계 수정 기록이다. 공식 문서 확인과 현재 소스의 정적 검토를 수행했으며 설치·이벤트 수신·실제 성능/종료·원격 검증을 완료했다는 뜻이 아니다. 세 후보는 유지하고 최종 선택은 보류한다.

## 8. 공식 근거

- [Claude Mods overview](https://code.claude.com/docs/en/plugins/mods/overview): 실행 위치·지원 버전·설치/로드.
- [Claude Mod events](https://code.claude.com/docs/en/plugins/mods/events): 원본 이벤트/결과를 통과시키는 관찰 패턴.
- [Claude Mod API](https://code.claude.com/docs/en/plugins/mods/api): background timer·reload·HTTP 전송과 일반 Node API의 차이.
- [Claude Mod reference](https://code.claude.com/docs/en/plugins/mods/reference): session lifecycle·API·HTTP 30초 상한.
- [공식 Mod 타입 선언](https://raw.githubusercontent.com/anthropics/claude-code/main/mods/types/claude-code.d.ts): HttpInit와 런타임 API 대조. main 문서는 이동하므로 S0에서 설치 빌드의 타입/버전을 기록한다.
- [Claude plugin 설치 범위](https://code.claude.com/docs/en/discover-plugins#choose-an-install-scope): PC별 사용자/프로젝트/로컬 범위.
- [Codex Hooks](https://learn.chatgpt.com/docs/hooks): 지원 이벤트·command/MCP handler·신뢰 검토·plugin-bundled Hooks. 실제 CLI 빌드와 패키지 형식 호환성은 S0 대상.
- [Codex 플러그인 패키징](https://developers.openai.com/plugins/build/plugins#bundled-mcp-servers-and-lifecycle-hooks): Desktop 수동 설치 제약. Hooks 문서와 surface별 대조 필요.
- [Codex App Server](https://learn.chatgpt.com/docs/app-server): 기존 공식 조회 프로토콜.
- [OpenSSH](https://man.openbsd.org/ssh.1): 암호화 통신과 TCP/Unix 소켓 전달. 실제 Windows→원격 조합은 미검증.

이번 rev.2는 문서 업데이트만 수행한다. 실행 코드·제품 설치/설정·원격 장비·데몬 상태는 변경하지 않는다. 후속 사용자 지시에 따라 rev.2 문서만 커밋·푸시한다.
