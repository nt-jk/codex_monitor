# AGENTS.md — Codex Session Monitor 개발 규칙

## 목적

Windows 11의 실행 중인 Codex App Server 데몬에 **읽기 전용으로 접속**하여 사용자가 선택한 Thread의 상태를 Rust TUI에서 모니터링한다.

## 최우선 제약

1. Codex DB/설정/메모리/rollout 파일 직접 쓰기 금지. 읽기에도 가능한 한 공식 데몬 API를 사용한다.
2. `thread/start`, `thread/resume`, `thread/fork`, `turn/start`, `turn/interrupt`, `thread/delete`, `thread/archive`, `thread/readState/update` 등 상태 변경 API 금지.
3. 기존 데몬이나 다른 Codex CLI 프로세스를 임의로 종료·재시작하지 않는다.
4. 세션 선택/표시 이름/필터는 실행 중 메모리에서만 유지하고 재실행하면 초기화한다. `data` 저장·복원·임시 파일 생성을 금지하며 기존 data 파일을 읽거나 자동 이관·삭제하지 않는다. 새로운 세션은 자동으로 모니터에 선택하지 않는다. 파일 로그는 기본 꺼짐이며 `--debug-logs`로 명시적으로 켠 실행에서만 실행 파일 옆 `logs/`의 진단 로그를 허용한다. 옵션이 없으면 logs 생성·기존 로그 접근·정리를 하지 않는다. AppData/시스템 임시 폴더 폴백, 기존 AppData 자동 접근/이관/삭제, 저장 폴더 권한 변경을 금지한다.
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

- 단축키는 영어 키와 대응하는 한국어 두벌식 입력을 함께 받는다. 새 단축키에도 같은 규칙을 적용한다. 도움말과 그룹 상태를 포함한 모든 화면 안내에서는 영어 단축키만 표시하고, 한국어 입력 동작은 유지한다.
