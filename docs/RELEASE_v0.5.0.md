# Codex Session Monitor v0.5.0

## 변경 사항

- `v`로 좁고 긴 터미널에 맞춘 세로 보기를 엽니다. 제목, 상태·갱신 시각, 모델·Effort, Context 막대·잔여율을 세션마다 네 줄로 표시합니다. 긴 제목은 `…`로 줄이고 세션 사이에 가로 구분선을 표시합니다.
- 세로 보기에서 `v`는 미니 모니터링으로, `Tab`은 세션 선택으로 돌아갑니다. `Enter`로 상세를 열 수 있으며 두벌식 `ㅍ`도 `v`와 동일하게 동작합니다.
- 미니 모니터링은 창 폭에 맞춰 제목과 모델 열을 표시합니다. 모델은 계열 이름과 Effort 색상으로 표시합니다.
- 기존 데몬 조회와 실행 중 세션 선택을 사용합니다.

## Windows x64 다운로드

- `codex-session-probe.exe`
- `codex-session-monitor-v0.5.0-windows-x64.zip`에 실행 파일, README, 릴리스 노트를 포함합니다.
- `SHA256SUMS.txt`에서 EXE와 ZIP의 체크섬을 확인할 수 있습니다.

`.\codex-session-probe.exe`를 실행하고 `Space`로 세션을 선택한 뒤 `v`를 누릅니다.

## 검증

- 자동 테스트 108개, fmt, Clippy, Windows x64 릴리스 빌드 통과. 실환경 opt-in 테스트 4개는 기본 실행에서 제외했습니다.
- 44×54 Windows ConPTY에서 실제 데몬의 세션 두 개를 선택해 세로 보기의 구분선, 모델·Effort·Context 표시, 상세 펼침, 미니 전환, 선택 유지, 정상 종료를 확인했습니다.
- Windows Terminal의 실제 글꼴과 두벌식 IME 조합 입력은 별도로 확인하지 않았습니다.

[v0.4.1 이후 전체 변경](https://github.com/nt-jk/codex_monitor/compare/v0.4.1...v0.5.0)
