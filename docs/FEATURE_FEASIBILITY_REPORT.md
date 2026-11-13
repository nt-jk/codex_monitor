# 모델·effort 및 대화 조회 구현 / 확장 조사

## 구현한 조회

- Enter 상세에 `thread/read`의 선택적 model/reasoningEffort를 표시한다. Loaded는 세션 설정, notLoaded는 최근 저장 설정이며 요청별 실제 실행 모델의 증거는 아니다. 누락은 미제공, 조회 오류/지연은 확인 불가다. 기존 CLI JSON 필드는 유지한다.
- c/ㅊ으로 현재 행의 대화를 열고 Esc로 돌아간다. ↑/↓·PageUp/PageDown 스크롤, n/ㅜ 이전 대화 페이지, p/ㅔ 복귀, r/ㄱ 최신 페이지, q/ㅂ 종료를 사용한다.
- 새 허용 조회 `thread/turns/list`: threadId, cursor, limit:20, sortDirection:desc, itemsView:full. 응답 data의 turns/items와 nextCursor를 읽으며 빈/반복 cursor와 잘못된 응답은 오류로 처리한다.
- 별도 worker/연결에서 요청하여 기존 상태·계정 조회와 분리한다. 화면 진입/페이지 이동/수동 갱신 때만 읽고 이전 화면의 늦은 결과는 세대 번호로 무시한다. 현재 페이지 본문만 보관하며 메시지당 64 KiB 초과는 잘림 표시한다.
- 사용자와 Codex 메시지만 표시하고 도구·reasoning 항목은 제외한다. 첨부는 종류 표시만 하며 본문을 파일/로그에 저장하지 않는다. 오류 시 resume·파일 스캔으로 폴백하지 않는다.

## 구현하지 않은 기능의 가능 여부

| 기능 | 조사 결과 | 필요한 별도 구현 |
|---|---|---|
| 실제 이름 변경 | `thread/name/set {threadId,name}` API가 존재하며 저장 제목과 다른 클라이언트 표시에도 영향을 준다 | 현재 쓰기 금지 정책 변경, 명시적 편집 UI, 실패/동시 변경 처리, 저장 별칭과 실제 제목 구분 |
| 메시지 전송 | `turn/start`는 입력을 추가하고 생성을 시작한다 | 대상 확인, 상태/이벤트/승인 요청 처리, 동시 클라이언트 입력 정책. 미로드 세션은 resume 필요 여부도 검증해야 함 |
| 작업 중 추가 지시 | `turn/steer`는 active turn에 입력을 추가한다. expectedTurnId가 필수다 | 턴 ID 경합·종료 처리, 전송 결과 표시 |
| 도구 실행 기록 표시 | 이력의 commandExecution 등 도구 항목을 해석하면 가능하다 | 긴 명령 출력·파일 변경·도구별 렌더링. 이번 사용자/Codex 대화 화면에서는 제외 |

쓰기 API는 호출하지 않았으며 실제 이름 변경·메시지 전송의 성공을 실측한 것은 아니다. 관련 UI나 변경 API 허용을 추가하지 않았다.

## 근거와 검증 구분

설치된 codex-cli 0.167.2의 `codex app-server generate-json-schema --out target/protocol-review-01672`로 ThreadReadResponse, ThreadTurnsListParams/Response, ThreadSetNameParams, TurnSteerParams를 확인했다. 이는 데몬 실행/재시작 없이 로컬 프로토콜 스키마를 추출하는 명령이다.

공식 문서: https://learn.chatgpt.com/docs/app-server (thread/read, thread/turns/list, thread/name/set, turn/start, turn/steer).

사전 PowerShell proxy 조회는 초기 응답 타임아웃으로 미완료했다. 구현 후 별도 opt-in Rust 시험 `cargo test --locked live_readonly_conversation -- --ignored --nocapture`로 재검증한다. 자동/실데몬 실행 결과와 실제 터미널 종합 조작의 미검증 범위는 작업 완료 보고에서 구분한다.

## 구현 후 실행 결과

- cargo test --locked: 49개 통과, 실패 0, 실제 데몬 시험 2개 기본 ignored. 기존 회귀와 새 필터/선택 필드/요청 계약 시험 포함.
- cargo test --locked live_readonly_conversation -- --ignored --nocapture: 실제 데몬 0.167.2의 두 Loaded Thread에서 model/effort가 모두 존재했고 메시지 66개/24개를 수신, 성공. 본문·제목·실제 ID는 출력하지 않음.
- cargo fmt --check, cargo clippy --all-targets --locked -- -D warnings, RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --document-private-items --locked, cargo build --release --locked: 모두 통과.
- 미검증: 실제 터미널의 새 화면 키 조합 종합 시험, 많은 이력/세션 장시간 부하, 서버 내부 파일 전후 감사. 모의/실제 조회 통과를 이 항목의 통과로 간주하지 않는다.
