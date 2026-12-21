//! TUI(터미널 화면)의 렌더링, 키 입력, 메모리 선택과 세 조회 worker를 연결합니다.
//! 세션 상태·계정 한도·대화 이력은 각각 연결과 채널을 가져 느린 조회가 다른 조회를 막지 않습니다.
//! 여기의 OS 작업 스레드(std::thread)와 Codex 대화 Thread ID는 서로 다른 개념입니다.
//! mpsc 채널은 UI → 조회 명령, worker → 조회 결과의 소유권을 전달해 공유 가변 상태를 줄입니다.

use crate::{
    client::Client,
    i18n::{Language, Text},
    logging,
    model::{Range, Status, Thread, clean, seoul},
    selection::Selection,
    usage::{AccountRateLimits, TokenUsageObservation, TokenUsageSource, compact_tokens},
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use crossterm::{
    event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    layout::{Constraint, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text as UiText},
    widgets::{
        Block, Borders, Cell, Paragraph, Row, Scrollbar, ScrollbarOrientation, ScrollbarState,
        Table, TableState,
    },
};
use serde_json::json;
use std::{
    collections::{BTreeMap, HashSet},
    io::{self, IsTerminal},
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

mod help;

/// Preserve the focused session across metadata refreshes that insert/reorder list rows.
/// Only in-memory table selection changes; checked targets and expanded IDs stay untouched.
fn restore_session_focus(
    state: &mut TableState,
    anchor: &mut Option<String>,
    rows: &[crate::tree::TreeRow],
    threads: &BTreeMap<String, Thread>,
) {
    let index = if rows.is_empty() {
        None
    } else {
        anchor
            .as_deref()
            .and_then(|id| crate::tree::focus_index(rows, id, threads))
            .or_else(|| Some(state.selected().unwrap_or(0).min(rows.len() - 1)))
    };
    state.select(index);
    *anchor = index.map(|i| rows[i].id.clone());
}

/// 기간 내 Loaded 후보와 목록에서 사라진 명시적 선택을 함께 반환합니다.
/// 누락 선택은 날짜와 무관하게 수동 해제할 수 있으며 새 선택은 만들지 않습니다.
fn candidate_ids<'a>(
    loaded: &'a HashSet<String>,
    threads: &BTreeMap<String, Thread>,
    selection: &'a Selection,
    now: DateTime<Utc>,
) -> Vec<&'a String> {
    let mut candidates: Vec<_> = loaded
        .iter()
        .filter(|id| {
            threads
                .get(*id)
                .is_none_or(|t| selection.list_filter.contains(t.created_at, now))
        })
        .collect();
    // Loaded에서 사라진 선택도 선택 화면에서 Space로 해제할 수 있게 유지합니다.
    candidates.extend(
        selection
            .selected_threads
            .iter()
            .filter(|selected| !loaded.contains(&selected.thread_id))
            .map(|selected| &selected.thread_id),
    );
    candidates.sort_by_key(|id| {
        (
            std::cmp::Reverse(threads.get(*id).map(|t| t.created_at).unwrap_or(i64::MAX)),
            *id,
        )
    });
    candidates
}

/// UI가 세션 조회 worker에 보내는 명령입니다. candidates=false이면 후보 목록을 조회하지 않습니다.
struct Query {
    candidates: bool,
    selected: Vec<String>,
}

/// 관계·역할 배지는 TUI 제목에만 붙입니다. 별칭·CLI JSON·원본 메타데이터는 바꾸지 않습니다.
fn tree_title(
    row: &crate::tree::TreeRow,
    thread: Option<&Thread>,
    title: &str,
    collapsed: &HashSet<String>,
    lang: Language,
) -> String {
    let role = match thread {
        Some(t) if t.is_subagent() => Text::SubSession,
        Some(_) => Text::MainSession,
        None if row.parent.is_some() => Text::SubSession,
        None => Text::UnknownSession,
    };
    let branch = if row.has_children {
        if collapsed.contains(&row.id) {
            "▸ "
        } else {
            "▾ "
        }
    } else {
        ""
    };
    format!("{}{branch}[{}] {title}", row.prefix, lang.text(role))
}

/// 실제 줄바꿈된 행 수로 스크롤 범위를 제한하고 오른쪽에 위치 막대를 그립니다.
/// Paragraph와 같은 폭으로 계산하므로 한글·긴 문장·창 크기 변경에도 위치가 맞습니다.
/// 여기서는 이미 받은 한 페이지를 그릴 뿐, 다음 API 페이지를 읽거나 세션에 입력하지 않습니다.
fn render_conversation(frame: &mut ratatui::Frame, body: &str, title: &str, scroll: &mut u16) {
    let area = frame.area();
    let block = Block::default().borders(Borders::ALL).title(title);
    let inner = block.inner(area);
    let paragraph = Paragraph::new(body).wrap(ratatui::widgets::Wrap { trim: false });
    let total = paragraph.line_count(inner.width);
    let height = usize::from(inner.height);
    // saturating_sub는 내용이 화면보다 짧아도 0 아래로 내려가지 않게 합니다.
    // Paragraph의 세로 위치가 u16이므로 최대 65,535줄까지만 건너뛸 수 있습니다.
    // 이를 넘는 한 페이지에서는 total의 끝에 닿기 전에 위치와 진행률이 상한에 도달합니다.
    let maximum = total.saturating_sub(height).min(u16::MAX as usize);
    // &mut로 받은 원래 화면 상태를 수정해 내용/창 크기가 바뀐 뒤에도 유효한 위치를 유지합니다.
    *scroll = (*scroll).min(maximum as u16);
    let position = usize::from(*scroll);
    // 스크롤할 필요가 없어 분모가 0이면 checked_div가 None을 주므로 100%로 표시합니다.
    let percent = (position * 100).checked_div(maximum).unwrap_or(100);
    let first = if total == 0 || height == 0 {
        0
    } else {
        position + 1
    };
    let block = block.title_bottom(format!(
        " {first}–{} / {total} · {percent}% ",
        (position + height).min(total)
    ));
    frame.render_widget(block, area);
    frame.render_widget(paragraph.scroll((*scroll, 0)), inner);
    if maximum > 0 && inner.height > 0 {
        let mut state = ScrollbarState::new(maximum + 1)
            .position(position)
            .viewport_content_length(height);
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(Some("▲"))
                .end_symbol(Some("▼"))
                .thumb_symbol("█")
                .track_symbol(Some("│"))
                .style(Style::default().fg(Color::Cyan)),
            area,
            &mut state,
        );
    }
}

/// 도움말은 메모리의 표시/스크롤만 바꾸며 아래 화면의 키 입력은 소비합니다.
/// Ctrl+C는 공통 종료 처리로 넘기며 도움말을 열거나 닫아도 조회/저장을 요청하지 않습니다.
fn handle_help_key(key: KeyEvent, help: &mut Option<u16>, page: usize) -> bool {
    if key.kind != KeyEventKind::Press {
        return true;
    }
    if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
        return false;
    }
    if key.code == KeyCode::Char('?') {
        *help = if help.is_some() { None } else { Some(0) };
        return true;
    }
    if let Some(scroll) = help.as_mut() {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q' | 'ㅂ') => *help = None,
            KeyCode::Home => *scroll = 0,
            KeyCode::End => *scroll = u16::MAX,
            KeyCode::Down => *scroll = scroll.saturating_add(1),
            KeyCode::Up => *scroll = scroll.saturating_sub(1),
            KeyCode::PageDown => {
                *scroll = scroll.saturating_add(page.min(u16::MAX as usize) as u16)
            }
            KeyCode::PageUp => *scroll = scroll.saturating_sub(page.min(u16::MAX as usize) as u16),
            _ => {}
        }
        return true;
    }
    false
}

#[derive(Debug, PartialEq, Eq)]
enum CloseAction {
    Unhandled,
    Handled,
    Selection,
    Quit,
}

/// q/ㅂ와 Esc는 대화 → 상세 순서로 현재 보기만 닫습니다.
/// 목록에서 q/ㅂ는 앱 종료, Esc는 선택 화면 복귀이며 Ctrl+C는 항상 앱 종료입니다.
/// 메모리의 보기만 해제하며 진행 중인 조회나 Codex 작업은 중단하지 않습니다.
fn handle_close_key(
    key: KeyEvent,
    history: &mut Option<crate::history::View>,
    expanded: &mut Option<String>,
) -> CloseAction {
    if key.kind != KeyEventKind::Press {
        return CloseAction::Handled;
    }
    if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
        return CloseAction::Quit;
    }
    match key.code {
        KeyCode::Char('q' | 'ㅂ') | KeyCode::Esc => {
            if history.take().is_some() || expanded.take().is_some() {
                // 단락 평가로 대화가 열려 있으면 그 아래 상세 상태는 보존합니다.
                // 늦은 대화 조회 결과는 UI 루프의 세대 검사로 반영되지 않습니다.
                CloseAction::Handled
            } else if key.code == KeyCode::Esc {
                CloseAction::Selection
            } else {
                CloseAction::Quit
            }
        }
        _ => CloseAction::Unhandled,
    }
}

/// 목록 전체 오류와 개별 Thread 오류를 구분해 UI로 전달하는 한 번의 조회 결과입니다.
struct Update {
    loaded: Option<Vec<String>>,
    rows: Vec<(String, std::result::Result<Thread, String>, DateTime<Utc>)>,
    error: Option<String>,
    token_usage: BTreeMap<String, TokenUsageObservation>,
}
/// 계정 한도 조회 결과와 조회 완료 시각입니다. 세션 조회 결과와 별도 채널을 사용합니다.
struct RateLimitUpdate {
    result: std::result::Result<AccountRateLimits, String>,
    checked: DateTime<Utc>,
}

fn title_with_os(title: &str) -> String {
    let os = match std::env::consts::OS {
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    };
    format!("[{os}] {title}")
}

/// 제목·현재 화면·Tab 안내·기간·선택 수를 색이 있는 상단 줄들로 만듭니다.
/// 문자열을 소유하는 Line을 반환하므로 렌더링 시 지역 문자열의 수명에 묶이지 않습니다.
fn heading_lines(
    lang: Language,
    monitor: bool,
    range: Range,
    selected: usize,
    outside: usize,
    busy: bool,
    width: usize,
) -> Vec<Line<'static>> {
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let mut lines = vec![Line::styled(
        title_with_os("Codex Session Monitor"),
        bold.fg(Color::LightCyan),
    )];
    let mode = Line::from(vec![
        Span::styled(
            format!(
                " {} ",
                lang.text(if monitor { Text::Monitor } else { Text::Select })
            ),
            bold.fg(Color::Black)
                .bg(if monitor { Color::Green } else { Color::Cyan }),
        ),
        Span::styled(
            format!(
                "  |  {}: {} · {}: {} · {}: {}",
                lang.text(Text::Range),
                lang.range(range),
                lang.text(Text::Selected),
                selected,
                lang.text(Text::Outside),
                outside
            ),
            Style::default().fg(Color::Gray),
        ),
        Span::styled(
            if busy {
                format!(" · {}", lang.text(Text::Refreshing))
            } else {
                String::new()
            },
            Style::default().fg(Color::Yellow),
        ),
    ]);
    lines.extend(wrap_styled_line(mode, width));
    lines
}

// 헤더의 모드 배지와 설정의 Effort 색상이 줄바꿈으로 사라지지 않게 합니다.
/// 색·굵기 정보를 유지하면서 터미널의 표시 칸 수에 맞춰 줄을 나눕니다.
/// 한글처럼 여러 칸을 차지하는 문자는 바이트 수 대신 실제 표시 폭으로 계산합니다.
fn wrap_styled_line(line: Line<'static>, width: usize) -> Vec<Line<'static>> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut current = Line::default();
    let mut used = 0;
    for span in line.spans {
        let mut part = String::new();
        for ch in span.content.chars() {
            let size = Span::raw(ch.to_string()).width();
            if used > 0 && used + size > width {
                // mem::take는 쌓아 둔 값을 결과로 옮기고 원래 변수에는 빈 기본값을 남깁니다.
                // 다음 줄을 계속 만들 수 있으며 문자열을 매번 복제하지 않습니다.
                current
                    .spans
                    .push(Span::styled(std::mem::take(&mut part), span.style));
                lines.push(std::mem::take(&mut current));
                used = 0;
            }
            part.push(ch);
            used += size;
        }
        current.spans.push(Span::styled(part, span.style));
    }
    lines.push(current);
    lines
}

/// 계정 한도를 표시할 문장으로 바꾸고 조회 중·실패·미제공·갱신 지연을 구분합니다.
/// 조회 후 90초 초과 또는 초기화 시각 경과 시 이전 잔여율을 숨기며 시각은 KST로 표시합니다.
fn weekly_lines(
    update: Option<&RateLimitUpdate>,
    lang: Language,
    now: DateTime<Utc>,
) -> Vec<String> {
    let prefix = lang.text(Text::Weekly);
    let Some(update) = update else {
        return vec![format!("{prefix}: {}", lang.text(Text::Loading))];
    };
    let Ok(limits) = &update.result else {
        return vec![format!(
            "{prefix}: {} | r {}",
            lang.text(Text::Unavailable),
            lang.text(Text::Refreshing)
        )];
    };
    let windows = limits.weekly_windows();
    if windows.is_empty() {
        return vec![format!("{prefix}: {}", lang.text(Text::NotProvided))];
    }
    windows
        .into_iter()
        .map(|(label, window)| {
            let label = clean(label);
            if (now - update.checked).num_seconds() > 90
                || window
                    .resets_at
                    .is_some_and(|reset| reset <= now.timestamp())
            {
                return format!(
                    "{prefix} | {label}: {} | r {}",
                    lang.text(Text::Stale),
                    lang.text(Text::Refreshing)
                );
            }
            let reset = window
                .resets_at
                .and_then(|reset| DateTime::from_timestamp(reset, 0))
                .map(|time| {
                    time.with_timezone(&seoul())
                        .format("%-I:%M %p on %-d %b")
                        .to_string()
                })
                .unwrap_or_else(|| lang.text(Text::NotProvided).into());
            format!(
                "{prefix} | {label}: {} {}% left (resets {reset})",
                remaining_bar(window.remaining_percent() as u8, 10),
                window.remaining_percent(),
            )
        })
        .collect()
}
#[derive(Default)]
struct Observation {
    // checked는 마지막 성공 시각입니다. 실패가 나도 예전 성공 시각을 현재 시각으로 바꾸지 않습니다.
    checked: Option<DateTime<Utc>>,
    error: Option<String>,
}
struct ScreenGuard;

// 'a로 표시한 필드는 화면을 만드는 동안 원본 문자열/관측값을 빌립니다.
// settings는 문자열과 색상을 소유한 Line이므로 별도의 원본 문자열을 빌리지 않습니다.
struct SessionDisplay<'a> {
    id: &'a str,
    title: &'a str,
    model_badge: Option<Line<'static>>,
    activity: Option<&'a crate::activity::View>,
    detail_scroll: Option<&'a std::cell::Cell<usize>>,
    height_limit: usize,
    dimmed: bool,
    status: &'a str,
    checked: &'a str,
    detail: &'a str,
    settings: Option<Line<'static>>,
    selected: bool,
    focused: bool,
    editable: bool,
    expanded: bool,
    token_usage: Option<&'a TokenUsageObservation>,
}

/// 상세의 Model/Effort를 독립된 줄로 만들고 Effort 값에만 색상을 적용합니다.
/// 조회 실패·지연이면 이전 설정을 숨기며, 알 수 없는 effort 값은 기본색으로 보존합니다.
/// 메타데이터의 세션 설정을 표시할 뿐 현재 요청에 실제 사용된 모델을 확인하거나 변경하지 않습니다.
fn session_settings(thread: Option<&Thread>, available: bool, lang: Language) -> Line<'static> {
    if !available {
        return Line::raw(if lang == Language::Kor {
            "확인 불가"
        } else {
            "Unavailable"
        });
    }
    let Some(thread) = thread else {
        return Line::raw(lang.text(Text::NotProvided));
    };
    // as_deref는 Option<String>의 문자열을 복사하지 않고 Option<&str>로 빌립니다.
    let effort = thread.reasoning_effort.as_deref();
    let mut spans = vec![
        Span::raw(format!(
            "Model: {} / Effort: ",
            clean(
                thread
                    .model
                    .as_deref()
                    .unwrap_or(lang.text(Text::NotProvided))
            )
        )),
        Span::styled(
            clean(effort.unwrap_or(lang.text(Text::NotProvided))),
            effort_style(effort),
        ),
    ];
    // 메모리에 로드되지 않은 세션의 설정은 최근 저장값임을 표시합니다. resume 요청은 하지 않습니다.
    if matches!(thread.status, Status::NotLoaded) {
        spans.push(Span::raw(if lang == Language::Kor {
            " (최근 저장 설정)"
        } else {
            " (persisted settings)"
        }));
    }
    Line::from(spans)
}

fn effort_style(effort: Option<&str>) -> Style {
    let color = match effort {
        Some("low") => Color::White,
        Some("medium") => Color::Green,
        Some("high") => Color::Yellow,
        Some("xhigh") => Color::Rgb(255, 165, 0),
        Some("max") => Color::Rgb(255, 95, 0),
        Some("ultra") => Color::LightMagenta,
        Some("persistent") => Color::Rgb(45, 212, 191),
        _ => return Style::default(),
    };
    Style::default().fg(color)
}

/// 목록에는 모델 계열 이름과 effort 색점만 표시합니다. 상세는 전체 값을 유지합니다.
fn model_badge(thread: Option<&Thread>, available: bool) -> Line<'static> {
    let model = if available {
        thread.and_then(|t| t.model.as_deref()).unwrap_or("—")
    } else {
        "?"
    };
    let name = if let Some(gpt_name) = model.strip_prefix("gpt-") {
        match gpt_name.split_once('-') {
            Some((version, family))
                if version.split('.').all(|part| {
                    !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())
                }) =>
            {
                match family {
                    "sol" => "Sol",
                    "astra" => "Astra",
                    "terra" => "Terra",
                    "luna" => "Luna",
                    _ => gpt_name,
                }
            }
            _ => gpt_name,
        }
    } else {
        model
    };
    let style = effort_style(thread.and_then(|t| t.reasoning_effort.as_deref()));
    let (mark, style) = if !available {
        ("?", Style::default().fg(Color::Gray))
    } else if style.fg.is_some() {
        ("●", style)
    } else {
        ("—", Style::default().fg(Color::Gray))
    };
    Line::from(vec![
        Span::styled(fit(&clean(name), 6), Style::default().fg(Color::Gray)),
        Span::styled(mark, style),
        Span::raw(" "),
    ])
}

/// 한 세션의 요약과 선택적 상세를 하나의 Table 행으로 만듭니다.
/// 상세가 여러 줄이어도 방향키 선택은 세션 단위이며 회색 포커스 배경은 요약 줄에만 적용합니다.
fn session_row_lines(
    session: SessionDisplay<'_>,
    width: usize,
    lang: Language,
    style: Style,
) -> Vec<Line<'static>> {
    // 부모가 현재 대상 목록 밖인 하위는 제목만 약하게 표시합니다.
    // 포커스 배경 위에서는 대비를 높이고 상태/Context/체크 색은 보존합니다.
    let title_style = if session.dimmed {
        Style::default().fg(if session.focused {
            Color::Gray
        } else {
            Color::DarkGray
        })
    } else {
        Style::default()
    };
    let title = clean(session.title);
    let checked = (session.checked, if session.expanded { "▼" } else { "▶" });
    let mut summary = if session.editable {
        let context = context_summary(session.token_usage, context_column_width(width));
        let title_width = width.saturating_sub(30 + context.width());
        let badge = session.model_badge.filter(|b| title_width >= b.width() + 8);
        let title_width = title_width - badge.as_ref().map_or(0, Line::width);
        let mut line = summary_line(
            selection_marker(session.selected, true),
            session.status,
            Span::styled(format!(" {} ", fit_title(&title, title_width)), title_style),
            context,
            checked,
            style,
        );
        if let Some(badge) = badge {
            line.spans.splice(3..3, badge.spans);
        }
        line
    } else {
        mini_summary_line(
            session.status,
            context_summary(session.token_usage, mini_context_width(width)),
            session.model_badge,
            Span::styled(title, title_style),
            checked,
            width,
            style,
        )
    };
    // 요약 끝의 빈 칸까지 채워 포커스 배경이 요약 줄 전체 폭을 덮도록 합니다.
    summary
        .spans
        .push(Span::raw(" ".repeat(width.saturating_sub(summary.width()))));
    let mut lines = vec![summary.style(if session.focused {
        Style::default().bg(Color::DarkGray)
    } else {
        Style::default()
    })];
    // Reserve the detail rail only; keep the summary's Context/time columns unchanged.
    let row_width = width;
    let width = if session.expanded && session.detail_scroll.is_some() {
        width.saturating_sub(2)
    } else {
        width
    };
    if let Some(activity) = session.activity {
        if !activity.summaries.is_empty() && session.editable {
            let width = width.saturating_sub(3);
            let mut labels = Vec::new();
            for (i, (label, _)) in activity.summaries.iter().enumerate() {
                let mut candidate = labels.clone();
                candidate.push(label.clone());
                let remaining = activity.summaries.len() - i - 1;
                let suffix = if remaining > 0 {
                    if lang == Language::Kor {
                        format!(" · 외 {remaining}개")
                    } else {
                        format!(" · +{remaining} more")
                    }
                } else {
                    String::new()
                };
                if Line::raw(format!("{}{suffix}", candidate.join(" · "))).width() > width {
                    if labels.is_empty() {
                        labels.push(label.clone());
                    }
                    break;
                }
                labels = candidate;
            }
            let remaining = activity.summaries.len().saturating_sub(labels.len());
            let suffix = if remaining > 0 {
                if lang == Language::Kor {
                    format!(" · 외 {remaining}개")
                } else {
                    format!(" · +{remaining} more")
                }
            } else {
                String::new()
            };
            let text = format!(
                "   {}{suffix}",
                fit(
                    &labels.join(" · "),
                    width.saturating_sub(Line::raw(&suffix).width())
                )
            );
            let attention = activity.summaries.iter().any(|(_, attention)| *attention);
            lines.push(Line::styled(
                text,
                Style::default()
                    .fg(if attention {
                        Color::Yellow
                    } else {
                        Color::LightBlue
                    })
                    .add_modifier(if activity.confirmed {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ));
        }
        if session.expanded {
            for text in activity
                .summaries
                .iter()
                .map(|(s, _)| s)
                .chain(activity.details.iter())
            {
                lines.extend(detail_lines(text, width));
            }
        }
    }
    if session.expanded {
        lines.extend(detail_lines(
            &format!("{}: {}", lang.text(Text::Id), clean(session.id)),
            width,
        ));
        if let Some(observation) = session.token_usage {
            let capacity = observation
                .usage
                .model_context_window
                .filter(|value| *value > 0)
                .map(compact_tokens)
                .unwrap_or_else(|| lang.text(Text::NotProvided).into());
            let context = match (
                observation.usage.context_remaining_percent(),
                observation.usage.last.total_tokens,
            ) {
                (Some(percent), Some(used)) => format!(
                    "{percent}% left ({} used / {capacity})",
                    compact_tokens(used)
                ),
                _ => capacity,
            };
            lines.extend(detail_lines(
                &format!("{}: {context}", lang.text(Text::ContextWindow)),
                width,
            ));
            lines.extend(detail_lines(
                &format!(
                    "{} {}",
                    lang.text(if observation.source == TokenUsageSource::SessionLog {
                        Text::Recorded
                    } else {
                        Text::Received
                    }),
                    observation
                        .received
                        .with_timezone(&seoul())
                        .format("%m/%d %H:%M:%S")
                ),
                width,
            ));
            if observation.source == TokenUsageSource::SessionLog {
                lines.extend(detail_lines(lang.text(Text::FromSessionLog), width));
            }
            lines.extend(detail_lines(
                &format!(
                    "{}: {} {} / {} {} / {} {}",
                    lang.text(Text::LastRequestTokens),
                    lang.text(Text::Input),
                    observation.usage.last.input_tokens,
                    lang.text(Text::Output),
                    observation.usage.last.output_tokens,
                    lang.text(Text::Total),
                    observation
                        .usage
                        .last
                        .total_tokens
                        .map(|value| value.to_string())
                        .unwrap_or_else(|| lang.text(Text::NotProvided).into())
                ),
                width,
            ));
        } else {
            lines.extend(detail_lines(
                &format!(
                    "{}: {}",
                    lang.text(Text::ContextWindow),
                    lang.text(Text::TokenNotReceived)
                ),
                width,
            ));
        }
        lines.extend(detail_lines(
            &format!(
                "{}: {}",
                lang.text(Text::Detail),
                if session.detail.trim().is_empty() {
                    lang.text(Text::Missing).to_owned()
                } else {
                    clean(session.detail)
                }
            ),
            width,
        ));
        if let Some(settings) = session.settings {
            // 설정을 detail 문자열에 붙이지 않고 새 줄로 시작해 Effort의 Span 색상을 보존합니다.
            let indent = width.saturating_sub(1).min(6);
            for line in wrap_styled_line(settings, width.saturating_sub(indent)) {
                let mut spans = vec![Span::raw(" ".repeat(indent))];
                spans.extend(line.spans);
                lines.push(Line::from(spans));
            }
        }
    }
    if session.expanded && (session.detail_scroll.is_some() || lines.len() > session.height_limit) {
        lines = detail_viewport(
            lines,
            row_width,
            session.height_limit,
            session.detail_scroll,
            lang,
        );
    }
    lines
}

#[cfg(test)]
fn session_row(
    session: SessionDisplay<'_>,
    width: usize,
    lang: Language,
    style: Style,
) -> Row<'static> {
    row_from_lines(session_row_lines(session, width, lang, style))
}

fn row_from_lines(lines: Vec<Line<'static>>) -> Row<'static> {
    let height = lines.len().min(u16::MAX as usize) as u16;
    Row::new([Cell::from(UiText::from(lines))]).height(height)
}

/// Leave space for up to two neighboring sessions (including their activity preview).
fn detail_height_budget(available: usize, count: usize) -> usize {
    let context = count
        .saturating_sub(1)
        .min(2)
        .saturating_mul(2)
        .min(available / 2);
    available.saturating_sub(context).max(1)
}

/// Ratatui keeps its old offset after a tall row shrinks. Backfill unused space without
/// hiding the focused row. Only table offset changes, never checked target IDs.
fn backfill_table_offset(state: &mut TableState, heights: &[usize], available: usize) {
    if heights.is_empty() {
        *state.offset_mut() = 0;
        return;
    }
    let mut start = state.offset().min(heights.len() - 1);
    let selected = state.selected().unwrap_or(start);
    let mut used = 0;
    let mut end = start;
    while end < heights.len() && used + heights[end] <= available {
        used += heights[end];
        end += 1;
    }
    if selected >= start && selected < end {
        while start > 0 && used + heights[start - 1] <= available {
            start -= 1;
            used += heights[start];
        }
    }
    *state.offset_mut() = start;
}

fn visible_session_count(heights: &[usize], offset: usize, available: usize) -> usize {
    let mut used = 0;
    heights
        .iter()
        .skip(offset)
        .take_while(|height| {
            used += **height;
            used <= available
        })
        .count()
        .max(1)
}

/// Keep the summary pinned while scrolling already-wrapped detail lines inside one table row.
/// The rail and line counts describe only the supplied display data, not API completeness.
/// No queries or writes: only the provided scroll offset is clamped to the current viewport.
fn detail_viewport(
    mut lines: Vec<Line<'static>>,
    width: usize,
    height_limit: usize,
    scroll: Option<&std::cell::Cell<usize>>,
    lang: Language,
) -> Vec<Line<'static>> {
    let limit = height_limit.max(1);
    let total = lines.len().saturating_sub(1);
    if limit < 3 {
        lines.truncate(1);
        if limit == 2 {
            lines.push(Line::styled(
                fit(lang.text(Text::MoreDetailSpace), width),
                Style::default().fg(Color::Yellow),
            ));
        }
        if let Some(scroll) = scroll {
            scroll.set(0);
        }
        return lines;
    }
    let visible = total.min(limit - 2);
    let maximum = total.saturating_sub(visible);
    let offset = scroll.map_or(0, |value| value.get()).min(maximum);
    if let Some(scroll) = scroll {
        scroll.set(offset);
    }
    let percent = (offset * 100).checked_div(maximum).unwrap_or(100);
    let mut source = lines.into_iter();
    let mut result = vec![source.next().unwrap_or_default()];
    let mut body: Vec<_> = source.skip(offset).take(visible).collect();
    if scroll.is_some() && width >= 2 && visible > 0 {
        // Render the standard widget into a one-column buffer, then attach it to the row.
        // Keeping it inside the row makes the rail follow table scrolling and tree placement.
        let rail_area = ratatui::layout::Rect::new(0, 0, 1, visible.min(u16::MAX as usize) as u16);
        let mut rail = ratatui::buffer::Buffer::empty(rail_area);
        let mut state = ScrollbarState::new(maximum + 1)
            .position(offset)
            .viewport_content_length(visible);
        ratatui::widgets::StatefulWidget::render(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None)
                .thumb_symbol("█")
                .track_symbol(Some("│"))
                .thumb_style(Style::default().fg(Color::Cyan))
                .track_style(Style::default().fg(Color::DarkGray)),
            rail_area,
            &mut rail,
            &mut state,
        );
        for (line, cell) in body.iter_mut().zip(rail.content.iter()) {
            line.spans.push(Span::raw(
                " ".repeat(width.saturating_sub(1 + line.width())),
            ));
            line.spans
                .push(Span::styled(cell.symbol().to_owned(), cell.style()));
        }
    }
    result.extend(body);
    let caption = if maximum == 0 {
        format!("{} · {total}/{total} · 100%", lang.text(Text::AllDetails))
    } else {
        format!(
            "PgUp/PgDn · {}–{}/{total} · {percent}%",
            offset + 1,
            offset + visible
        )
    };
    result.push(Line::styled(
        fit(&caption, width),
        Style::default().fg(Color::Gray),
    ));
    result
}

/// 남은 비율을 지정한 칸 수의 막대로 바꿉니다. 100을 넘는 비율은 100으로 제한합니다.
fn remaining_bar(percent: u8, size: usize) -> String {
    let filled = (usize::from(percent.min(100)) * size + 50) / 100;
    format!("[{}{}]", "█".repeat(filled), "░".repeat(size - filled))
}

/// 창 폭에 따라 Context 열의 폭을 정해 좁은 화면에서도 오른쪽 갱신 시각 공간을 확보합니다.
fn context_column_width(width: usize) -> usize {
    match width {
        60.. => 14,
        _ => width.saturating_sub(30).min(7),
    }
}

/// 컨텍스트 잔여율을 7칸 막대·비율·색으로 표현하고 공간이 부족하면 비율만 표시합니다.
/// 관측값/필수 수치가 없으면 0% 대신 —를 표시합니다.
fn context_summary(observation: Option<&TokenUsageObservation>, width: usize) -> Line<'static> {
    let Some(observation) = observation else {
        return Line::raw(fit("—", width));
    };
    let Some(percent) = observation.usage.context_remaining_percent() else {
        return Line::raw(fit("—", width));
    };
    let color = if percent >= 50 {
        Color::Green
    } else if percent >= 20 {
        Color::Yellow
    } else {
        Color::Red
    };
    let style = Style::default().fg(color).add_modifier(Modifier::BOLD);
    let percent_only = format!("{percent}%");
    if Line::raw(&percent_only).width() + 10 > width {
        return Line::from(Span::styled(fit(&percent_only, width), style));
    }
    let text = percent_only;
    let filled = (usize::from(percent) * 7 + 50) / 100;
    let used = 10 + Line::raw(&text).width();
    Line::from(vec![
        Span::raw("["),
        Span::styled("█".repeat(filled), style),
        Span::styled("░".repeat(7 - filled), Style::default().fg(Color::Gray)),
        Span::raw("] "),
        Span::styled(text, style),
        Span::raw(" ".repeat(width.saturating_sub(used))),
    ])
}

const MINI_STATUS_WIDTH: usize = 15;
const MINI_MODEL_WIDTH: usize = 8;
const VERTICAL_EXTRA_LINES: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Selection,
    Mini,
    Vertical,
}

fn vertical_title(title: &str, width: usize, expanded: bool, style: Style) -> Line<'static> {
    if width == 0 {
        return Line::default();
    }
    Line::from(vec![
        Span::styled(fit_title(title, width.saturating_sub(2)), style),
        Span::raw(if width == 1 {
            if expanded { "▼" } else { "▶" }
        } else if expanded {
            " ▼"
        } else {
            " ▶"
        }),
    ])
}

fn vertical_status(status: &str, checked: &str, width: usize, style: Style) -> Line<'static> {
    let time_width = if width >= 24 { 9 } else { 0 };
    let status_width = width - time_width;
    let mut line = Line::styled(fit(&status_with_icon(status), status_width), style);
    if time_width > 0 {
        line.spans.push(Span::raw(format!(" {}", fit(checked, 8))));
    }
    line
}

fn vertical_settings(thread: Option<&Thread>, width: usize) -> Line<'static> {
    let model = clean(thread.and_then(|t| t.model.as_deref()).unwrap_or("—"));
    let effort = thread.and_then(|t| t.reasoning_effort.as_deref());
    let effort_value = clean(effort.unwrap_or("—"));
    let (model_label, divider) = if width >= 32 {
        ("Model: ", "  Effort: ")
    } else {
        ("", " · ")
    };
    let available = width.saturating_sub(model_label.len() + divider.chars().count());
    if available < 2 {
        return Line::raw(fit_title(&model, width));
    }
    let effort_width = Span::raw(&effort_value).width().min(available / 2);
    Line::from(vec![
        Span::raw(model_label),
        Span::raw(
            fit_title(&model, available - effort_width)
                .trim_end()
                .to_owned(),
        ),
        Span::raw(divider),
        Span::styled(fit_title(&effort_value, effort_width), effort_style(effort)),
    ])
}

fn vertical_context(usage: Option<&TokenUsageObservation>, width: usize) -> Line<'static> {
    if width < 22 {
        return context_summary(usage, width);
    }
    let mut line = Line::raw("Context ");
    line.spans.extend(context_summary(usage, width - 8).spans);
    line
}

fn status_with_icon(status: &str) -> String {
    let icon = match status {
        "Working" => "●",
        "Ready" => "✓",
        "Needs input" => "?",
        "Error" => "×",
        "Inactive" => "○",
        "Unavailable" | "조회 불가" => "!",
        "Stale" | "갱신 지연" => "~",
        _ => "",
    };
    format!("{icon} {status}").trim_start().to_owned()
}

fn mini_context_width(width: usize) -> usize {
    // Leave room for the gap after the status and the expand/fold marker.
    width.saturating_sub(MINI_STATUS_WIDTH + 2).min(15)
}

fn mini_summary_header(lang: Language, width: usize) -> Line<'static> {
    mini_summary_line(
        lang.text(Text::Status),
        Line::raw(fit("Context", mini_context_width(width))),
        Some(Line::raw(fit(lang.text(Text::Model), MINI_MODEL_WIDTH))),
        Span::raw(lang.text(Text::Title)),
        (lang.text(Text::Checked), " "),
        width,
        Style::default(),
    )
}

/// 미니 목록은 상태와 Context를 우선하고 갱신 열을 오른쪽 끝에 고정합니다.
fn mini_summary_line(
    status: &str,
    context: Line<'static>,
    model: Option<Line<'static>>,
    mut title: Span<'static>,
    (checked, arrow): (&str, &str),
    width: usize,
    style: Style,
) -> Line<'static> {
    if width == 0 {
        return Line::default();
    }
    let status_width = MINI_STATUS_WIDTH.min(width - 1);
    let mut line = Line::from(Span::styled(
        fit(&status_with_icon(status), status_width),
        style,
    ));
    if width > MINI_STATUS_WIDTH + 1 {
        line.spans.push(Span::raw(" "));
        line.spans.extend(context.spans);
    }
    if width >= 59 {
        line.spans.push(Span::raw(" "));
        let badge = model.unwrap_or_default();
        let padding = MINI_MODEL_WIDTH.saturating_sub(badge.width());
        line.spans.extend(badge.spans);
        line.spans.push(Span::raw(" ".repeat(padding)));
    }
    let time_width = if width >= 42 { 8 } else { 0 };
    let trailer_start = width - time_width - 1;
    if width >= 50 {
        line.spans.push(Span::raw(" "));
        // Reserve a gap before the timestamp, even when the title fills its column.
        let title_width = trailer_start.saturating_sub(line.width() + 1);
        title.content = fit_title(&title.content, title_width).into();
        line.spans.push(title);
    }
    line.spans.push(Span::raw(
        " ".repeat(trailer_start.saturating_sub(line.width())),
    ));
    if time_width > 0 {
        line.spans.push(Span::raw(fit(checked, time_width)));
    }
    line.spans.push(Span::raw(arrow.to_owned()));
    line
}

/// Fit a title to its column without splitting a grapheme at the ellipsis.
fn fit_title(title: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let span = Span::raw(title);
    let mut fitted = if span.width() <= width {
        title.to_owned()
    } else {
        let mut shortened = String::new();
        let mut remaining = width - 1;
        for grapheme in span.styled_graphemes(Style::default()) {
            let size = Span::raw(grapheme.symbol).width();
            if size > remaining {
                break;
            }
            shortened.push_str(grapheme.symbol);
            remaining -= size;
        }
        format!("{}…", shortened.trim_end())
    };
    fitted.push_str(&" ".repeat(width.saturating_sub(Span::raw(&fitted).width())));
    fitted
}

fn compact_weekly_summary(
    update: Option<&RateLimitUpdate>,
    lang: Language,
    now: DateTime<Utc>,
    vertical_width: Option<usize>,
) -> String {
    let Some(update) = update else {
        return weekly_lines(None, lang, now).join(" · ");
    };
    let Ok(limits) = &update.result else {
        return weekly_lines(Some(update), lang, now).join(" · ");
    };
    let windows = limits.weekly_windows();
    if windows.is_empty()
        || (now - update.checked).num_seconds() > 90
        || windows
            .iter()
            .any(|(_, w)| w.resets_at.is_some_and(|t| t <= now.timestamp()))
    {
        return weekly_lines(Some(update), lang, now).join(" · ");
    }
    let multiple = windows.len() > 1;
    format!(
        "{} {}",
        lang.text(Text::Weekly),
        windows
            .into_iter()
            .map(|(label, w)| {
                let date = w
                    .resets_at
                    .and_then(|t| DateTime::from_timestamp(t, 0))
                    .map(|t| t.with_timezone(&seoul()).format("%m/%d %H:%M").to_string())
                    .unwrap_or_else(|| lang.text(Text::NotProvided).into());
                let label = if multiple {
                    format!("{} ", clean(label))
                } else {
                    String::new()
                };
                let percent = w.remaining_percent();
                let bar = format!("{} {percent}%", remaining_bar(percent as u8, 10));
                if let Some(width) = vertical_width {
                    let indent = width.saturating_sub(Span::raw(&bar).width()).min(6);
                    format!("{label}{date}\n{}{bar}", " ".repeat(indent))
                } else {
                    format!("{label}{date} {bar}")
                }
            })
            .collect::<Vec<_>>()
            .join(if vertical_width.is_some() {
                "\n"
            } else {
                " · "
            })
    )
}

fn vertical_quota_lines(
    update: Option<&RateLimitUpdate>,
    lang: Language,
    now: DateTime<Utc>,
    width: usize,
    max_lines: usize,
) -> Vec<Line<'static>> {
    compact_weekly_summary(update, lang, now, Some(width))
        .lines()
        .take(max_lines)
        .map(|line| Line::raw(fit_title(line, width)))
        .collect()
}

fn mini_list_title(lang: Language, quota: &str) -> String {
    format!("{} · {quota}", title_with_os(lang.text(Text::Monitor)))
}

/// 대상·상태·제목·Context·갱신 시각·펼침 표시를 같은 열 배치의 한 줄로 조합합니다.
/// 헤더와 세션 행이 이 함수를 함께 사용해 열 정렬을 맞춥니다.
fn summary_line(
    target: Span<'static>,
    status: &str,
    title: Span<'static>,
    context: Line<'static>,
    trailing: (&str, &str),
    style: Style,
) -> Line<'static> {
    let mut spans = vec![target, Span::styled(fit(status, 12), style), title];
    spans.extend(context.spans);
    spans.push(Span::raw(format!(" {} {}", fit(trailing.0, 8), trailing.1)));
    Line::from(spans)
}

/// 선택 여부를 체크 표시로 만들고, 모니터 화면의 변경 불가 상태는 회색으로 나타냅니다.
fn selection_marker(selected: bool, editable: bool) -> Span<'static> {
    let style = if !editable {
        Style::default().fg(Color::Gray)
    } else if selected {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
    };
    Span::styled(
        format!("{} ", fit(if selected { "[✓]" } else { "[ ]" }, 4)),
        style,
    )
}

/// 문자열을 표시 칸 수 기준으로 자르고 남은 칸은 공백으로 채웁니다.
/// UTF-8 바이트 중간을 자르지 않도록 chars로 순회합니다.
fn fit(text: &str, width: usize) -> String {
    let mut output = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let size = Span::raw(ch.to_string()).width();
        if used + size > width {
            break;
        }
        output.push(ch);
        used += size;
    }
    output.push_str(&" ".repeat(width - used));
    output
}

/// 상세 내용을 6칸 들여쓰기한 여러 줄로 만듭니다. 실제 줄바꿈은 wrapped_lines가 담당합니다.
fn detail_lines(text: &str, width: usize) -> Vec<Line<'static>> {
    wrapped_lines(text, width, 6)
}

/// 들여쓰기를 유지하며 표시 폭에 맞게 문자를 다음 줄로 넘깁니다.
/// 매우 좁은 창에서도 음수 크기가 되지 않도록 saturating_sub와 최소 폭을 사용합니다.
fn wrapped_lines(text: &str, width: usize, indent: usize) -> Vec<Line<'static>> {
    let indent = width.saturating_sub(1).min(indent);
    let available = width.saturating_sub(indent).max(1);
    let mut lines = Vec::new();
    let mut part = " ".repeat(indent);
    let mut used = 0;
    for ch in text.chars() {
        let size = Span::raw(ch.to_string()).width();
        if used > 0 && used + size > available {
            lines.push(Line::raw(part));
            part = " ".repeat(indent);
            used = 0;
        }
        part.push(ch);
        used += size;
    }
    lines.push(Line::raw(part));
    lines
}

#[cfg(test)]
mod tests;
impl Drop for ScreenGuard {
    /// ScreenGuard가 스코프를 벗어나면 자동 호출되어 raw 모드·대체 화면·커서를 복원합니다.
    /// 이미 종료 중이므로 복원 오류를 전파하지 않고 가능한 복원을 시도합니다.
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen, crossterm::cursor::Show);
    }
}

/// 채널에서 Query를 받아 세션을 조회하고 Update로 결과를 돌려주는 백그라운드 작업입니다.
/// 선택 화면은 Loaded∪선택 ID, 모니터 화면은 선택 ID만 읽습니다.
/// 메타데이터 오류 후에는 연결을 버려 다음 요청에서 재접속하고, 세션 자체는 변경하지 않습니다.
fn worker(path: PathBuf, commands: mpsc::Receiver<Query>, results: mpsc::Sender<Update>) {
    let mut client = None;
    while let Ok(query) = commands.recv() {
        let started = Instant::now();
        logging::event(
            "refresh_start",
            json!({"candidates":query.candidates,"selected_count":query.selected.len()}),
        );
        let operation = (|| -> Result<Update> {
            if client.is_none() {
                client = Some(Client::connect(&path)?);
            }
            let client = client.as_mut().unwrap();
            let loaded = if query.candidates {
                Some(client.loaded_ids()?)
            } else {
                None
            };
            // HashSet으로 Loaded와 선택 ID의 중복을 없애 같은 세션을 한 번만 조회합니다.
            let ids: HashSet<String> = loaded
                .iter()
                .flatten()
                .cloned()
                .chain(query.selected)
                .collect();
            let mut rows = Vec::new();
            for id in ids {
                let result = client.read_thread(&id).map_err(|e| format!("{e:#}"));
                rows.push((id, result, Utc::now()));
            }
            let mut token_usage: BTreeMap<_, _> = client
                .token_usage()
                .iter()
                .filter(|(id, _)| {
                    rows.iter()
                        .any(|(row_id, result, _)| row_id == *id && result.is_ok())
                })
                .map(|(id, usage)| (id.clone(), usage.clone()))
                .collect();
            for (id, result, _) in &rows {
                let Ok(thread) = result else { continue };
                // API 알림이 있으면 우선 사용하고, 없을 때만 검증된 해당 파일을 읽습니다.
                if token_usage.contains_key(id) {
                    continue;
                }
                match crate::rollout::context(thread) {
                    Ok(Some(usage)) => {
                        token_usage.insert(id.clone(), usage);
                    }
                    Ok(None) => {}
                    Err(error) => logging::event(
                        "context_read_failed",
                        json!({"thread_id":id.chars().take(128).collect::<String>(),"failure":logging::failure(&error)}),
                    ),
                }
            }
            // 부모는 제목·관계만 읽고 선택 대상/컨텍스트 조회 대상에 추가하지 않습니다.
            let mut seen: HashSet<_> = rows.iter().map(|(id, _, _)| id.clone()).collect();
            let mut parents: Vec<_> = rows
                .iter()
                .filter_map(|(_, r, _)| {
                    r.as_ref()
                        .ok()
                        .and_then(Thread::parent_id)
                        .map(str::to_owned)
                })
                .collect();
            let mut reads = 0;
            while let Some(id) = parents.pop() {
                if !seen.insert(id.clone()) {
                    continue;
                }
                if reads >= 32 {
                    break;
                }
                reads += 1;
                let result = client.read_thread(&id).map_err(|e| format!("{e:#}"));
                if let Ok(t) = &result
                    && let Some(parent) = t.parent_id()
                {
                    parents.push(parent.to_owned());
                }
                rows.push((id, result, Utc::now()));
            }
            Ok(Update {
                loaded,
                token_usage,
                rows,
                error: None,
            })
        })();
        let update = match operation {
            Ok(update) => {
                if update.rows.iter().any(|(_, r, _)| r.is_err()) {
                    // 기존 연결과 그 연결의 토큰 캐시를 함께 버려 다음 요청에서 새로 연결합니다.
                    client = None;
                }
                update
            }
            Err(e) => {
                logging::event("refresh_failed", json!({"failure":logging::failure(&e)}));
                client = None;
                Update {
                    loaded: None,
                    rows: Vec::new(),
                    token_usage: BTreeMap::new(),
                    error: Some(format!("{e:#}")),
                }
            }
        };
        logging::event(
            "refresh_end",
            json!({"elapsed_ms":started.elapsed().as_millis(),"loaded_count":update.loaded.as_ref().map(Vec::len),"read_count":update.rows.len(),"failed_count":update.rows.iter().filter(|(_,r,_)| r.is_err()).count(),"ok":update.error.is_none()}),
        );
        if results.send(update).is_err() {
            break;
        }
    }
}

/// 계정 한도 전용 연결로 조회 요청을 처리해 느린 계정 서비스가 세션 조회를 막지 않게 합니다.
/// 오류 후에는 다음 요청에서 재접속합니다. 60초 간격 조절은 UI 루프가 담당합니다.
fn rate_limit_worker(
    path: PathBuf,
    commands: mpsc::Receiver<()>,
    results: mpsc::Sender<RateLimitUpdate>,
) {
    let mut client = None;
    while commands.recv().is_ok() {
        let result = (|| -> Result<AccountRateLimits> {
            if client.is_none() {
                client = Some(Client::connect(&path)?);
            }
            client.as_mut().unwrap().rate_limits()
        })();
        logging::event(
            "quota_refresh",
            json!({"ok":result.is_ok(),"weekly_windows":result.as_ref().ok().map(|limits| limits.weekly_windows().len()),"failure":result.as_ref().err().map(logging::failure)}),
        );
        if result.is_err() {
            client = None;
        }
        let update = RateLimitUpdate {
            result: result.map_err(|error| format!("{error:#}")),
            checked: Utc::now(),
        };
        if results.send(update).is_err() {
            break;
        }
    }
}

/// 기본 언어(한국어)로 TUI를 실행하는 편의 함수입니다.
pub fn run(socket: PathBuf) -> Result<()> {
    run_with_language(socket, Language::default())
}

/// 메모리 선택·백그라운드 조회·화면 그리기·키 입력을 조율하는 TUI 실행 함수입니다.
/// 조회 완료 후 세션 5초/계정 60초 간격으로 다시 요청하며 busy 플래그로 중복 요청을 막습니다.
/// 대화 조회는 화면 진입·페이지 이동·수동 갱신 때만 요청하며 본문을 파일에 저장하지 않습니다.
/// 매 실행마다 빈 선택과 전체 기간으로 시작하며 선택 파일을 읽거나 쓰지 않습니다.
pub fn run_with_language(socket: PathBuf, lang: Language) -> Result<()> {
    anyhow::ensure!(
        io::stdout().is_terminal() && io::stdin().is_terminal(),
        lang.text(Text::Terminal)
    );
    let mut selection = Selection::default();
    // 세 worker마다 명령/결과 채널을 따로 만듭니다. 연결도 각 worker가 독립적으로 소유합니다.
    // 채널이 닫히면 worker는 다음 수신/전송에서 종료를 감지합니다. UI는 join으로 종료를 기다리지 않습니다.
    // 앱 프로세스가 끝나면 진행 중인 worker도 함께 끝나므로 모든 조회의 완료를 보장하지 않습니다.
    let (commands, receiver) = mpsc::channel();
    let (sender, results) = mpsc::channel();
    let (quota_commands, quota_receiver) = mpsc::channel();
    let (quota_sender, quota_results) = mpsc::channel();
    let (history_commands, history_receiver) = mpsc::channel();
    let (history_sender, history_results) = mpsc::channel();
    let history_socket = socket.clone();
    std::thread::spawn(move || {
        crate::history::worker(history_socket, lang, history_receiver, history_sender)
    });
    let mut history: Option<crate::history::View> = None;
    // 대화 화면을 닫고 다른 세션을 열어도 이 번호는 유지되어 과거 응답과 새 응답을 구분합니다.
    let mut history_generation = 0u64;
    let quota_socket = socket.clone();
    let mut activity = crate::activity::Monitor::new(socket.clone());
    // move 클로저는 캡처한 연결 경로와 채널의 소유권을 새 OS 스레드로 이동합니다.
    std::thread::spawn(move || worker(socket, receiver, sender));
    std::thread::spawn(move || rate_limit_worker(quota_socket, quota_receiver, quota_sender));
    enable_raw_mode()?;
    // `_guard`는 사용하지 않는 변수처럼 보여도 범위가 끝날 때 Drop으로 화면을 복원합니다.
    let _guard = ScreenGuard;
    execute!(io::stdout(), EnterAlternateScreen)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let mut observations: BTreeMap<String, Observation> = BTreeMap::new();
    let mut threads: BTreeMap<String, Thread> = BTreeMap::new();
    let mut loaded = HashSet::new();
    let mut screen = Screen::Selection;
    let mut collapsed = HashSet::new();
    let mut grouped = false;
    let mut help = None;
    let mut table_state = TableState::default().with_selected(Some(0));
    let mut focus_anchor: Option<String> = None;
    let mut refresh = crate::polling::Schedule::default();
    let mut connection_error = None;
    let mut notice = None;
    let mut expanded: Option<String> = None;
    let detail_scroll = std::cell::Cell::new(0usize);
    let page_step = std::cell::Cell::new(1usize);
    let mut token_usage = BTreeMap::new();
    let mut quota = None;
    let mut quota_refresh = crate::polling::Schedule::default();
    loop {
        let monitor = screen != Screen::Selection;
        let vertical = screen == Screen::Vertical;
        // try_recv는 기다리지 않습니다. 결과가 없으면 바로 다음 UI 처리로 넘어갑니다.
        while let Ok(update) = history_results.try_recv() {
            // as_mut는 현재 View를 수정할 수 있게 빌리고, filter는 세대가 같은 응답만 통과시킵니다.
            // 닫힌 화면이나 이전 페이지의 늦은 결과가 지금 보고 있는 대화를 덮어쓰지 못합니다.
            if let Some(view) = history
                .as_mut()
                .filter(|v| v.generation == update.generation)
            {
                view.busy = false;
                // 대화의 checked는 응답을 처리한 시각이며 실패 결과를 받은 경우에도 갱신됩니다.
                view.checked = Some(
                    Utc::now()
                        .with_timezone(&seoul())
                        .format("%H:%M:%S")
                        .to_string(),
                );
                match update.result {
                    Ok(page) => {
                        view.page = Some(page);
                        view.error = None;
                    }
                    Err(error) => {
                        view.page = None;
                        view.error = Some(format!("{error:#}"));
                    }
                }
            }
        }
        // 1. 필요한 조회를 예약합니다. 결과 대기는 try_recv로 처리해 키 입력을 막지 않습니다.
        if quota_refresh.ready(Instant::now()) {
            quota_commands.send(())?;
            quota_refresh.start();
        }
        while let Ok(update) = quota_results.try_recv() {
            quota_refresh.complete(Instant::now(), Duration::from_secs(60));
            quota = Some(update);
        }
        if refresh.ready(Instant::now()) {
            commands.send(Query {
                candidates: !monitor,
                selected: selection.monitor_ids(),
            })?;
            refresh.start();
        }
        // 2. 완료된 세션 조회를 메모리에 반영합니다. 선택은 이 단계에서 바꾸지 않습니다.
        while let Ok(update) = results.try_recv() {
            refresh.complete(Instant::now(), Duration::from_secs(5));
            connection_error = update.error;
            token_usage = update.token_usage;
            if let Some(ids) = update.loaded {
                loaded = ids.into_iter().collect();
            }
            for (id, result, checked) in update.rows {
                let observation = observations.entry(id.clone()).or_default();
                match result {
                    Ok(thread) => {
                        if threads.get(&id).is_none_or(|old| {
                            old.label() != thread.label()
                                || old.waiting_reason() != thread.waiting_reason()
                                || std::mem::discriminant(&old.status)
                                    != std::mem::discriminant(&thread.status)
                        }) || observation.error.is_some()
                        {
                            logging::event(
                                "thread_status",
                                json!({"thread_id":id.chars().take(128).collect::<String>(),"previous":threads.get(&id).map(|t| t.label()),"status":thread.label(),"raw_type":match &thread.status {Status::NotLoaded => "notLoaded", Status::Idle => "idle", Status::SystemError => "systemError", Status::Active{..} => "active", Status::Unknown => "unknown"},"waiting":thread.waiting_reason(),"subagent":thread.is_subagent()}),
                            );
                        }
                        observation.checked = Some(checked);
                        observation.error = None;
                        threads.insert(id, thread);
                    }
                    Err(error) => observation.error = Some(error),
                }
            }
        }
        let now = Utc::now();
        // 3. 필터는 후보의 표시 여부만 바꿉니다. 모니터 대상은 selection이 계속 보존합니다.
        let candidates = candidate_ids(&loaded, &threads, &selection, now);
        let tree_ids = if monitor {
            selection.monitor_ids()
        } else {
            candidates.iter().map(|id| (*id).clone()).collect()
        };
        activity.tick(&tree_ids);
        let tree_rows = crate::tree::display_rows(&tree_ids, &threads, &collapsed, grouped);
        let count = tree_rows.len();
        if expanded
            .as_deref()
            .is_some_and(|id| !tree_rows.iter().any(|row| row.id == id && !row.reference))
        {
            expanded = None;
            detail_scroll.set(0);
        }
        restore_session_focus(&mut table_state, &mut focus_anchor, &tree_rows, &threads);
        let outside = selection
            .selected_threads
            .iter()
            .filter(|s| !candidates.iter().any(|id| **id == s.thread_id))
            .count();
        let focused_row = table_state
            .selected()
            .and_then(|index| tree_rows.get(index));
        let focused_id = focused_row
            .filter(|row| !row.reference)
            .map(|row| row.id.clone());
        // 4. 현재 메모리 상태로 화면을 그립니다. 이 클로저 안에서 데몬 조회를 하지 않습니다.
        terminal.draw(|frame| {
            if let Some(scroll) = help.as_mut() {
                page_step.set(help::page_height(frame.area().height));
                help::render(frame, lang, &activity.coverage(&tree_ids, lang), scroll);
                return;
            }
            if let Some(view) = &mut history {
                // 대화 화면을 그리더라도 위에서 실행한 세션/계정 조회 예약과 결과 처리는 계속됩니다.
                // 아래 return은 draw 클로저만 끝내며, 바깥 UI 루프나 Codex 작업을 끝내지 않습니다.
                let ko = lang == Language::Kor;
                let title = if ko {
                    "대화 · 저장된 메시지"
                } else {
                    "Conversation · persisted messages"
                };
                let notice = lang.text(Text::HelpHint);
                let mut body = format!(
                    "{notice}\nThread: {} · Page {}\n",
                    clean(&view.id),
                    view.cursors.len()
                );
                if let Some(checked) = &view.checked {
                    body.push_str(&format!("Updated: {checked} KST\n"));
                }
                if view.busy {
                    body.push_str(if ko {
                        "조회 중…\n"
                    } else {
                        "Loading…\n"
                    });
                }
                if let Some(error) = &view.error {
                    body.push_str(&clean(error));
                }
                if let Some(page) = &view.page {
                    if page.messages.is_empty() {
                        body.push_str(if ko {
                            "표시할 메시지 없음"
                        } else {
                            "No messages"
                        });
                    }
                    body.push_str(&page.messages.join("\n"));
                }
                page_step.set(frame.area().height.saturating_sub(2).max(1) as usize);
                render_conversation(frame, &body, title, &mut view.scroll);
                return;
            }
            let mut heading_lines = heading_lines(
                lang,
                monitor,
                selection.list_filter,
                selection.selected_threads.len(),
                outside,
                refresh.busy(),
                frame.area().width.saturating_sub(2) as usize,
            );
            let mut quota_lines: Vec<_> = weekly_lines(quota.as_ref(), lang, now)
                .into_iter()
                .flat_map(|line| {
                    wrapped_lines(&line, frame.area().width.saturating_sub(2) as usize, 0)
                })
                .collect();
            let max_quota_lines = (frame.area().height as usize)
                .saturating_sub(6 + heading_lines.len())
                .max(1);
            if quota_lines.len() > max_quota_lines {
                quota_lines.truncate(max_quota_lines - 1);
                quota_lines.push(Line::raw(lang.text(Text::MoreUsage)));
            }
            if monitor {
                heading_lines = wrap_styled_line(
                    Line::from(vec![
                        Span::styled(
                            lang.text(Text::Monitor),
                            Style::default()
                                .fg(Color::Green)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::raw(format!(
                            " · {}: {}{}",
                            lang.text(Text::Selected),
                            count,
                            if refresh.busy() {
                                format!(" · {}", lang.text(Text::Refreshing))
                            } else {
                                String::new()
                            }
                        )),
                    ]),
                    frame.area().width.saturating_sub(2) as usize,
                );
                quota_lines.clear();
            }
            let mut footer = if monitor {
                wrapped_lines(
                    lang.text(Text::MonitorGuide),
                    frame.area().width as usize,
                    0,
                )
            } else {
                wrapped_lines(
                    lang.text(Text::SelectionFooter),
                    frame.area().width as usize,
                    0,
                )
            };
            if monitor {
                footer.clear();
            }
            if let Some(message) = notice {
                footer.push(Line::styled(
                    lang.text(message),
                    Style::default().fg(Color::Yellow),
                ));
            }
            if let Some(error) = &connection_error {
                footer.push(Line::styled(clean(error), Style::default().fg(Color::Red)));
            }
            if let Some(error) = logging::error() {
                footer.push(Line::styled(
                    clean(&lang.log_error(&error)),
                    Style::default().fg(Color::Red),
                ));
            }
            let areas = Layout::vertical([
                Constraint::Length(if monitor {
                    0
                } else {
                    (2 + heading_lines.len() + quota_lines.len()).min(u16::MAX as usize) as u16
                }),
                Constraint::Min(2),
                Constraint::Length(footer.len().min(u16::MAX as usize) as u16),
            ])
            .split(frame.area());
            heading_lines.extend(quota_lines);
            frame.render_widget(
                Paragraph::new(UiText::from(heading_lines))
                    .block(Block::default().borders(Borders::ALL)),
                areas[0],
            );
            let row_width = areas[1].width.saturating_sub(2) as usize;
            let vertical_quota = vertical.then(|| {
                vertical_quota_lines(
                    quota.as_ref(),
                    lang,
                    now,
                    row_width,
                    areas[1].height.saturating_sub(3).max(1) as usize,
                )
            });
            let header_height = vertical_quota
                .as_ref()
                .map_or(1, |lines| lines.len() as u16);
            let list_top = 1 + header_height;
            let list_height = areas[1].height.saturating_sub(list_top + 1) as usize;
            let separator = (vertical && count > 1 && list_height > 1 + VERTICAL_EXTRA_LINES)
                .then(|| Line::styled("─".repeat(row_width), Style::default().fg(Color::DarkGray)));
            let detail_limit = detail_height_budget(list_height, count)
                .saturating_sub(if vertical { VERTICAL_EXTRA_LINES } else { 0 })
                .saturating_sub(usize::from(separator.is_some()));
            let mut row_heights = Vec::new();
            let rows: Vec<_> = tree_rows
                .iter()
                .enumerate()
                .map(|(index, row)| {
                    let separator = separator.as_ref().filter(|_| index + 1 < count);
                    let id = row.id.as_str();
                    let thread = threads.get(id);
                    let title = if monitor || !loaded.contains(id) {
                        selection
                            .selected_threads
                            .iter()
                            .find(|s| s.thread_id == id)
                            .map(|s| s.title(thread))
                    } else {
                        None
                    }
                    .unwrap_or_else(|| thread.map(Thread::title).unwrap_or_else(|| id.into()));
                    let title = tree_title(row, thread, &title, &collapsed, lang);
                    if row.reference {
                        let label = if lang == Language::Kor {
                            "부모 참고 · 선택 대상 아님"
                        } else {
                            "Parent reference · not a target"
                        };
                        let unavailable = observations.get(id).is_some_and(|o| o.error.is_some())
                            || connection_error.is_some();
                        let note = if unavailable {
                            if lang == Language::Kor {
                                " · 조회 불가"
                            } else {
                                " · unavailable"
                            }
                        } else {
                            ""
                        };
                        let title = clean(&title);
                        let reference = if vertical {
                            let label = if lang == Language::Kor {
                                "참고"
                            } else {
                                "Ref"
                            };
                            format!("[{label}{note}] {title}")
                        } else {
                            format!("                 {title} [{label}{note}]")
                        };
                        let mut lines = vec![Line::styled(
                            fit_title(&reference, row_width),
                            Style::default().fg(Color::Gray).bg(
                                if focused_row.is_some_and(|r| r.id == row.id) {
                                    Color::DarkGray
                                } else {
                                    Color::Reset
                                },
                            ),
                        )];
                        lines.extend(separator.cloned());
                        row_heights.push(lines.len());
                        return row_from_lines(lines);
                    }
                    let observation = observations.get(id);
                    let stale = observation
                        .and_then(|o| o.checked)
                        .is_none_or(|time| (now - time).num_seconds() > 15);
                    let error = connection_error
                        .as_deref()
                        .or_else(|| observation.and_then(|o| o.error.as_deref()));
                    // 조회 오류/15초 초과 지연을 원래 Status보다 먼저 표시해 과거 상태로 오해하지 않게 합니다.
                    let status = if error.is_some() {
                        "Unavailable"
                    } else if stale {
                        "Stale"
                    } else {
                        thread.map(|t| t.label()).unwrap_or("Unavailable")
                    };
                    let checked = observation
                        .and_then(|o| o.checked)
                        .map(|d| d.with_timezone(&seoul()).format("%H:%M:%S").to_string())
                        .unwrap_or_else(|| lang.text(Text::Never).into());
                    let mut detail = error.map(clean).unwrap_or_else(|| {
                        thread
                            .map(|t| format!("{} {}", lang.waiting(t), clean(&t.cwd)))
                            .unwrap_or_default()
                    });
                    let settings = if expanded.as_deref() == Some(id) {
                        let ko = lang == Language::Kor;
                        let label = if ko {
                            "세션 설정 (요청별 실행 정보 아님)"
                        } else {
                            "Session settings (not per-request telemetry)"
                        };
                        detail = format!("{detail} | {label}");
                        Some(session_settings(thread, error.is_none() && !stale, lang))
                    } else {
                        None
                    };
                    let style = match status {
                        "Working" => Style::default().fg(Color::Green),
                        "Ready" => Style::default().fg(Color::Cyan),
                        "Needs input" => Style::default().fg(Color::Yellow),
                        "Error" => Style::default().fg(Color::Red),
                        "Inactive" => Style::default().fg(Color::Gray),
                        "Unavailable" => Style::default().fg(Color::LightRed),
                        "Stale" => Style::default().fg(Color::LightMagenta),
                        _ => Style::default().fg(Color::LightBlue),
                    }
                    .add_modifier(Modifier::BOLD);
                    let extra = activity.view(id, thread, error.is_none() && !stale, lang);
                    let focused = focused_id.as_deref() == Some(id);
                    let is_expanded = expanded.as_deref() == Some(id);
                    let usage = if error.is_none() && !stale {
                        token_usage.get(id)
                    } else {
                        None
                    };
                    let status = match status {
                        "Unavailable" => lang.text(Text::Unavailable),
                        "Stale" => lang.text(Text::Stale),
                        _ => status,
                    };
                    let mut lines = session_row_lines(
                        SessionDisplay {
                            id,
                            title: &title,
                            model_badge: Some(model_badge(thread, error.is_none() && !stale)),
                            activity: Some(&extra),
                            detail_scroll: is_expanded.then_some(&detail_scroll),
                            height_limit: detail_limit,
                            dimmed: thread
                                .and_then(Thread::parent_id)
                                .is_some_and(|parent| !tree_ids.iter().any(|id| id == parent)),
                            status,
                            checked: &checked,
                            detail: &detail,
                            settings,
                            selected: selection.has(id),
                            focused,
                            editable: !monitor,
                            expanded: is_expanded,
                            token_usage: usage,
                        },
                        row_width,
                        lang,
                        style,
                    );
                    if vertical {
                        let highlight = lines[0].style;
                        lines[0] =
                            vertical_title(&clean(&title), row_width, is_expanded, highlight);
                        lines.splice(
                            1..1,
                            [
                                vertical_status(status, &checked, row_width, style),
                                vertical_settings(
                                    thread.filter(|_| error.is_none() && !stale),
                                    row_width,
                                ),
                                vertical_context(usage, row_width),
                            ],
                        );
                    }
                    lines.truncate(
                        list_height
                            .saturating_sub(usize::from(separator.is_some()))
                            .max(1),
                    );
                    lines.extend(separator.cloned());
                    row_heights.push(lines.len());
                    row_from_lines(lines)
                })
                .collect();
            backfill_table_offset(&mut table_state, &row_heights, list_height);
            let header = if let Some(lines) = vertical_quota {
                row_from_lines(lines)
            } else {
                Row::new([Cell::from(if monitor {
                    mini_summary_header(lang, row_width)
                } else {
                    summary_line(
                        Span::raw(format!("{} ", fit(lang.text(Text::Target), 4))),
                        lang.text(Text::Status),
                        {
                            let title_width =
                                row_width.saturating_sub(30 + context_column_width(row_width));
                            let title = if title_width >= 16 {
                                format!("{}Model   ", fit(lang.text(Text::Title), title_width - 8))
                            } else {
                                fit(lang.text(Text::Title), title_width)
                            };
                            Span::raw(format!(" {title} "))
                        },
                        Line::raw(fit("Context", context_column_width(row_width))),
                        (lang.text(Text::Checked), " "),
                        Style::default(),
                    )
                })])
            };
            let table = Table::new(rows, [Constraint::Min(0)])
                .header(header.style(Style::default().fg(Color::Cyan)))
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title(if vertical {
                            title_with_os(lang.text(Text::Vertical))
                        } else if monitor {
                            mini_list_title(
                                lang,
                                &compact_weekly_summary(quota.as_ref(), lang, now, None),
                            )
                        } else {
                            lang.text(if count == 0 {
                                Text::Empty
                            } else {
                                Text::Threads
                            })
                            .into()
                        })
                        .title_bottom(if vertical {
                            lang.text(Text::VerticalGuide)
                        } else if monitor {
                            lang.text(Text::MonitorGuide)
                        } else {
                            lang.text(if grouped {
                                Text::GroupingOn
                            } else {
                                Text::GroupingOff
                            })
                        }),
                );
            frame.render_stateful_widget(table, areas[1], &mut table_state);
            let visible = visible_session_count(&row_heights, table_state.offset(), list_height);
            page_step.set(if expanded.is_some() {
                detail_limit.saturating_sub(2).max(1)
            } else {
                visible
            });
            if count > visible && list_height > 0 {
                let rail = ratatui::layout::Rect::new(
                    areas[1].right().saturating_sub(1),
                    areas[1].y + list_top,
                    1,
                    list_height as u16,
                );
                let mut state = ScrollbarState::new(count.saturating_sub(visible) + 1)
                    .position(table_state.offset())
                    .viewport_content_length(visible);
                frame.render_stateful_widget(
                    Scrollbar::new(ScrollbarOrientation::VerticalRight)
                        .begin_symbol(Some("▲"))
                        .end_symbol(Some("▼"))
                        .thumb_symbol("█")
                        .track_symbol(Some("│"))
                        .style(Style::default().fg(Color::Cyan)),
                    rail,
                    &mut state,
                );
            }
            frame.render_widget(Paragraph::new(footer), areas[2]);
        })?;
        // 5. 키 입력을 최대 100ms 기다립니다. 주기 조회와 렌더링은 다음 루프에서 계속됩니다.
        if event::poll(Duration::from_millis(100))?
            && let Event::Key(key) = event::read()?
        {
            if handle_help_key(key, &mut help, page_step.get()) {
                continue;
            }
            // 모든 화면에서 같은 순서로 닫기/종료를 처리해 하위 보기가 앱을 바로 끝내지 않게 합니다.
            match handle_close_key(key, &mut history, &mut expanded) {
                CloseAction::Quit => break,
                CloseAction::Handled => continue,
                CloseAction::Selection => {
                    logging::event("screen", json!({"mode":"selection"}));
                    screen = Screen::Selection;
                    notice = None;
                    table_state.select(Some(0));
                    focus_anchor = None;
                    refresh.request();
                    continue;
                }
                CloseAction::Unhandled => {}
            }
            // 대화 화면에서는 전용 키만 처리한 뒤 continue하므로 목록의 선택/필터 키가 실행되지 않습니다.
            if let Some(view) = history.as_mut() {
                let mut query = false;
                match key.code {
                    // 방향키/PgUp/PgDn은 받은 페이지 안의 표시 줄만 이동하며 네트워크 요청은 하지 않습니다.
                    // saturating_add/sub는 u16의 범위를 넘거나 0 아래로 내려가도 값이 순환하지 않게 합니다.
                    KeyCode::Home => view.scroll = 0,
                    KeyCode::End => view.scroll = u16::MAX,
                    KeyCode::Down => view.scroll = view.scroll.saturating_add(1),
                    KeyCode::Up => view.scroll = view.scroll.saturating_sub(1),
                    KeyCode::PageDown => {
                        view.scroll = view
                            .scroll
                            .saturating_add(page_step.get().min(u16::MAX as usize) as u16)
                    }
                    KeyCode::PageUp => {
                        view.scroll = view
                            .scroll
                            .saturating_sub(page_step.get().min(u16::MAX as usize) as u16)
                    }
                    KeyCode::Char('r' | 'ㄱ') if !view.busy => {
                        // cursor=None인 첫 페이지가 최신 20턴입니다. r은 과거 페이지 방문 기록도 초기화합니다.
                        view.cursors = vec![None];
                        view.page = None;
                        query = true;
                    }
                    KeyCode::Char('n' | 'ㅜ') if !view.busy => {
                        // API의 다음 cursor는 더 오래된 페이지를 가리킵니다. 화면 스크롤과는 별도 이동입니다.
                        if let Some(cursor) = view.page.as_ref().and_then(|p| p.next.clone()) {
                            // 이미 방문한 cursor가 다시 오면 순환 조회를 막고 기존 페이지에서 오류를 표시합니다.
                            if view.cursors.iter().any(|c| c.as_ref() == Some(&cursor)) {
                                view.error = Some("Repeated history cursor".into());
                            } else {
                                view.cursors.push(Some(cursor));
                                view.page = None;
                                query = true;
                            }
                        }
                    }
                    KeyCode::Char('p' | 'ㅔ') if !view.busy && view.cursors.len() > 1 => {
                        // 방문 cursor를 하나 제거한 뒤 이전에 보던 새 페이지를 다시 읽습니다. 본문 캐시는 아닙니다.
                        view.cursors.pop();
                        view.page = None;
                        query = true;
                    }
                    _ => {}
                }
                if query {
                    // 실제 조회가 필요한 키만 세대를 올려 worker로 보내고 View의 busy/scroll을 갱신합니다.
                    history_generation += 1;
                    history_commands.send(view.query(history_generation))?;
                }
                continue;
            }
            match key.code {
                KeyCode::Char('c' | 'ㅊ') => {
                    if let Some(id) = focused_id {
                        let mut view = crate::history::View::new(id);
                        history_generation += 1;
                        history_commands.send(view.query(history_generation))?;
                        history = Some(view);
                    }
                }
                KeyCode::Down if count > 0 => {
                    detail_scroll.set(0);
                    let index = (table_state.selected().unwrap_or(0) + 1) % count;
                    table_state.select(Some(index));
                    focus_anchor = Some(tree_rows[index].id.clone());
                }
                KeyCode::Up if count > 0 => {
                    detail_scroll.set(0);
                    let index = (table_state.selected().unwrap_or(0) + count - 1) % count;
                    table_state.select(Some(index));
                    focus_anchor = Some(tree_rows[index].id.clone());
                }
                KeyCode::Char('g' | 'ㅎ') => {
                    grouped = !grouped;
                    let rows = crate::tree::display_rows(&tree_ids, &threads, &collapsed, grouped);
                    let index = focused_row
                        .and_then(|row| crate::tree::focus_index(&rows, &row.id, &threads))
                        .or_else(|| (!rows.is_empty()).then_some(0));
                    table_state.select(index);
                    focus_anchor = index.map(|i| rows[i].id.clone());
                }
                KeyCode::Left | KeyCode::Right if grouped => {
                    if let Some(index) = table_state.selected() {
                        let index = crate::tree::navigate(
                            &tree_rows,
                            index,
                            key.code == KeyCode::Right,
                            &mut collapsed,
                        );
                        table_state.select(Some(index));
                        focus_anchor = tree_rows.get(index).map(|row| row.id.clone());
                    }
                }
                KeyCode::PageDown if expanded.is_some() => {
                    detail_scroll.set(detail_scroll.get().saturating_add(page_step.get()));
                }
                KeyCode::PageUp if expanded.is_some() => {
                    detail_scroll.set(detail_scroll.get().saturating_sub(page_step.get()));
                }
                KeyCode::Home if expanded.is_some() => detail_scroll.set(0),
                KeyCode::End if expanded.is_some() => detail_scroll.set(usize::MAX),
                KeyCode::PageDown | KeyCode::PageUp | KeyCode::Home | KeyCode::End if count > 0 => {
                    let current = table_state.selected().unwrap_or(0);
                    let index = match key.code {
                        KeyCode::Home => 0,
                        KeyCode::End => count - 1,
                        KeyCode::PageDown => current.saturating_add(page_step.get()).min(count - 1),
                        _ => current.saturating_sub(page_step.get()),
                    };
                    table_state.select(Some(index));
                    focus_anchor = Some(tree_rows[index].id.clone());
                }
                KeyCode::Enter => {
                    detail_scroll.set(0);
                    if let Some(id) = focused_id {
                        if expanded.as_ref() == Some(&id) {
                            expanded = None;
                        } else {
                            expanded = Some(id);
                        }
                    }
                }
                KeyCode::Tab | KeyCode::Char('v' | 'ㅍ') => {
                    if !monitor && selection.selected_threads.is_empty() {
                        notice = Some(Text::ChooseFirst);
                        logging::event("monitor_blocked", json!({"reason":"no_selection"}));
                    } else {
                        let next = if key.code == KeyCode::Tab {
                            if monitor {
                                Screen::Selection
                            } else {
                                Screen::Mini
                            }
                        } else if vertical {
                            Screen::Mini
                        } else {
                            Screen::Vertical
                        };
                        logging::event(
                            "screen",
                            json!({"mode":match next {
                                Screen::Selection => "selection",
                                Screen::Mini => "monitor",
                                Screen::Vertical => "vertical",
                            }}),
                        );
                        screen = next;
                        notice = None;
                        if !monitor || next == Screen::Selection {
                            expanded = None;
                            table_state.select(Some(0));
                            focus_anchor = None;
                            refresh.request();
                        }
                    }
                }
                KeyCode::Char('f' | 'ㄹ') if !monitor => {
                    selection.list_filter = selection.list_filter.next();
                    logging::event(
                        "filter_changed",
                        json!({"filter":selection.list_filter.label()}),
                    );
                    expanded = None;
                    table_state.select(Some(0));
                    focus_anchor = None;
                }
                KeyCode::Char('f' | 'ㄹ') => notice = Some(Text::SelectionLocked),
                KeyCode::Char('r' | 'ㄱ') => {
                    activity.refresh();
                    logging::event("manual_refresh", json!({}));
                    refresh.request();
                    quota_refresh.request();
                }
                // 모니터에서는 대상을 고정하고, 선택 화면에서만 메모리 선택을 변경합니다.
                KeyCode::Char(' ') => {
                    if monitor {
                        notice = Some(Text::EditSelection);
                    } else if let Some(id) = focused_id.as_deref().filter(|id| selection.has(id)) {
                        selection.remove(id);
                        notice = None;
                        logging::event(
                            "selection_toggle",
                            json!({"thread_id":id.chars().take(128).collect::<String>(),"selected":false}),
                        );
                    } else if let Some(t) = focused_id.as_ref().and_then(|id| threads.get(id)) {
                        selection.toggle(t);
                        notice = None;
                        logging::event(
                            "selection_toggle",
                            json!({"thread_id":t.id.chars().take(128).collect::<String>(),"selected":selection.has(&t.id)}),
                        );
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}
