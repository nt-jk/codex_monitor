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
    fn waiting_reason_keeps_input_type() {
        let approval = ThreadStatus::Active {
            active_flags: vec![ActiveFlag::WaitingOnApproval],
        };
        assert_eq!(waiting_reason(&approval), Some("승인 대기"));
    }
}
