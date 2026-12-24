# Codex Session Monitor

> **2026-11-16 관측 확장 계획:** [Codex·Claude 3가지 설계 후보 및 구현 순서](docs/OBSERVATION_ARCHITECTURE_PLAN.md)를 참고하세요. 현재 실행 코드는 로컬 Codex 전용이며, 플러그인·수집기·원격 연결은 설계 단계입니다.

Rust 앱 `codex-monitor` v0.5.0은 실행 중인 로컬 Codex 데몬에 연결해 선택한 세션을 읽기 전용으로 모니터링합니다. 기본 화면은 TUI입니다. `app`은 독립 창을, `web`은 브라우저용 로컬 서버를 시작합니다.

## CLI와 EXEC 세션 모니터링

TUI에서는 `❯`(CLI)와 `▶`(EXEC)로, APP에서는 민트색 터미널(CLI)과 보라색 창 안의 재생 기호(EXEC) 아이콘으로 세션 유형을 구분합니다. 선택 화면에서 `s`로 전체 → CLI → EXEC를 전환합니다. APP에서는 유형 선택 상자도 사용할 수 있습니다. 선택한 세션은 필터를 바꿔도 유지되며 새 세션은 직접 선택해야 합니다.

같은 데몬의 저장 목록에서 검색되는 `source=exec` 세션을 프로젝트 경로와 실행기에 관계없이 표시합니다. 별도 실행기, `--json`, 출력 파일이 필요 없습니다. 저장되지 않은 일회성 실행이나 다른 Codex 저장 환경의 세션은 검색을 보장할 수 없습니다.

선택 전에도 EXEC 후보의 최신 턴과 최근 활동을 확인합니다. 상단 Working* 집계에는 최근 활동을 근거로 추정한 세션이 포함됩니다. EXEC를 선택하거나 상세를 열면 최근 턴의 명령·출력·메시지를 조회합니다. 명령이나 출력에는 민감한 값이 포함될 수 있습니다. 상세에 표시되는 공식 데몬 상태와 목록의 활동 표시는 다를 수 있습니다.

| 표시 | 해석 |
|---|---|
| Working* / Recent | 최근 30초 / 31~120초 내 작업 기록 또는 변화 관측 |
| Unknown | 실행 여부 미확인. 오래 걸리는 작업과 이미 끝난 실행 모두 가능 |
| Completed / Failed | 종료 시각이 있는 최신 턴의 완료 / 실패 |
| Unavailable / Stale | 조회 실패 / 오래된 관측 |

`notLoaded`와 `interrupted`만으로 프로세스 종료를 판정하지 않습니다. 턴 시작 후 시간은 실제 프로세스 가동 시간과 다를 수 있습니다. CLI의 `list --scope loaded`와 `list --scope stored` 계약은 유지합니다.

## Windows 11에서 실행

프로젝트 루트에서 `.\build.bat`을 실행합니다. 빌드한 두 EXE는 각각 UI를 내장하므로 필요한 파일만 복사할 수 있습니다. ZIP을 받았다면 먼저 쓰기 가능한 폴더에 압축을 풀고 그 폴더에서 실행하세요.

| 화면 | 실행 방법 |
|---|---|
| 독립 창 | `codex-monitor-app.exe` 더블클릭 또는 PowerShell에서 `.\codex-monitor.exe app` |
| 웹 | `.\codex-monitor.exe web` 실행 후 표시된 비공개 링크 열기 |
| 터미널 | `.\codex-monitor.exe` |

독립 창은 Microsoft Edge WebView2 런타임을 사용합니다. 비공개 모드에서도 런타임이 EXE 옆에 `*.exe.WebView2` 폴더를 생성합니다. 모니터는 선택과 필터를 메모리에서만 유지합니다. 실행 오류를 확인할 때는 PowerShell에서 `.\codex-monitor.exe app`을 실행하세요. 창을 닫으면 해당 모니터만 종료됩니다.

## 맥에서 독립 창 실행

프로젝트 루트에서 `./build.sh`를 실행한 뒤 Finder에서 **`target/release/Codex Monitor.app`** 을 더블클릭하세요. 브라우저와 주소 입력 없이 내장 대시보드가 열립니다. 빌드 자체는 창을 열지 않습니다.

터미널에서 다음 명령 중 하나로 실행할 수도 있습니다.

```sh
./target/release/codex-monitor app
./target/release/codex-monitor app --ui ./ui
```

- 외부 UI에는 세션 정보를 읽을 수 있는 코드를 넣을 수 있습니다. 직접 관리하는 폴더만 지정하세요. HTML·CSS·JS를 편집한 뒤 `⌘R`로 다시 불러옵니다. `r`은 데이터만 갱신합니다.
- 실행마다 선택과 필터가 독립적입니다. 창 닫기나 `⌘Q`로 해당 모니터를 종료합니다. 터미널에서는 `Ctrl+C`도 사용할 수 있습니다.
- Finder에서 실행하면 기본 소켓과 한국어를 사용합니다. 별도 소켓이나 언어를 지정하려면 CLI에서 `app --socket <절대경로>`, `app --lang eng`를 사용하세요.
- 맥용 빌드 스크립트는 `desktop` 기능을 포함하고 로컬 실행용으로 앱에 서명합니다. 일반 `cargo build --release --locked`는 CLI·TUI·웹만 포함합니다. Ubuntu 독립 창은 검증 전입니다.

## 웹 모니터 실행

프로젝트 루트에서 실행합니다. M2 실행 파일은 새 상세 API와 트리 정보를 제공하지 않으므로 M3로 바꿀 때 한 번 다시 빌드하세요.

```sh
./build.sh
./target/release/codex-monitor web
```

Windows에서는 `.\build.bat`으로 빌드한 뒤 `.\target\release\codex-monitor.exe web`을 실행합니다.

1. 터미널에 표시된 `http://127.0.0.1:포트/#접근키` 전체를 같은 컴퓨터의 브라우저에서 엽니다. **접근 키가 포함된 주소를 공유하지 마세요.** 방문 기록과 터미널 출력에 주소가 남을 수 있습니다.
2. 체크박스로 세션을 선택하고 **모니터링 시작**을 누릅니다. 같은 주소를 연 탭은 선택·순서·기간·화면 범위를 공유합니다. 그룹 접힘, 세로 보기, 상세와 대화는 탭마다 따로 관리합니다. 별도 프로세스는 새 주소와 빈 선택으로 시작합니다.
3. 터미널에서 `Ctrl+C`로 웹 모니터를 종료합니다. 탭만 닫으면 조회가 계속됩니다.

UI 파일을 수정할 때는 `./target/release/codex-monitor web --ui ./ui`로 실행합니다. [ui/](ui/)에서 HTML·CSS·JavaScript를 수정한 뒤 브라우저를 새로고침하세요. 외부 UI는 세션 정보와 대화를 읽을 수 있으므로 직접 관리하는 폴더만 지정하세요. `--ui` 없이 다시 실행하면 실행 파일에 내장한 UI가 열립니다. 내장본 갱신에는 Rust 재빌드가 필요합니다.

### 웹 대시보드

[모의 세션으로 본 대시보드와 상세 패널](docs/assets/web-dashboard.png) · [데몬 없이 시험하는 방법](docs/TEST_PLAN.md)

상단에서 현재 기간의 세션 상태별 개수와 계정 주간 잔여량을 확인합니다. 세션 행을 누르면 활동·질문·서버 큐가 열립니다. 말풍선은 최근 대화를 엽니다. 좁은 창에서는 상세가 목록 자리에 열립니다. 질문 기록에 답변이 없더라도 실제 입력 대기 여부는 데몬의 대기 플래그로 구분합니다.

| 웹 단축키 | 동작 |
|---|---|
| `↑` `↓` · `Space` | 행 이동, 선택·해제 |
| `g` · `←` `→` | 그룹 전환, 접기·펼치기와 부모·자식 이동. 참고 부모는 선택할 수 없습니다. |
| `f` · `m` | 기간 변경, 선택과 모니터 전환. 모니터에서는 선택과 기간이 고정됩니다. |
| `v` | 선택한 세션을 세로로 모니터링합니다. 다시 누르면 목록으로 돌아갑니다. |
| `Enter` · `c` | 행 제목에서 상세 열기·닫기, 대화 열기 |
| `n` · `p` | 이전·다음 대화 페이지 |
| `r` · `?` · `Esc` 또는 `q` | 새로고침, 단축키 도움말, 닫기·복귀 |

웹의 `Tab`은 브라우저 포커스 이동에 씁니다. 두벌식 입력을 지원합니다. 웹 모드도 `--lang=eng`, `--socket`, `--debug-logs`를 지원합니다. [웹 API와 검증 기록](docs/UI_MILESTONES.md)에 지원 범위와 미검증 환경을 정리했습니다.

## 빌드와 터미널 실행

Windows에서는 `cargo build --release --locked --features desktop`으로 `target\release`에 두 EXE를 만듭니다. 배치 파일은 NUMBER_OF_PROCESSORS 값(없으면 8)을 병렬 작업 수로 사용하고 Cargo 종료 코드를 반환합니다.

```powershell
.\build.bat          # 증분 릴리스 빌드
.\build.bat full     # cargo clean 후 라이브러리부터 전체 릴리스 빌드
.\build.bat clean    # 앱의 릴리스 결과만 정리, 의존성 캐시 유지
.\build.bat --help   # 도움말
```

`full`은 Cargo target 폴더의 `logs`와 구버전 사용자 파일 보호용 기존 `data`를 프로젝트의 `.build-preserve/`에 잠시 보관하고, `cargo clean` 성공 여부와 관계없이 복원합니다. 정리에 실패하면 빌드를 진행하지 않습니다. 복원 실패 시에는 보관 위치를 출력하고 파일을 남깁니다. 외부 target 폴더나 junction/symlink 경로는 전체 정리를 거부합니다. 보존 처리는 설치된 PowerShell 7(pwsh)을 우선 사용하고, 없으면 Windows PowerShell을 사용합니다. AppData/시스템 임시 폴더 및 Windows 보호 정책/실행 정책은 변경하지 않습니다. `clean`은 기존처럼 앱 패키지만 정리합니다.

macOS와 Linux에서는 프로젝트 폴더에서 다음 명령을 실행합니다. 기본 산출물은 `target/release/codex-monitor`입니다. `full`은 기존 `data`와 `logs` 보존에 Python 3을 사용합니다.

```bash
./build.sh          # 증분 릴리스 빌드
./build.sh full     # 전체 정리 후 릴리스 빌드
./build.sh clean    # 앱의 릴리스 결과만 정리, 의존성 캐시 유지
./build.sh --help   # 도움말
```

```powershell
cargo build --release --locked
.\target\release\codex-monitor.exe info
.\target\release\codex-monitor.exe list --scope loaded
.\target\release\codex-monitor.exe list --range today
.\target\release\codex-monitor.exe
```

명령 없이 실행해도 TUI가 열립니다.

선택 화면에는 제목·모드·기간·선택 수와 주간 한도를 표시합니다. 미니 모니터링에서는 모드와 주간 한도를 상단 테두리에서 확인합니다. 선택 화면, 미니 모니터링, 세로 보기의 제목 앞에는 모니터가 실행되는 OS에 따라 `[Windows]` 또는 `[Linux]`가 표시됩니다.

1. 방향키로 이동하고 `Space`로 선택/해제합니다. `[ ]`는 제외, `[✓]`는 대상입니다. `f`로 후보 날짜 범위를 바꿉니다.
2. 하나 이상 선택하고 `Tab`을 누르면 **미니 모니터링**으로 이동합니다. 다시 `Tab`을 누르면 선택 화면입니다. 선택이 없으면 전환하지 않습니다. 모니터에서는 Space/기간 변경이 잠깁니다.

   좁고 긴 터미널에는 **세로 보기**를 사용합니다. 선택 화면이나 미니 모니터링에서 `v`를 누르면 제목, 상태·갱신 시각, 모델·Effort, Context 막대·잔여율을 세션마다 네 줄에 표시합니다. 주간 한도의 초기화 시각은 첫 줄에, 막대와 잔여율은 그 아래 줄에 표시합니다. 긴 제목은 `…`로 줄이고, 폭이 좁아지면 모델·Effort 라벨을 줄이고 갱신 시각을 생략합니다. 세로 보기에서 `v`는 미니 모니터링, `Tab`은 선택 화면으로 돌아갑니다.
3. 미니 목록은 **상태 → Context → 모델·Effort → 제목 → 갱신** 순서로 세션당 한 줄을 표시합니다. 모델명 옆 `●`의 색으로 Effort를 표시하며 `Enter`로 전체 모델명·Effort 값·활동·Thread ID를 확인합니다. 목록 내부 폭이 59칸 미만이면 모델·Effort, 50칸 미만이면 제목, 42칸 미만이면 갱신 시각을 차례로 숨깁니다. 제목이 길면 `…`로 줄이며 갱신 시각과 펼침 표시는 오른쪽 끝에 둡니다.

상태 기호: `● Working`, `✓ Ready`, `? Needs input`, `× Error`, `○ Inactive`, `! Unavailable`, `~ Stale`. `[✓]` 선택 표시와 `✓ Ready` 상태는 별개입니다. 색상과 상태명을 함께 표시하며 별도 글꼴 설치는 필요하지 않습니다. `?` 도움말에 범례와 단축키가 있습니다.

4. `Esc`는 펼친 상세를 먼저 닫고, 펼친 상세가 없으면 선택 화면으로 돌아갑니다. 모니터 화면의 `Space` 또는 `f/ㄹ`은 대상을 변경하지 않고 Tab으로 변경하는 방법을 노란색으로 안내합니다.

두 화면 모두 긴 제목을 표시 폭에 맞춰 `…`로 줄이고 `r`로 갱신합니다. `q/ㅂ`는 열린 대화를 먼저 닫고, 대화가 없으면 펼친 상세를 접으며, 두 보기 모두 닫힌 목록에서 앱을 종료합니다. `Ctrl+C`는 어느 화면에서나 앱을 바로 종료합니다. 선택과 기간 필터는 실행 중 메모리에서만 유지되며 재실행하면 빈 선택·전체 기간으로 초기화됩니다. 선택 화면은 Loaded와 저장된 EXEC 후보를 합치며, 모니터 화면에서는 선택한 ID만 조회합니다. 선택은 Codex 작업 실행/종료에 영향을 주지 않습니다.

제목은 이름 → 미리보기 순서로 표시합니다. 둘 다 없거나 공백뿐이면 서브에이전트의 이름과 작업 경로 끝부분(예: `Mill · foundation_review`)을 표시합니다. 둘 중 하나만 있으면 해당 정보, 모두 없으면 Thread ID를 사용합니다. 선택 항목의 빈 표시 이름도 같은 방식으로 보완합니다. 실제 Codex 제목은 변경하지 않습니다.

서버의 부모 Thread ID가 있는 세션은 부모 아래에 트리로 묶습니다. 제목 유무와 무관하게 관계 정보로 묶으며, 각 세션의 상태·체크는 독립적입니다. 현재 후보/선택 목록에 없는 부모는 회색 `부모 참고 · 선택 대상 아님` 행으로 표시합니다. 참고 행은 선택·상세·대화의 대상이 아니며, 부모를 표시해도 선택 목록에 자동 추가하지 않습니다. 실제 후보인 부모와 자식은 각각 Space로 선택합니다. 모니터에는 선택한 세션과 관계 설명용 부모만 표시하며, 선택하지 않은 형제는 추가하지 않습니다.

트리에서 `←`는 자식 접기, `→`는 펼치기입니다. 펼친 부모에서 `→`를 다시 누르면 첫 자식으로 이동하고, 자식이나 이미 접힌 행에서 `←`를 누르면 부모로 이동합니다. 부모의 `▾`는 펼침, `▸`는 접힘입니다. 접어도 자식의 선택과 상태 조회는 유지합니다. 접힘 상태는 실행 중에만 유지하며 `Enter`의 상세 펼침/접기와는 별개입니다.

상세를 펼쳐도 최대 두 이웃 세션을 위한 공간을 남깁니다. 상세를 접거나 창을 키우면 빈 공간에 위쪽 세션을 다시 채워, 스크롤 시작 행 때문에 항목이 사라진 것처럼 보이지 않게 합니다. 목록이 화면보다 길면 표 오른쪽 테두리에 목록 스크롤바가 나타나며, 상세 안의 막대와 구분됩니다.

| 화면 | 이동 | 페이지 이동 | 처음 / 끝 |
|---|---|---|---|
| 목록 (상세 닫힘) | ↑/↓ 세션 | PgUp/PgDn 보이는 세션 수만큼 | Home/End 첫 / 끝 세션 |
| 목록 (상세 열림) | ↑/↓ 세션 | PgUp/PgDn 상세 한 화면 | Home/End 상세 처음 / 끝 |
| 대화 | ↑/↓ 한 줄 | PgUp/PgDn 현재 페이지 한 화면 | Home/End 현재 페이지 처음 / 끝 |
| 도움말 | ↑/↓ 한 줄 | PgUp/PgDn 한 화면 | Home/End 처음 / 끝 |

대화의 `n`/`p`는 서버의 이력 페이지 이동이며, PgUp/PgDn의 화면 스크롤과 다릅니다. 새 서버 페이지가 없는 경우에는 이동하지 않습니다. 도움말은 아래 목록에 키를 전달하지 않습니다.

Enter 상세의 오른쪽 스크롤바는 현재 표시 위치를 나타냅니다. 한 화면에 모두 들어오면 `전체 표시 · 표시 줄/전체 줄 · 100%`, 내용이 더 있으면 `PgUp/PgDn · 시작–끝/전체 줄 · 위치%`를 표시합니다. 줄 수는 수신한 상세의 화면 줄바꿈 기준이며, 데몬에서 모든 정보를 받았다는 의미는 아닙니다.

하단은 `? 도움말`만 표시합니다. `?`로 키 안내·선택 유지 범위·추가 정보 조회 현황·갱신 설명·로그 경로를 열고, `?`/`Esc`/`q`/`ㅂ`로 닫습니다. 도움말은 단축키를 노란색 굵은 글씨, 구역 제목을 파란색으로 구분합니다. 넓은 창은 두 열, 좁은 창은 한 열로 정렬하고 닫기·스크롤 안내를 하단에 고정합니다. 방향키와 PgUp/PgDn으로 스크롤하며, 닫으면 기존 목록·상세·대화 화면으로 돌아갑니다. 그룹 켜짐/꺼짐과 오류·조작 결과 안내는 기본 화면에 유지합니다. 모든 화면의 단축키 표시는 영어 키만 사용하며 한국어 두벌식 입력도 계속 받습니다.

`g`/`ㅎ`로 **그룹 보기 켜기/끄기**를 전환합니다. 목록 테두리 아래에 현재 상태와 `g 전환` 단축키를 표시합니다. 시작 시 기본 꺼짐이며, 참고 부모와 트리 들여쓰기를 빼고 모든 대상 세션을 원래 목록 순서로 표시하며 좌우 화살표는 동작하지 않습니다. 켜면 참고 부모와 트리 구조를 표시합니다. 다시 켜면 이전 접힘 상태를 복원하고, 현재 행이 숨겨지는 경우 표시된 가장 가까운 부모로 이동합니다. 선택/모니터 화면에서 공통으로 유지하며 재실행하면 항상 꺼짐입니다. 보기 전환으로 대상 세션을 추가하지 않습니다.

제목 앞의 `[메인]`/`[하위]`(영어: `[Main]`/`[Sub]`)로 세션 역할을 구분합니다. 부모 ID 또는 서버의 서브에이전트 source로 판별하므로 그룹을 꺼도 표시합니다. 메타데이터가 없어서 판별할 수 없으면 `[구분 미상]`으로 표시합니다. 부모가 현재 대상 목록에 없는 하위 세션은 제목을 연하게 표시합니다. 상태·Context·체크 색상은 유지하며, 포커스가 놓이면 제목 대비를 높입니다.

한글 두벌식 입력 상태에서도 같은 키 위치를 사용할 수 있습니다. `ㅂ`은 닫기/종료(`q`), `ㄱ`은 갱신(`r`), `ㄹ`은 선택 화면의 기간 변경(`f`)으로 동작합니다. 표시 언어와 무관하게 지원하며 기존 `Ctrl+C` 종료도 유지합니다. Windows의 입력기/한영 상태는 변경하지 않습니다. 입력기가 조합 중인 글자를 터미널에 전달하지 않는 경우에는 `Ctrl+C`로 종료할 수 있습니다.

상단의 **주간 한도**는 계정 전체가 공유하는 남은 비율을 10칸 막대와 함께 표시합니다. 예: `주간 한도 | codex: [█████████░] 89% left (resets 7:28 PM on 18 Nov)`. 초기화 시각은 KST입니다. 별도 연결에서 60초 간격으로 조회하며 `r`로 수동 갱신할 수도 있습니다. 세션 상태 갱신(조회 완료 후 5초 간격)과 독립적으로 동작합니다. 주간 한도가 없거나 조회에 실패하면 미제공/조회 불가로 표시하고, 오래되거나 초기화 시각을 지난 값은 갱신 지연으로 표시합니다.

**Context는 상세를 펼치지 않아도 각 세션 행에 표시**합니다. API 토큰 알림을 우선 사용하고, 알림이 없으면 데몬이 반환한 해당 Thread의 세션 기록에서 최신 토큰 통계를 읽기 전용으로 확인합니다. 기존 5초 조회마다 메타데이터를 정상 수신한 각 세션에 적용하며, 선택 화면에서는 Loaded와 선택 ID에 더해 최근 EXEC 5건의 통계를 미리 확인하고, 모니터 화면에서는 선택 ID만 조회합니다. 누적 토큰은 별도 수치로 표시합니다. 상세에는 컨텍스트 한도·최근 요청 입력/출력·출처/기록 시각을 표시합니다. 세션 파일을 검색·수정하거나 세션을 재개하지 않으며 대화 본문을 저장/로그하지 않습니다. 알림과 유효한 기록이 모두 없으면 Context에 `—`와 상세 설명을 표시합니다. 누적 토큰으로 현재 컨텍스트 사용률을 추정하지 않습니다.

기본 Context는 7칸 막대와 잔여율만 `[██████░] 82%`처럼 표시합니다. Enter 상세에는 막대 없이 `82% left (149K used / 760K)`와 최근 요청 입력/출력/합계·출처·시각을 표시합니다. 남은 비율은 Codex 0.167.1과 같은 기본 12000토큰 보정 및 반올림을 적용한 추정치이며, 최근 요청의 total만 사용합니다. 막대는 남음 50% 이상 초록, 20% 이상 노랑, 그 미만 빨강입니다. 매우 좁은 창에서는 잔여율만 표시해 갱신 열을 유지합니다. 잔여율을 계산할 수 없으면 기본 열은 `—`로 표시하고 유효한 한도 등은 상세에서 확인할 수 있습니다. 수치 표현과 Context 열 이름은 두 언어에서 같고 안내 문구는 선택한 언어를 따릅니다.

기본 표시 언어는 **한국어**입니다. 영어는 `--lang=eng`, 한국어 명시는 `--lang=kor`를 사용합니다. 전역 옵션이므로 하위 명령 앞뒤 모두 사용할 수 있습니다.

```powershell
.\target\release\codex-monitor.exe
.\target\release\codex-monitor.exe --lang=eng
.\target\release\codex-monitor.exe list --lang=eng --scope loaded
.\target\release\codex-monitor.exe --lang=eng --help
```

언어는 실행 옵션으로만 적용하며 디스크에 저장하지 않습니다. 화면/목록/도움말을 번역하고 공식 Status 이름(Working/Ready 등), JSON 필드·값, 진단 로그는 유지합니다. 데몬/OS/내부 오류 상세와 Clap 파서의 오류 메시지 등 기술 원문은 영어가 남을 수 있습니다. 추가 언어는 `src/i18n.rs`의 `Language`와 문구 목록을 확장합니다.

상태 열은 굵은 글씨와 색으로 구분합니다: Working 초록, Ready 청록, Needs input 노랑, Error 빨강, Inactive 회색, 조회 불가 밝은 빨강, 갱신 지연 밝은 자홍, 알 수 없는 상태 밝은 파랑. 제목과 상세 정보는 기본 글자색을 유지합니다. 실제 색감은 터미널 팔레트에 따라 달라질 수 있습니다.

뷰어는 기본 실행에서 파일을 저장하지 않습니다. **`--debug-logs`를 지정한 경우에만 실행 파일 옆 `logs\`에 개발용 진단 로그를 저장**합니다. 선택 ID·순서·표시 이름·기간 필터는 실행 중 메모리에서만 유지하며 재실행 시 초기화합니다. `data` 폴더와 선택 JSON/임시 파일을 생성하지 않고 기존 선택 파일도 읽거나 수정·이관·삭제하지 않습니다. 기존 `data`는 실행에 필요하지 않습니다. AppData/시스템 임시 폴더로 우회하지 않으며 폴더 권한을 변경하지 않습니다. 데몬 버전 번호로 조회를 차단하지 않고 기존 읽기 전용 API 경계를 유지합니다. 상세는 [현재 구현 기록](docs/CURRENT_IMPLEMENTATION.md)을 참고하세요.

```text
codex-monitor.exe
logs\
  monitor-실행시각-PID-분할번호.jsonl
```

EXE만 옮겨도 실행할 수 있습니다. 로그를 저장할 수 없으면 오류를 표시하고 다른 경로로 저장하지 않습니다. 데몬 소켓 탐색의 `CODEX_HOME`/사용자 홈 조회는 유지하며 해당 위치에 파일을 저장하지 않습니다.

개발용 진단 로그는 **기본 꺼짐**입니다. 필요한 실행에만 `--debug-logs`를 지정하세요. TUI·info·list·web에 공통 적용되며 서브명령 앞뒤에 둘 수 있습니다.

```powershell
# 일반 실행: 파일 로그 없음
.\target\release\codex-monitor.exe
# 개발용 로그 활성화
.\target\release\codex-monitor.exe --debug-logs
.\target\release\codex-monitor.exe info --debug-logs
```

옵션을 지정하지 않으면 logs 폴더를 생성하거나 기존 로그를 읽기·추가·정리하지 않습니다. 기존 로그를 자동 삭제하지도 않습니다. 활성화한 경우에만 **실행 파일이 있는 폴더의 `logs\` 하위**에 저장합니다. 실행한 터미널의 작업 폴더와 무관하며, AppData/임시 폴더/Windows 이벤트 로그로 우회하지 않습니다. 파일은 JSONL 형식이고 파일당 최대 5 MiB, 최근 5개를 유지합니다(동시 실행 중 잠긴 파일은 다음 시작/회전 시 다시 정리). 쓰기 실패 시 TUI 하단 또는 CLI stderr에 `LOGGING DISABLED`가 표시되며 뷰어는 계속 동작합니다. 로그를 위해 관리자 권한이나 폴더 권한 변경을 요청하지 않습니다.

오류 제보 시 `logs\`의 최근 파일들과 발생 시각·증상을 전달하면 됩니다. 앱/데몬 버전, 조회 시작·완료/소요 시간, 오류 분류·코드, Thread ID와 상태 변화, 선택/필터/화면 변경을 기록합니다. 대화 본문·제목·작업 경로·전체 요청/응답·서버 오류 원문은 기록하지 않습니다.

아래는 이전 인계 패키지의 기록입니다. 당시 실행 결과와 현재 구현의 검증 결과는 구분해야 합니다.

---

# 기존 정식 개발 이관 패키지

> 기준일: 2026-11-11 (Asia/Seoul)  
> 대상: Windows 11 + Codex CLI 0.167.0 + Rust (`x86_64-pc-windows-msvc`)  
> 목적: **`codex agents`에 표시되는 모든 작업 중 내가 고른 세션만 별도 Rust TUI로 관찰**

![아키텍처 그림](diagrams/architecture.png)

## 0. 반드시 알아둘 점 — 원본 소스의 출처

**기존에 만들어 실행한 `codex-session-probe` v0.1.0 소스가 정식 이관의 출발점이다.** 이 이관 패키지는 그 소스를 다시 내보낸 것이 아니라, 이전 채팅에서 합의한 요구사항과 실기기 검증 내용을 **문서·도식·참고 코드로 재구성한 것**이다.

이전 프로토타입 다운로드 링크(원본 Rust 소스 및 Windows EXE 포함):  
[**codex-session-probe-v0.1.0-windows-x64.zip (기존 Library 파일)**](https://chatgpt.com/library?file_id=libfile_fde3_f-411f97a9b0c4819182d04b0359c85829_be424e8ee3648191811753b867445740&account_id=personal)

이 링크의 ZIP은 이관 패키지에 **포함되지 않았다**. 현재 작성 환경에서는 이전 Library ZIP의 원본 바이트를 다시 열어 검증할 수 없기 때문이다. 사용자 PC의 `C:\Users\natha\Downloads\codex-session-probe` 아래에 이미 압축 해제한 `Cargo.toml`, `Cargo.lock`, `src/`가 있다면 그것을 사용한다. `reference/status_mapping.rs`는 **새롭게 정리한 예시 소스**이며 원본 파일이라고 주장하지 않는다.

## 1. 이 패키지에 포함된 내용

| 위치 | 용도 |
|---|---|
| `docs/PROJECT_HANDOFF.md` | 문제의 출발점, 요구사항, 결정·검증·미해결 이슈를 통합한 핵심 문서 |
| `docs/REQUIREMENTS.md` | 기능/비기능 요구사항과 범위 |
| `docs/PROTOCOL_AND_STATUS.md` | 데몬 API, `codex agents` Status 정확한 매핑 및 안전성 |
| `docs/IMPLEMENTATION_PLAN.md` | Rust CLI 프로토타입에서 TUI로 확장하는 단계별 계획 |
| `docs/TEST_PLAN.md` | Windows 실기기·모의 서버 검증 시나리오 |
| `docs/CODEX_PROMPT.md` | 새 Codex CLI 세션에 그대로 붙일 첫 작업 지시 |
| `AGENTS.md` | Codex 개발 세션의 지속 규칙 |
| `reference/status_mapping.rs` | 공식 상태 규칙을 반영한 **독립형 참고 Rust 코드** (미빌드) |
| `diagrams/architecture.png` | 요청한 그림 1장 — 기존 설계를 재작성한 아키텍처 이미지 |
| `diagrams/architecture.mmd` | 그림의 편집 가능한 Mermaid 텍스트 버전 |
| `diagrams/architecture.svg`, `.dot` | 편집/렌더용 Graphviz 버전 |
| `scripts/merge_handoff.ps1` | 사용자의 기존 Rust repo에 문서만 안전하게 복사하는 스크립트 |
| `scripts/export_combined_project.ps1` | 로컬의 **진짜 원본 Rust 소스 + 문서**를 하나의 ZIP으로 다시 묶기(선택) |

## 2. 내 PC에서 정식 프로젝트로 이관

1. **기존 소스 확인:** `C:\Users\natha\Downloads\codex-session-probe\Cargo.toml`와 `src/` 존재 여부를 확인한다.
2. **이관 ZIP 해제:** 예) `C:\Users\natha\Downloads\CodexSessionMonitor-Handoff`.
3. 기존 프로젝트 폴더로 문서만 가져온다(원본 소스 덮어쓰기 금지):

```powershell
cd "C:\Users\natha\Downloads\CodexSessionMonitor-Handoff"
.\scripts\merge_handoff.ps1 -RepoPath "C:\Users\natha\Downloads\codex-session-probe"
```

4. 기존 Rust 프로젝트 폴더에서 Codex CLI를 실행한다:

```powershell
cd "C:\Users\natha\Downloads\codex-session-probe"
codex
```

5. 새 세션에 [`docs/CODEX_PROMPT.md`](docs/CODEX_PROMPT.md)의 내용을 전달한다. 이 문서를 먼저 읽고 **코드 구조 파악 → API 검증 → 단계별 TUI 구현**을 시작하게 한다.

기존 파일과 이름이 겹치면 병합 스크립트는 기본적으로 **덮어쓰지 않고 건너뛴다**. 우선 문서와 프로젝트 소스를 나란히 보존하는 것이 목적이다.

**진짜 Rust 원본 코드까지 포함한 통합 ZIP**이 필요하면, 문서를 합친 후 이관 패키지의 폴더에서 다음을 실행한다. 스크립트는 `src/`, `Cargo.toml`, `tests/`, 문서를 모아서 새 ZIP을 만들며 기존 프로젝트를 바꾸지 않는다.

```powershell
.\scripts\export_combined_project.ps1 -RepoPath "C:\Users\natha\Downloads\codex-session-probe"
```

출력: `C:\Users\natha\Downloads\CodexSessionMonitor-Project.zip`. 기존 파일이 있으면 덮어쓰지 않고 종료한다.

## 3. 이미 확인된 사실

```text
.\codex-session-probe.exe info
Endpoint: unix://C:\Users\natha\.codex\app-server-control\app-server-control.sock
Daemon version: 0.167.0
Platform: windows / windows
Connected. No session list requested.

.\codex-session-probe.exe list --range today
0 session(s) | scope=Stored | range=Today | timezone=Asia/Seoul

.\codex-session-probe.exe list --scope loaded
2 session(s) | scope=Loaded | range=All | timezone=Asia/Seoul
2026-11-11T10:04:32  idle
2026-11-11T10:02:24  active  repro-service 빌드·SEP 테스트
```

**실기기에서 데몬 연결과 `loaded` 세션·상태 조회는 성공**했다. `stored` 목록이 0개였던 이유, 변경 이벤트의 안정성, 선택 JSON 저장, 완성 TUI 동작은 **아직 실기기 검증을 완료하지 않았다**.

## 4. 구현에서 절대 지켜야 할 경계

- 뷰어는 기존 로컬 데몬에 **연결**한다. 새로운 데몬을 실행하거나 죽이지 않는다.
- Codex 로컬 DB, `.codex` 설정/메모리/rollout 파일을 **직접 수정하지 않는다**. 가능하면 직접 열지도 않는다.
- 세션 생성·재개·삭제·중단·입력 등의 **변경 API를 호출하지 않는다**.
- 사용자 선택 목록은 **뷰어 자체 JSON 파일**에만 저장한다.
- 서버 조회 API가 내부적으로 DB·파일을 읽거나 유지보수를 할 수 있다. 그러므로 단순히 “read라는 이름이니 절대 부작용 없음”이라고 단정하지 않고 검증한다.
- 자동 감지한 새 세션은 **선택 후보에만 추가**하고 모니터링 화면에는 자동 추가하지 않는다.

## 5. 참고할 공식 자료

버그 추적과 재발 시 조사 절차는 [트러블슈팅 기록](docs/troubleshooting/README.md)을 참고하세요.

- [Codex App Server 문서](https://learn.chatgpt.com/docs/app-server)
- [OpenAI Codex Rust 저장소](https://github.com/openai/codex/tree/rust-v0.167.0/codex-rs)
- [`agents_overview_view.rs` (0.167.0): Status 매핑](https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/tui/src/app/agents_overview_view.rs)
- [`agents_overview_threads.rs` (0.167.0): loaded/list + read 흐름](https://github.com/openai/codex/blob/rust-v0.167.0/codex-rs/tui/src/app/agents_overview_threads.rs)
- [App-server의 `useStateDbOnly` 등 조회 정책](https://github.com/openai/codex/blob/main/codex-rs/app-server/README.md)

이 문서는 별도 모델이나 새 채팅에서 **문맥을 넘기기 위한 기록**이며, 테스트하지 않은 것을 완료로 표시하지 않는다.

## 모델·effort와 대화 조회

Enter 상세에서 세션 Model/Effort를 확인합니다. 현재 세션 설정이며 요청별 실제 실행 모델을 뜻하지 않습니다. Inactive는 최근 저장 설정으로 표시합니다.

Model/Effort는 상세 아래 별도 줄에 표시합니다. Effort 값의 색상은 `low` 흰색 → `medium` 녹색 → `high` 노랑 → `xhigh` 주황(RGB 255,165,0) → `max` 진한 주황(RGB 255,95,0) → `ultra` 밝은 보라색입니다. 미제공·알 수 없는 값은 기본색을 사용하며, 창이 좁아 줄바꿈되어도 색상과 들여쓰기를 유지합니다.

GPT-6.3 Astra의 `persistent`는 한 요청 안에서 검증과 재시도를 이어가는 장시간 작업 모드입니다. `max`보다 더 오래 작업할 수 있으며 Responses API에서는 요청당 최대 24시간을 지원합니다. 모니터는 `persistent`를 밝은 청록색(`#2DD4BF`)으로 표시합니다. [Codex 장시간 작업 안내](https://learn.chatgpt.com/docs/long-running-work), [Responses API 가이드](https://developers.openai.com/api/docs/guides/persistent-reasoning)

![기존 Effort 색상 비교](docs/assets/effort-colors.png)

ANSI 색상 견본은 예시이며 실제 색조는 터미널 테마에 따릅니다. xhigh/max의 RGB 값은 각각 별도로 지정합니다.

현재 행에서 `c/ㅊ`로 읽기 전용 대화를 엽니다. 사용자 입력과 Codex의 진행 설명·답변을 표시합니다. `q/ㅂ` 또는 `Esc`는 원래 목록으로 복귀하며, 그 아래 펼쳐 두었던 상세는 유지합니다. 방향키/PgUp/PgDn 스크롤, `n/ㅜ` 이전 대화 페이지, `p/ㅔ` 복귀, `r/ㄱ` 최신 페이지 갱신입니다. 대화는 자동 갱신하지 않으며 마지막 조회 시각을 KST로 표시합니다. 도구 결과는 제외하고 첨부는 표시만 합니다. 본문은 저장/로그하지 않습니다.

이름 변경·메시지 전송·도구 기록 확장 가능성과 검증 범위는 [기능 조사 보고서](docs/FEATURE_FEASIBILITY_REPORT.md)를 참고하세요.

대화 화면 오른쪽에 세로 스크롤바, 하단에 현재 줄 범위/전체 표시 줄 수와 진행률을 표시합니다. 줄 수는 현재 창 폭에서 실제 줄바꿈된 결과를 사용하며, 끝을 넘는 스크롤과 창 크기 변경 시 위치를 제한합니다. 스크롤바는 위치 표시용이며 키보드 스크롤을 사용합니다. API의 20턴 이력 묶음과 화면 스크롤은 별개입니다.


### 대기·진행 추가 정보

세션 아래의 추가 정보 행에서 승인·질문 대기, 진행 중인 명령·MCP·도구·하위 작업과 서버 전송 큐를 확인합니다. `Enter` 상세에는 질문과 선택지, 출처·확인 시각·부분 조회·오류를 표시합니다. 상세가 화면보다 길면 `PgUp/PgDn`으로 넘깁니다. 여러 사유는 함께 유지하며 좁은 화면에서는 `외 N개`로 줄입니다. 기존 Status는 그대로입니다.

추가 정보에는 수신한 내용을 짧게 붙입니다. 예를 들면 `목표 상태: 진행 중 · 문서 통합…`, `질문 기록 · 답변 미확인 (1개): 어느 방향으로 진행할까요?`, `명령 실행 1: cargo test --locked`처럼 표시합니다. 긴 내용은 `…`로 줄이고 Enter 상세에서 더 볼 수 있습니다. 목표의 일시 정지·막힘·한도 도달·완료, 재시도 사유, hook/자동 심사 내용, MCP 서버·도구 이름과 파일 경로도 수신한 범위에서 보여 줍니다. 승인이나 질문 본문을 받지 못한 경우에는 원래 CLI에서 내용을 확인하도록 안내합니다.

`질문 대기 중`은 서버의 입력 대기 플래그가 있을 때 표시합니다. 플래그 없이 진행 중인 턴에 답변과 매칭되지 않은 질문 기록만 있으면 `질문 기록 · 답변 미확인`으로 표시합니다. 질문창이 남아 있어도 작업이 계속될 수 있으며, 이 기록만으로 CLI의 현재 대기·건너뛰기·만료 여부를 확정할 수 없습니다. 답변 기록을 받으면 다음 정상 갱신에서 해당 질문을 현재 목록과 상세에서 제거합니다. 여러 질문 중 답변하지 않은 질문은 계속 표시합니다. `c` 대화 화면의 과거 기록은 유지합니다. 전송 전 로컬 큐도 확인할 수 없습니다. 한 주기 최대 300개 항목을 읽으므로 부분 조회는 전체 개수나 대기 없음을 보장하지 않습니다.

추가 조회는 별도 worker 두 개가 수행하며 상태 조회/키 입력을 막지 않습니다. 항목 조회는 완료 후 10초, 호환 이력과 서버 큐는 30초 간격입니다. `r`로 갱신할 수 있습니다. 정보가 오래되거나 조회에 실패하면 현재 대기로 재사용하지 않습니다. 하단 조회 범위와 상세의 미확인 안내를 함께 확인하세요.

계획 실행 선택창과 CLI 내부 입력 큐는 조회할 수 없습니다. 서버 큐는 별도 큐입니다. 재시도·동기 hook·자동 심사·안전 처리·인증·목표·MCP 준비·작업환경 연결 정보는 알림을 실제 받은 경우에만 표시하며, 읽기 연결에 모든 이벤트가 전달된다는 보장은 없습니다. 답변·승인·재개·중단 기능은 포함하지 않습니다.


세션 제목 옆의 Model 열에는 `Sol ●`, `Astra ●`처럼 모델 계열과 effort 색점만 정렬해 표시합니다. 색점은 low 흰색, medium 초록, high 노랑, xhigh/max 서로 다른 주황, ultra 보라, persistent 청록입니다. 정확한 모델명/effort는 Enter 상세에 유지합니다. 값 누락은 `—`, 조회 불가·갱신 지연은 `?`로 표시합니다. 제목 공간이 부족하면 Model 열을 숨깁니다. 서버가 알려준 세션 설정이며 개별 요청의 실행 정보는 아닙니다.

### 선택 목록과 갱신

선택 화면에서는 Loaded에서 사라진 기존 선택도 표시합니다. 해당 행의 Space로 선택을 해제할 수 있으며 모니터 화면의 선택 편집 잠금은 유지됩니다. 조회 중 목록의 r 또는 Tab/Esc로 요청한 갱신은 한 건으로 합쳐 완료 직후 실행합니다. 선택은 실행 중 메모리에서만 유지합니다.

하단 전환 안내 보완: 미니 하단은 `Tab 선택  g 그룹 전환  ? 도움말`, 선택 하단은 `Tab 미니 모니터링  g 그룹 전환  ? 도움말`이다. 선택 화면 상단의 긴 Tab 전환 문구는 제거하고 모드·기간·선택 수·화면 밖 선택 수는 유지한다. 키 처리/API/저장 정책은 동일하다.

미니 최종 표시 변경: 상단 테두리는 선택 수 대신 기존 주간 한도 표시(막대·남은 비율·초기화 날짜, 복수 버킷 포함)를 사용한다. 미수신·오류는 기존 한도 안내를 유지한다. Tab/g/? 안내는 하단 테두리에 표시하며 오류 안내는 별도 유지한다. 이전 선택 수/외부 하단 안내 설명보다 우선한다.
