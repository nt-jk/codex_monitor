//! 활동·대기·큐의 한영 라벨과 터미널 폭에 맞춘 요약입니다.
use crate::{
    activity::{ActivitySnapshot, EventNote, Kind, QueueSnapshot, short},
    i18n::Language,
    model::{Thread, WaitReason},
};
use anyhow::Result;

fn tr(lang: Language, ko: &str, en: &str) -> String {
    if lang == Language::Kor { ko } else { en }.into()
}
/// 목록에는 한 줄의 짧은 미리보기만, 상세에는 기존 한도 안의 내용을 표시합니다.
fn preview(label: &str, detail: &str) -> String {
    let text = short(detail)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        return label.into();
    }
    let mut excerpt = String::new();
    let mut width = 0;
    for ch in text.chars() {
        let size = ratatui::text::Span::raw(ch.to_string()).width();
        if width + size > 35 {
            excerpt.push('…');
            break;
        }
        excerpt.push(ch);
        width += size;
    }
    format!("{label}: {excerpt}")
}

impl Kind {
    fn label(self, lang: Language) -> String {
        let (ko, en) = match self {
            Self::Agent => ("하위 작업 대기", "Waiting for agents"),
            Self::Command => ("명령 실행", "Commands running"),
            Self::Mcp => ("MCP 실행", "MCP running"),
            Self::Tool => ("도구 실행", "Tools running"),
            Self::File => ("파일 작업", "File changes"),
            Self::Image => ("이미지 생성", "Image generation"),
            Self::Retry => ("재시도", "Retrying"),
            Self::Hook => ("동기 hook 실행", "Synchronous hook"),
            Self::Review => ("자동 승인 심사", "Automatic approval review"),
            Self::Safety => ("안전 처리", "Safety buffering"),
            Self::Verification => ("외부 확인 요청 감지", "Verification request observed"),
            Self::Goal => ("목표 상태", "Goal status"),
            Self::Startup => ("MCP 준비 중", "MCP starting"),
            Self::Environment => ("작업환경 연결 끊김", "Environment disconnected"),
        };
        tr(lang, ko, en)
    }
}

impl EventNote {
    fn description(&self, lang: Language) -> String {
        let status = match (self.kind, self.detail.as_str()) {
            (Kind::Goal, "active") => tr(lang, "진행 중", "Active"),
            (Kind::Goal, "paused") => tr(lang, "일시 정지", "Paused"),
            (Kind::Goal, "blocked") => tr(lang, "진행 막힘", "Blocked"),
            (Kind::Goal, "usageLimited") => tr(lang, "사용 한도 도달", "Usage limit reached"),
            (Kind::Goal, "budgetLimited") => tr(lang, "예산 한도 도달", "Budget limit reached"),
            (Kind::Goal, "complete") => tr(lang, "완료", "Complete"),
            (Kind::Hook, "running") => tr(lang, "실행 중", "Running"),
            (Kind::Review, "inProgress") => tr(lang, "심사 중", "In progress"),
            _ => self.detail.clone(),
        };
        let context = if self.kind == Kind::Verification && self.context == "trustedAccessForCyber"
        {
            tr(lang, "접근 권한 인증 필요", "Access verification required")
        } else {
            self.context.clone()
        };
        if status.is_empty() {
            context
        } else if context.is_empty() {
            status
        } else {
            format!("{status} · {context}")
        }
    }
}

pub(super) fn coverage(count: usize, total: usize, lang: Language) -> String {
    if lang == Language::Kor {
        format!("추가 정보 {count}/{total} 조회 · CLI 내부 대기 일부 미확인")
    } else {
        format!("Extra info {count}/{total} · some CLI-local waits unobservable")
    }
}
#[derive(Default)]
pub(crate) struct View {
    pub confirmed: bool,
    pub summaries: Vec<(String, bool)>,
    pub details: Vec<String>,
}
pub(crate) fn make_view(
    thread: Option<&Thread>,
    available: bool,
    activity: Option<&Result<ActivitySnapshot>>,
    queue: Option<&Result<QueueSnapshot>>,
    lang: Language,
) -> View {
    let mut v = View::default();
    let mut question_summary = None;
    if let Some(thread) = thread.filter(|_| available) {
        for reason in thread.waits() {
            let (label, hint) = match reason {
                WaitReason::Approval => (
                    tr(lang, "승인 대기", "Approval requested"),
                    tr(
                        lang,
                        "요청 내용은 CLI에서 확인",
                        "Check the request in the CLI",
                    ),
                ),
                WaitReason::UserInput => {
                    question_summary = Some(v.summaries.len());
                    (
                        tr(lang, "질문 대기 중", "Waiting for answer"),
                        tr(
                            lang,
                            "질문 내용은 CLI에서 확인",
                            "Check the question in the CLI",
                        ),
                    )
                }
            };
            v.summaries.push((preview(&label, &hint), true));
            v.confirmed = true;
        }
    }
    if let Some(result) = activity {
        match result {
            Ok(s) => {
                v.details.push(format!(
                    "{}: {} · {}",
                    tr(lang, "추가 정보 확인", "Extra info checked"),
                    s.at.with_timezone(&crate::model::seoul())
                        .format("%H:%M:%S"),
                    if s.legacy {
                        "thread/turns/list full"
                    } else {
                        "thread/items/list"
                    }
                ));
                if !s.fresh() {
                    v.details
                        .push(tr(lang, "추가 정보 갱신 지연", "Extra information stale"));
                }
                if s.partial {
                    v.details.push(tr(
                        lang,
                        "부분 조회: 전체 개수/대기 없음은 확인하지 못함",
                        "Partial scan: total count / absence not confirmed",
                    ));
                }
                if s.current(thread, available) {
                    let pending: Vec<_> = s.pending_questions().collect();
                    if !pending.is_empty() {
                        if let Some(index) = question_summary {
                            // 확정 대기 행을 중복하지 않고 실제 수신한 질문을 덧붙입니다.
                            v.summaries[index].0 = preview(
                                &tr(lang, "질문 대기 중", "Waiting for answer"),
                                &pending[0].title,
                            );
                        } else {
                            // A recorded async question may have expired or been skipped
                            // locally while this turn continues. No reply is not proof
                            // that the CLI is still waiting for the user.
                            let label = if lang == Language::Kor {
                                format!("질문 기록 · 답변 미확인 ({}개)", pending.len())
                            } else {
                                format!("Recorded questions · reply unverified ({})", pending.len())
                            };
                            v.summaries
                                .push((preview(&label, &pending[0].title), false));
                            v.details.push(tr(
                                lang,
                                "질문 기록만 확인됨: CLI의 현재 대기·건너뛰기·만료 여부는 확인할 수 없음",
                                "Question record only: current CLI waiting, skip or expiry state is unknown",
                            ));
                        }
                        for q in pending {
                            v.details.push(format!("? {}", q.title));
                            for option in &q.options {
                                v.details.push(format!("  - {option}"));
                            }
                        }
                    }
                    for (kind, count) in &s.facts {
                        let label = format!("{} {count}", kind.label(lang));
                        let detail = s.fact_details.get(kind).map(String::as_str).unwrap_or("");
                        v.summaries.push((preview(&label, detail), false));
                        if !detail.is_empty() {
                            v.details.push(format!("{label}: {detail}"));
                        }
                    }
                    for recent in &s.recent {
                        v.details.push(format!(
                            "{}: {recent}",
                            tr(
                                lang,
                                "최근 활동 (진행 여부 미확인)",
                                "Recent activity (progress unknown)"
                            )
                        ));
                    }
                }
                for e in s.active_events(thread, available) {
                    let description = e.description(lang);
                    v.summaries.push((
                        preview(&e.kind.label(lang), &description),
                        e.kind == Kind::Verification,
                    ));
                    v.details.push(format!(
                        "{}: {} [{}]",
                        e.kind.label(lang),
                        description,
                        e.at.with_timezone(&crate::model::seoul())
                            .format("%H:%M:%S")
                    ));
                }
            }
            Err(e) => v.details.push(format!(
                "{}: {}",
                tr(lang, "추가 정보 조회 불가", "Extra information unavailable"),
                short(&e.to_string())
            )),
        }
    } else {
        v.details
            .push(tr(lang, "추가 정보 조회 대기", "Extra information pending"));
    }
    if let Some(result) = queue {
        match result {
            Ok(q) if q.fresh() => {
                if q.count > 0 {
                    v.summaries.push((
                        format!(
                            "{} {}{}",
                            tr(lang, "서버 전송 큐", "Server queue"),
                            q.count,
                            if q.partial { "+" } else { "" }
                        ),
                        false,
                    ));
                }
                v.details.push(format!(
                    "thread/queue/list: {}{} [{}]",
                    q.count,
                    if q.partial { "+" } else { "" },
                    q.at.with_timezone(&crate::model::seoul())
                        .format("%H:%M:%S")
                ));
            }
            Ok(_) => v.details.push(tr(
                lang,
                "서버 큐 정보 갱신 지연",
                "Server queue information stale",
            )),
            Err(e) => v.details.push(format!(
                "{}: {}",
                tr(lang, "서버 큐 미확인", "Server queue unknown"),
                short(&e.to_string())
            )),
        }
    }
    v.details.push(tr(lang,"질문은 질문 ID와 전송된 답변 기록을 대조함. CLI 안에서만 건너뛴 질문·만료·전송 전 로컬 큐는 확인할 수 없음.","Questions are matched to committed replies by ID. CLI-local skips, expiry and unsent local queues are unobservable."));
    v
}
