# BUG-001 — 데몬 버전 검사로 세션·주간 한도 조회 차단

- 상태: 수정·검증 완료
- 관측 / 조치: 2026-11-13
- 환경: Windows, codex-session-probe v0.2.0, 실제 데몬 0.167.2

## 증상

TUI에서 선택한 두 세션이 `조회 불가`, Context가 `—`, 갱신이 `미확인`으로 표시됐다. 주간 한도도 `조회 불가`였다.

## 확인된 원인

`info` 연결은 성공하고 실제 `userAgent`에 0.167.2가 있었다. 기존 EXE의 `list --scope loaded`는 다음 오류로 거부됐다.

```text
Unsupported daemon version Some("0.167.2"); only 0.167.0/0.167.1 are source-verified.
```

Client의 버전 허용 목록이 Loaded/Stored/Thread/주간 한도 조회를 공통 차단했다. 서버 응답 실패와 구분되는 모니터 자체 제한이었다.

## 조치

처음에는 공식 0.167.1/0.167.2 관련 소스 9개가 동일함을 확인해 0.167.2를 추가했다. 이후 사용자의 명시적 요청으로 **버전 허용 목록과 모든 조회 전 버전 검사를 제거**했다. 버전은 info/진단용으로만 유지한다.

요청 메서드·필드, 응답 검증, 서버 오류 처리, 소켓 상대 검증, 변경 API 금지, Stored의 `useStateDbOnly:true`, 저장 정책은 유지했다. 버전에 따라 조회를 허용하거나 거부하는 정책을 재도입하지 않는다.

## 검증

```powershell
cargo test --locked
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo build --release --locked
.\target\release\codex-session-probe.exe info
.\target\release\codex-session-probe.exe list --scope loaded --json
.\target\release\codex-session-probe.exe list --scope stored --range today --json
```

- 기본 테스트 46개 통과(별도 실제 데몬 시험 1개 기본 ignored), fmt/Clippy/릴리스 빌드 통과.
- 모의 미래 버전 99.0.0 및 버전 메타데이터 누락에서도 네 조회가 서버에 도달하고 응답 처리함을 검증했다. 변경 API 차단 회귀도 통과했다.
- 최종 EXE에서 실제 0.167.2의 Loaded 2개, DB-only Stored Today 3개를 수신했다. 사용자 화면에서 상태·Context·주간 한도 표시가 복구됐다.
- 이번 세션의 별도 읽기 전용 진단에서 주간 창 1개/잔여 82%, 실제 worker 시험에서 Loaded 2개의 Context 한도 760000 및 최근 토큰을 확인했다. 이는 각 조회 시점의 관측값이다.

미검증: 미래 데몬의 실제 API 호환성. 버전 차단 제거가 모든 미래 응답 형식의 호환성을 보장하지는 않는다. 상세 이력은 [현재 구현](../CURRENT_IMPLEMENTATION.md)에 있다.
