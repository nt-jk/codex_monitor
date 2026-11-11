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
