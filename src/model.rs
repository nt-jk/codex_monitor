//! 서버의 Thread/Status 자료형과 화면 상태·KST 날짜 필터의 공통 규칙입니다.
//! Serde는 JSON 필드와 Rust 필드를 연결하고, 이 모듈의 계산 함수들은 네트워크/파일을 변경하지 않습니다.

use chrono::{DateTime, Days, FixedOffset, Months, TimeZone, Utc};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::borrow::Cow;

/// 이 앱의 날짜 계산에 쓰는 KST(UTC+9) 고정 시차를 반환합니다.
/// 여기서 unwrap은 유효 범위가 확정된 9시간 상수에만 사용합니다.
pub fn seoul() -> FixedOffset {
    FixedOffset::east_opt(9 * 3600).unwrap()
}

/// 기간 선택지입니다. serde 이름은 저장 JSON, value 이름은 CLI 인수에 사용됩니다.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, ValueEnum, PartialEq, Eq)]
pub enum Range {
    #[serde(rename = "today")]
    Today,
    #[value(name = "7d")]
    #[serde(rename = "7d")]
    Week,
    #[value(name = "1mo")]
    #[serde(rename = "1mo")]
    Month,
    #[default]
    #[serde(rename = "all")]
    All,
}

impl Range {
    /// 기간의 공통 영문 표기를 반환합니다. `&'static str`은 프로그램 내내 유효한 문자열 참조입니다.
    pub fn label(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Week => "7d",
            Self::Month => "1mo",
            Self::All => "All",
        }
    }
    /// 기간을 오늘 → 7일 → 1개월 → 전체 순서로 순환시킵니다. 선택된 ID에는 영향을 주지 않습니다.
    pub fn next(self) -> Self {
        match self {
            Self::Today => Self::Week,
            Self::Week => Self::Month,
            Self::Month => Self::All,
            Self::All => Self::Today,
        }
    }
    /// 생성 시각이 KST 달력 기준 기간 안에 있는지 검사합니다. All은 날짜 제한 없이 허용합니다.
    /// 최근 7일은 오늘 포함 7개 날짜이며, 한 달 전 날짜는 월말·윤년 달력 규칙으로 계산합니다.
    pub fn contains(self, created_at: i64, now: DateTime<Utc>) -> bool {
        if self == Self::All {
            return true;
        }
        // UTC 시각을 먼저 KST 날짜로 바꿔 PC의 현지 시간대 설정과 분리합니다.
        let today = now.with_timezone(&seoul()).date_naive();
        let start = match self {
            Self::Today => today,
            Self::Week => today.checked_sub_days(Days::new(6)).unwrap(),
            Self::Month => today.checked_sub_months(Months::new(1)).unwrap(),
            Self::All => unreachable!(),
        };
        let start = seoul()
            .from_local_datetime(&start.and_hms_opt(0, 0, 0).unwrap())
            .unwrap()
            .timestamp();
        created_at >= start && created_at <= now.timestamp()
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
// JSON의 type 필드로 enum 종류를 고르고, 이름은 notLoaded처럼 camelCase로 대응합니다.
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Status {
    NotLoaded,
    Idle,
    SystemError,
    Active {
        #[serde(rename = "activeFlags")]
        active_flags: Vec<String>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    // Thread는 대화/작업 ID로 식별하며 운영체제 스레드나 PID를 담는 구조체가 아닙니다.
    pub id: String,
    // 서버가 알려 준 세션 설정입니다. 개별 요청에서 실제 실행한 모델을 추적하는 값은 아닙니다.
    // Option과 default는 누락/null을 None으로 받으며 skip_serializing은 기존 CLI JSON 출력을 유지합니다.
    #[serde(default, skip_serializing)]
    pub model: Option<String>,
    // rename_all에 따라 JSON의 reasoningEffort와 연결됩니다. 새 단계도 수용하도록 문자열로 보관합니다.
    // 이 필드를 읽거나 화면에서 색을 고르는 일은 Codex의 설정을 변경하지 않습니다.
    #[serde(default, skip_serializing)]
    pub reasoning_effort: Option<String>,
    pub created_at: i64,
    #[serde(default, skip_serializing)]
    pub(crate) updated_at: Option<i64>,
    pub status: Status,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub preview: String,
    #[serde(default)]
    pub cwd: String,
    #[serde(default, alias = "parent_thread_id")]
    pub parent_thread_id: Option<String>,
    #[serde(default)]
    pub source: Value,
    // Needed only for the read-only context fallback; preserve existing CLI JSON.
    // skip_serializing은 JSON 입력으로는 받되 CLI JSON 출력에는 넣지 않는다는 뜻입니다.
    #[serde(default, rename = "path", skip_serializing)]
    pub rollout_path: Option<std::path::PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WaitReason {
    Approval,
    UserInput,
}

impl Thread {
    pub(crate) fn is_exec(&self) -> bool {
        self.source == "exec"
    }

    /// 제목이 없으면 서버의 서브에이전트 식별 정보, 마지막으로 Thread ID를 표시합니다.
    /// 표시만 계산하며 원본 메타데이터와 CLI JSON은 바꾸지 않습니다.
    pub fn title(&self) -> Cow<'_, str> {
        if let Some(title) = self.name.as_deref().filter(|s| !s.trim().is_empty()) {
            return Cow::Borrowed(title);
        }
        if !self.preview.trim().is_empty() {
            return Cow::Borrowed(&self.preview);
        }
        let spawn = &self.source["subAgent"]["thread_spawn"];
        let field = |key| spawn[key].as_str().map(str::trim).filter(|s| !s.is_empty());
        let nickname = field("agent_nickname");
        let task = field("agent_path").and_then(|path| path.rsplit('/').find(|s| !s.is_empty()));
        match (nickname, task) {
            (Some(name), Some(task)) => Cow::Owned(format!("{name} · {task}")),
            (Some(name), None) => Cow::Borrowed(name),
            (None, Some(task)) => Cow::Borrowed(task),
            (None, None) => Cow::Borrowed(&self.id),
        }
    }
    /// 최상위 parentThreadId 또는 실제 수신한 source 내 부모 ID를 읽습니다.
    pub fn parent_id(&self) -> Option<&str> {
        self.parent_thread_id
            .as_deref()
            .or_else(|| self.source["subAgent"]["thread_spawn"]["parent_thread_id"].as_str())
            .filter(|id| !id.trim().is_empty() && *id != self.id)
    }

    /// 부모 Thread ID 또는 source의 서브에이전트 표현으로 자식 작업 여부를 판별합니다.
    /// 운영체제 프로세스의 부모 PID와는 관계없는 대화 메타데이터입니다.
    pub fn is_subagent(&self) -> bool {
        self.parent_thread_id.is_some()
            || self.source.get("subAgent").is_some()
            || self.source.get("subagent").is_some()
            || matches!(self.source.as_str(), Some("subAgent" | "subagent"))
    }
    /// 공식 상태, CLI의 대표 사유와 UI의 복수 대기 표시가 같은 판정 순서를 사용합니다.
    pub(crate) fn waits(&self) -> impl Iterator<Item = WaitReason> {
        let flags = match &self.status {
            Status::Active { active_flags } => active_flags.as_slice(),
            _ => &[],
        };
        [
            ("waitingOnApproval", WaitReason::Approval),
            ("waitingOnUserInput", WaitReason::UserInput),
        ]
        .into_iter()
        .filter_map(move |(flag, reason)| flags.iter().any(|s| s == flag).then_some(reason))
    }

    /// 원시 상태를 0.167.0 기준 공식 화면 이름으로 바꿉니다.
    /// 대기 플래그를 일반 active보다 먼저 검사하고, 서브에이전트의 systemError는 Inactive로 표시합니다.
    pub fn label(&self) -> &'static str {
        match &self.status {
            Status::Active { .. } if self.waits().next().is_some() => "Needs input",
            Status::Active { .. } => "Working",
            Status::Idle => "Ready",
            Status::SystemError if !self.is_subagent() => "Error",
            Status::SystemError | Status::NotLoaded => "Inactive",
            Status::Unknown => "Unknown",
        }
    }
    /// active의 대기 플래그에서 승인/입력 사유를 고릅니다. 둘 다 있으면 승인을 우선합니다.
    /// 대기가 아니면 빈 문자열을 반환하며 공식 상태 이름은 label이 담당합니다.
    pub fn waiting_reason(&self) -> &'static str {
        match self.waits().next() {
            Some(WaitReason::Approval) => "Approval",
            Some(WaitReason::UserInput) => "User input",
            None => "",
        }
    }
}

/// 표시 문자열의 제어 문자를 공백으로 바꿉니다.
/// 터미널 제어 문자 정리용이며 HTML 이스케이프나 개인정보 익명화 기능은 아닙니다.
pub fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn missing_titles_use_agent_identity_without_changing_metadata() {
        let mut thread: Thread = serde_json::from_value(json!({
            "id":"mock-untitled", "createdAt":0, "status":{"type":"idle"},
            "source":{"subAgent":{"thread_spawn":{
                "agent_nickname":"Ada", "agent_path":"/root/한글_검토"
            }}}
        }))
        .unwrap();
        let original = serde_json::to_value(&thread).unwrap();
        assert_eq!(thread.title(), "Ada · 한글_검토");
        assert_eq!(serde_json::to_value(&thread).unwrap(), original);
        thread.preview = "기존 미리보기".into();
        assert_eq!(thread.title(), "기존 미리보기");
        thread.name = Some("기존 제목".into());
        assert_eq!(thread.title(), "기존 제목");
        thread.name = Some(" \t".into());
        thread.preview = " \n".into();
        assert_eq!(thread.title(), "Ada · 한글_검토");
        thread.source["subAgent"]["thread_spawn"]["agent_nickname"] = json!(null);
        assert_eq!(thread.title(), "한글_검토");
        thread.source["subAgent"]["thread_spawn"]["agent_path"] = json!(42);
        assert_eq!(thread.title(), "mock-untitled");
        thread.source["subAgent"]["thread_spawn"]["agent_nickname"] = json!("Ada");
        assert_eq!(thread.title(), "Ada");
        thread.source = json!("cli");
        assert_eq!(thread.title(), "mock-untitled");
    }
    #[test]
    /// 공식 상태 조합과 알 수 없는 미래 상태의 Unknown 처리를 검증합니다.
    fn official_status_mapping_and_unknown() {
        for (status, source, expected) in [
            (json!({"type":"idle"}), json!("cli"), "Ready"),
            (json!({"type":"notLoaded"}), json!("cli"), "Inactive"),
            (json!({"type":"systemError"}), json!("cli"), "Error"),
            (
                json!({"type":"systemError"}),
                json!({"subAgent":{}}),
                "Inactive",
            ),
            (
                json!({"type":"active","activeFlags":[]}),
                json!("cli"),
                "Working",
            ),
            (
                json!({"type":"active","activeFlags":["waitingOnApproval"]}),
                json!("cli"),
                "Needs input",
            ),
            (
                json!({"type":"active","activeFlags":["waitingOnUserInput"]}),
                json!("cli"),
                "Needs input",
            ),
            (json!({"type":"futureState"}), json!("cli"), "Unknown"),
        ] {
            let thread: Thread = serde_json::from_value(
                json!({"id":"test", "createdAt":0,"status":status,"source":source}),
            )
            .unwrap();
            assert_eq!(thread.label(), expected);
        }
    }
    #[test]
    fn simultaneous_waits_are_deduplicated_with_approval_first() {
        let thread: Thread = serde_json::from_value(json!({
            "id":"t","createdAt":0,"status":{"type":"active","activeFlags":[
                "waitingOnUserInput", "futureFlag", "waitingOnApproval", "waitingOnUserInput"
            ]}
        }))
        .unwrap();
        assert_eq!(
            thread.waits().collect::<Vec<_>>(),
            [WaitReason::Approval, WaitReason::UserInput]
        );
        assert_eq!(thread.waiting_reason(), "Approval");
        assert_eq!(thread.label(), "Needs input");
    }

    #[test]
    /// KST 자정·연말·월말·윤년의 필터 시작 경계와 미래 시각 제외를 검증합니다.
    fn calendar_boundaries_in_seoul() {
        for (now, range, first) in [
            (
                "2026-11-11T00:00:00+09:00",
                Range::Today,
                "2026-11-11T00:00:00+09:00",
            ),
            (
                "2026-01-02T12:00:00+09:00",
                Range::Week,
                "2025-12-27T00:00:00+09:00",
            ),
            (
                "2026-03-31T12:00:00+09:00",
                Range::Month,
                "2026-02-28T00:00:00+09:00",
            ),
            (
                "2024-03-31T12:00:00+09:00",
                Range::Month,
                "2024-02-29T00:00:00+09:00",
            ),
        ] {
            let now = DateTime::parse_from_rfc3339(now)
                .unwrap()
                .with_timezone(&Utc);
            let first = DateTime::parse_from_rfc3339(first).unwrap().timestamp();
            assert!(range.contains(first, now));
            assert!(!range.contains(first - 1, now));
            assert!(!range.contains(now.timestamp() + 1, now));
        }
    }
}
