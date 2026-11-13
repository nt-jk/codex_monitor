//! 화면에 표시할 한국어·영어 문구를 한곳에서 선택합니다.
//! 언어 변경은 표시 문구에만 적용하며 RPC 필드·선택 JSON·공식 Status 이름은 유지합니다.

//! Add future languages here; wire values, JSON and diagnostic events stay stable.
use crate::model::{Range, Thread};
use clap::ValueEnum;

/// 실행 옵션으로 고르는 표시 언어입니다. 선택 JSON에는 저장하지 않습니다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum Language {
    #[default]
    Kor,
    Eng,
}
impl Language {
    /// 문구 키에 대응하는 한국어/영어 문자열을 반환합니다.
    /// Text enum을 match로 모두 처리하므로 키를 추가하면 빠진 번역을 컴파일 단계에서 찾을 수 있습니다.
    /// 반환형의 `'static`은 코드 안 문자열이 프로그램 실행 내내 유효하다는 뜻입니다.
    pub fn text(self, key: Text) -> &'static str {
        let (ko, en) = match key {
            Text::About => (
                "선택한 Codex 세션의 상태를 읽기 전용으로 모니터링합니다.",
                "Read-only monitor for selected Codex sessions.",
            ),
            Text::Select => ("세션 선택", "Session selection"),
            Text::Monitor => ("모니터링", "Monitoring"),
            Text::ToMonitor => ("모니터링으로 전환", "Switch to monitoring"),
            Text::ToSelection => ("세션 선택으로 전환", "Change session selection"),
            Text::Selected => ("선택", "selected"),
            Text::Target => ("대상", "Pick"),
            Text::LockedTargets => ("대상 고정 · Tab으로 변경", "Targets locked · Tab to edit"),
            Text::SelectionLocked => (
                "선택 변경 잠금: Space / f 사용 안 함 · Tab으로 세션 선택 화면에서 변경",
                "Selection locked: Space / f disabled · Press Tab to edit selection",
            ),
            Text::Outside => ("화면 밖 선택", "outside view"),
            Text::Refreshing => ("갱신 중", "refreshing"),
            Text::Missing => ("정보 조회 불가", "Metadata unavailable"),
            Text::Unavailable => ("조회 불가", "Unavailable"),
            Text::Stale => ("갱신 지연", "Stale"),
            Text::Never => ("미확인", "never"),
            Text::Status => ("상태", "Status"),
            Text::Title => ("제목", "Title"),
            Text::Id => ("Thread ID", "Thread ID"),
            Text::Checked => ("갱신", "Updated"),
            Text::Detail => ("상세", "Detail"),
            Text::Empty => ("표시할 세션이 없습니다", "No threads in this view"),
            Text::Threads => ("세션", "Threads"),
            Text::GroupingOn => ("그룹 보기: 켜짐 · g/ㅎ 전환", "Grouping: ON · g toggle"),
            Text::GroupingOff => ("그룹 보기: 꺼짐 · g/ㅎ 전환", "Grouping: OFF · g toggle"),
            Text::MainSession => ("메인", "Main"),
            Text::SubSession => ("하위", "Sub"),
            Text::UnknownSession => ("구분 미상", "Unknown"),
            Text::SelectionGuide => (
                "[ ] 제외  [✓] 대상 | Space 선택  Tab 모니터  Enter 상세 ▶/▼",
                "[ ] excluded  [✓] monitored | Space: select  Tab: monitor  Enter: details ▶/▼",
            ),
            Text::MonitorGuide => (
                "선택한 세션만 표시합니다. Enter 상세 ▶/▼  Tab 대상 변경",
                "Selected sessions only. Enter: details ▶/▼  Tab: change selection",
            ),
            Text::ChooseFirst => (
                "선택한 세션이 없습니다. Space로 하나 이상 선택한 뒤 Tab을 누르세요.",
                "No sessions selected. Select at least one with Space, then press Tab.",
            ),
            Text::EditSelection => (
                "모니터링 중에는 선택을 변경할 수 없습니다. Tab → 세션 선택 → Space로 변경하세요.",
                "Selection is locked while monitoring. Press Tab, then Space to edit selection.",
            ),
            Text::Keys => (
                "[ ] 제외  [✓] 대상  |  Space 선택/해제  Enter 상세  c/ㅊ 대화  Esc 접기\n↑/↓ 이동  ←/→ 접기/펼치기  g/ㅎ 그룹  f/ㄹ 기간  r/ㄱ 갱신  q/ㅂ 닫기/종료",
                "[ ] excluded  [✓] monitored  |  Space select/deselect  Enter details  c conversation  Esc fold\n↑/↓ move  ←/→ fold/unfold  g grouping  f dates  r refresh  q close/quit",
            ),
            Text::MonitorKeys => (
                "Tab 대상 변경  Enter 상세  c/ㅊ 대화  Esc 접기/돌아가기\n↑/↓ 이동  ←/→ 접기/펼치기  g/ㅎ 그룹  r/ㄱ 갱신  q/ㅂ 닫기/종료",
                "Tab selection  Enter details  c conversation  Esc fold/back\n↑/↓ move  ←/→ fold/unfold  g grouping  r refresh  q close/quit",
            ),
            Text::ConversationKeys => (
                "q/ㅂ · Esc 돌아가기 | ↑/↓ PgUp/PgDn 스크롤 | n/ㅜ 이전 대화 p/ㅔ 복귀 | r/ㄱ 최신 갱신 | Ctrl+C 앱 종료",
                "q / Esc back | arrows/PgUp/PgDn scroll | n older p newer | r latest | Ctrl+C quit app",
            ),
            Text::Autosave => (
                "선택 변경 사항은 자동 저장됩니다.",
                "Selection changes are saved automatically.",
            ),
            Text::Polling => (
                "조회 완료 후 5초 간격 갱신. Loaded는 터미널 창 목록이 아닙니다.",
                "Read-only metadata polling every 5s. Loaded threads are not terminal windows.",
            ),
            Text::Logs => ("로그: 실행 파일 폴더/logs", "Logs: executable folder/logs"),
            Text::SaveFailed => ("저장 실패 (메모리에만 유지)", "SAVE FAILED (memory only)"),
            Text::LoadFailed => ("선택 파일을 읽을 수 없습니다", "Cannot load selection file"),
            Text::Terminal => (
                "TUI는 대화형 터미널이 필요합니다. 비대화형 환경에서는 info 또는 list를 사용하세요.",
                "TUI needs an interactive terminal; use info or list for noninteractive output",
            ),
            Text::Endpoint => ("연결 주소", "Endpoint"),
            Text::Connected => (
                "연결됨. 세션 목록은 요청하지 않았습니다.",
                "Connected. No session list requested.",
            ),
            Text::Count => ("개 세션", "session(s)"),
            Text::Scope => ("범위", "scope"),
            Text::Range => ("기간", "range"),
            Text::Timezone => ("시간대", "timezone"),
            Text::UnknownDate => ("날짜 미상", "Unknown date"),
            Text::StoredEmpty => (
                "Stored 결과가 비어 있습니다. Loaded가 비었다는 뜻은 아니며 과거 Stored 0 vs Loaded 2 원인은 미해결입니다.",
                "Stored result is empty. This does not imply Loaded is empty; Stored 0 vs Loaded 2 remains unresolved.",
            ),
            Text::Partial => ("일부 세션 정보 조회 실패", "Partial metadata read failure"),
            Text::LogFailed => ("로그 저장 중지", "LOGGING DISABLED"),
            Text::Weekly => ("주간 한도", "Weekly limit"),
            Text::Remaining => ("남음", "remaining"),
            Text::Resets => ("초기화", "resets"),
            Text::NotProvided => ("미제공", "not provided"),
            Text::Loading => ("조회 중", "loading"),
            Text::ContextWindow => ("컨텍스트 한도", "Context window"),
            Text::TokenNotReceived => (
                "정보 없음 (토큰 알림/세션 기록 확인 불가)",
                "Unavailable (no token snapshot)",
            ),
            Text::LastRequestTokens => ("최근 요청 토큰", "Last request tokens"),
            Text::Input => ("입력", "input"),
            Text::Output => ("출력", "output"),
            Text::Total => ("합계", "total"),
            Text::Received => ("마지막 수신", "last received"),
            Text::Recorded => ("기록 시각", "recorded"),
            Text::FromSessionLog => (
                "출처: 세션 기록 (읽기 전용)",
                "Source: session log (read-only)",
            ),
            Text::MoreUsage => (
                "나머지 한도는 터미널 높이를 늘려 확인하세요.",
                "Increase terminal height to see more quota details.",
            ),
        };
        match self {
            Self::Kor => ko,
            Self::Eng => en,
        }
    }
    /// 기간의 한국어 이름을 반환하고 영어에서는 공통 Range::label을 사용합니다.
    pub fn range(self, range: Range) -> &'static str {
        match (self, range) {
            (Self::Kor, Range::Today) => "오늘",
            (Self::Kor, Range::Week) => "최근 7일",
            (Self::Kor, Range::Month) => "최근 1개월",
            (Self::Kor, Range::All) => "전체",
            _ => range.label(),
        }
    }
    /// Thread의 대기 사유만 번역합니다. Working 등 공식 상태 이름은 번역하지 않습니다.
    pub fn waiting(self, thread: &Thread) -> &'static str {
        match (self, thread.waiting_reason()) {
            (Self::Kor, "Approval") => "승인 대기",
            (Self::Kor, "User input") => "사용자 입력 대기",
            (_, reason) => reason,
        }
    }
    /// 로깅 중지라는 고정 접두어만 번역하고 OS/내부 오류 상세는 원문으로 유지합니다.
    pub fn log_error(self, error: &str) -> String {
        error.replacen("LOGGING DISABLED", self.text(Text::LogFailed), 1)
    }
}
/// 문자열 자체 대신 사용하는 문구 식별자입니다. 실제 번역은 Language::text에 모읍니다.
#[derive(Clone, Copy)]
pub enum Text {
    About,
    Select,
    Monitor,
    ToMonitor,
    ToSelection,
    Selected,
    Target,
    LockedTargets,
    SelectionLocked,
    Outside,
    Refreshing,
    Missing,
    Unavailable,
    Stale,
    Never,
    Status,
    Title,
    Id,
    Checked,
    Detail,
    Empty,
    Threads,
    GroupingOn,
    GroupingOff,
    MainSession,
    SubSession,
    UnknownSession,
    Keys,
    MonitorKeys,
    ConversationKeys,
    SelectionGuide,
    MonitorGuide,
    ChooseFirst,
    EditSelection,
    Autosave,
    Polling,
    Logs,
    SaveFailed,
    LoadFailed,
    Terminal,
    Endpoint,
    Connected,
    Count,
    Scope,
    Range,
    Timezone,
    UnknownDate,
    StoredEmpty,
    Partial,
    LogFailed,
    Weekly,
    Remaining,
    Resets,
    NotProvided,
    Loading,
    ContextWindow,
    TokenNotReceived,
    LastRequestTokens,
    Input,
    Output,
    Total,
    Received,
    Recorded,
    FromSessionLog,
    MoreUsage,
}
