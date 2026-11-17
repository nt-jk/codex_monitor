# Codex Session Monitor v0.4.1

## 변경 사항

- Tab 모니터링 화면을 미니 모드로 변경했습니다. 상단 테두리에 모드와 주간 한도 초기화 날짜·막대·남은 비율을 표시하고, 목록은 상태 아이콘·상태명·Context 막대와 비율·갱신 시각으로 줄였습니다.
- 미니 하단 테두리 안에는 `Tab 선택  g 그룹 전환  ? 도움말`, 선택 하단은 `Tab 미니 모니터링  g 그룹 전환  ? 도움말`을 표시합니다. 선택 상단의 긴 Tab 전환 설명은 제거했습니다.
- Enter 상세·대화·그룹과 한국어 두벌식 입력은 유지하며 한·영 도움말과 문서를 갱신했습니다.
- 메타데이터가 없는 기존 선택도 해제할 수 있으며, 조회 중 수동 갱신 요청은 다음 한 건으로 합쳐 처리합니다.
- 기존 읽기 전용 API·CLI·메모리 선택·기본 로그 꺼짐 정책을 유지합니다. 새 API나 요청/응답 필드 변경은 없습니다.

## 배포 파일

- `codex-session-probe.exe`: Windows x64 실행 파일.
- `codex-session-monitor-v0.4.1-windows-x64.zip`: EXE·README·릴리스 노트.
- `SHA256SUMS.txt`: EXE와 ZIP 체크섬.

사용 중인 뷰어를 닫고 EXE를 교체하세요. 실행: `.\codex-session-probe.exe tui`. 사용자 data/logs는 배포 파일에 포함하지 않습니다.

## 검증

- cargo fmt --check
- cargo test --locked: 106 통과, 실제 데몬 opt-in 시험 4개 ignored.
- cargo clippy --locked --all-targets -- -D warnings
- Windows x64 릴리스 빌드 및 --version 확인.
- 실제 데몬에 연결한 한·영 ConPTY 실행: 두 세션 선택, 미니 화면, Context 막대·%, 그룹·도움말·상세·Tab 복귀·정상 종료 확인. 최종 주간 한도 제목과 하단 테두리 안 Tab 안내는 한국어 ConPTY에서 재검증했습니다.

글꼴의 실제 픽셀 표시, 장시간 부하 및 모든 터미널/IME 조합은 미검증입니다. Stored 0 vs Loaded 2의 과거 원인은 미해결입니다.

전체 변경: https://github.com/nt-jk/codex_monitor/compare/v0.4.0...v0.4.1

미니 최종 표시 변경: 상단 테두리는 선택 수 대신 기존 주간 한도 표시(막대·남은 비율·초기화 날짜, 복수 버킷 포함)를 사용한다. 미수신·오류는 기존 한도 안내를 유지한다. Tab/g/? 안내는 하단 테두리에 표시하며 오류 안내는 별도 유지한다. 이전 선택 수/외부 하단 안내 설명보다 우선한다.
