//! 프로토콜 상태 해석을 읽어 보기 위한 독립 예제입니다.
//! Cargo 모듈 트리에 연결되어 있지 않으므로 이 파일의 테스트는 별도 rustc --test 실행이 필요합니다.

//! Reference-only mapping reconstructed from Codex 0.167.0 `agents_overview_view.rs`.
//! This file is NEW reference code, NOT the original codex-session-probe source.
//! No external Rust crates are required. Integrate with actual protocol types
//! in the existing project instead of duplicating these types in production.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActiveFlag {
    WaitingOnApproval,
    WaitingOnUserInput,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ThreadStatus {
    NotLoaded,
    Idle,
    SystemError,
    Active { active_flags: Vec<ActiveFlag> },
}

/// Returns the exact user-facing `codex agents` Status label.
/// `is_subagent` must be derived from parent_thread_id or SessionSource::SubAgent.
/// 상태와 서브에이전트 여부를 공식 0.167.0 화면 이름으로 변환하는 독립 참고 함수입니다.
/// 실제 앱은 src/model.rs의 Thread::label을 사용하며 이 파일은 Cargo 빌드에 포함되지 않습니다.
pub fn codex_agents_status(status: &ThreadStatus, is_subagent: bool) -> &'static str {
    match status {
        ThreadStatus::Active { active_flags }
            if active_flags.contains(&ActiveFlag::WaitingOnApproval)
                || active_flags.contains(&ActiveFlag::WaitingOnUserInput) =>
        {
            "Needs input"
        }
        ThreadStatus::Active { .. } => "Working",
        ThreadStatus::Idle => "Ready",
        ThreadStatus::SystemError if !is_subagent => "Error",
        ThreadStatus::SystemError | ThreadStatus::NotLoaded => "Inactive",
    }
}

/// Optional supporting detail; not a replacement for the official Status label.
/// 승인/사용자 입력 대기의 보조 설명을 반환합니다. 대기가 아니면 None입니다.
pub fn waiting_reason(status: &ThreadStatus) -> Option<&'static str> {
    if let ThreadStatus::Active { active_flags } = status {
        if active_flags.contains(&ActiveFlag::WaitingOnApproval) {
            return Some("승인 대기");
        }
        if active_flags.contains(&ActiveFlag::WaitingOnUserInput) {
            return Some("사용자 입력 대기");
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// 참고 매핑의 각 원시 상태가 기대한 공식 화면 이름과 일치하는지 검증합니다.
    fn status_labels_match_codex_0167() {
        let cases = [
            (ThreadStatus::Idle, false, "Ready"),
            (ThreadStatus::NotLoaded, false, "Inactive"),
            (ThreadStatus::SystemError, false, "Error"),
            (ThreadStatus::SystemError, true, "Inactive"),
            (ThreadStatus::Active { active_flags: vec![] }, false, "Working"),
            (ThreadStatus::Active { active_flags: vec![ActiveFlag::WaitingOnApproval] }, false, "Needs input"),
            (ThreadStatus::Active { active_flags: vec![ActiveFlag::WaitingOnUserInput] }, false, "Needs input"),
        ];
        for (status, is_subagent, expected) in cases {
            assert_eq!(codex_agents_status(&status, is_subagent), expected);
        }
    }

    #[test]
    /// 참고 함수가 승인 대기의 구체적 이유를 유지하는지 검증합니다.
    fn waiting_reason_keeps_input_type() {
        let approval = ThreadStatus::Active {
            active_flags: vec![ActiveFlag::WaitingOnApproval],
        };
        assert_eq!(waiting_reason(&approval), Some("승인 대기"));
    }
}
