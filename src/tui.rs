//! TUI(터미널 화면)의 렌더링, 키 입력, 선택 저장과 두 조회 worker를 연결합니다.
//! 여기의 OS 작업 스레드(std::thread)와 Codex 대화 Thread ID는 서로 다른 개념입니다.
//! mpsc 채널은 UI → 조회 명령, worker → 조회 결과의 소유권을 전달해 공유 가변 상태를 줄입니다.

use crate::{
    client::Client,
    i18n::{Language, Text},
    logging,
    model::{Range, Status, Thread, clean, seoul},
    selection::{Selection, monitor_rows},
    usage::{AccountRateLimits, TokenUsageObservation, TokenUsageSource, compact_tokens},
};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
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

/// UI가 세션 조회 worker에 보내는 명령입니다. candidates=false이면 후보 목록을 조회하지 않습니다.
struct Query {
    candidates: bool,
    selected: Vec<String>,
}

/// 실제 줄바꿈된 행 수로 스크롤 범위를 제한하고 오른쪽에 위치 막대를 그립니다.
/// Paragraph와 같은 폭으로 계산하므로 한글·긴 문장·창 크기 변경에도 위치가 맞습니다.
fn render_conversation(frame: &mut ratatui::Frame, body: &str, title: &str, scroll: &mut u16) {
    let area = frame.area();
    let block = Block::default().borders(Borders::ALL).title(title);
    let inner = block.inner(area);
    let paragraph = Paragraph::new(body).wrap(ratatui::widgets::Wrap { trim: false });
    let total = paragraph.line_count(inner.width);
    let height = usize::from(inner.height);
    let maximum = total.saturating_sub(height).min(u16::MAX as usize);
    *scroll = (*scroll).min(maximum as u16);
    let position = usize::from(*scroll);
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
        "Codex Session Monitor",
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
        Span::raw("  "),
        Span::styled("Tab", bold.fg(Color::Yellow)),
        Span::raw(format!(
            " → {}",
            lang.text(if monitor {
                Text::ToSelection
            } else {
                Text::ToMonitor
            })
        )),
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

// Wrap header text without dropping the mode badge or key colors.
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
struct SessionDisplay<'a> {
    id: &'a str,
    title: &'a str,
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

/// 상세의 Model/Effort를 독립된 줄로 만들고 Effort 값에만 단계별 색상을 적용합니다.
/// 조회 실패·지연이면 이전 설정을 숨기며, 알 수 없는 effort 값은 기본색으로 보존합니다.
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
    let effort = thread.reasoning_effort.as_deref();
    let color = match effort {
        Some("low") => Some(Color::White),
        Some("medium") => Some(Color::Green),
        Some("high") => Some(Color::Yellow),
        Some("xhigh") => Some(Color::Rgb(255, 165, 0)),
        Some("max") => Some(Color::Rgb(255, 95, 0)),
        Some("ultra") => Some(Color::LightMagenta),
        _ => None,
    };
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
            color.map_or_else(Style::default, |color| Style::default().fg(color)),
        ),
    ];
    if matches!(thread.status, Status::NotLoaded) {
        spans.push(Span::raw(if lang == Language::Kor {
            " (최근 저장 설정)"
        } else {
            " (persisted settings)"
        }));
    }
    Line::from(spans)
}

// Keep one table row per session, even when its cell contains several detail lines.
// This lets arrow keys and TableState continue to refer to sessions, not detail lines.
/// 한 세션의 요약과 선택적 상세를 하나의 Table 행으로 만듭니다.
/// 상세가 여러 줄이어도 방향키 선택은 세션 단위이며 회색 포커스 배경은 요약 줄에만 적용합니다.
fn session_row(
    session: SessionDisplay<'_>,
    width: usize,
    lang: Language,
    style: Style,
) -> Row<'static> {
    let mut summary = summary_line(
        selection_marker(session.selected, session.editable),
        session.status,
        &clean(session.title),
        context_summary(session.token_usage, context_column_width(width)),
        (session.checked, if session.expanded { "▼" } else { "▶" }),
        width,
        style,
    );
    // Fill the line so focus covers the summary width, including trailing space.
    summary
        .spans
        .push(Span::raw(" ".repeat(width.saturating_sub(summary.width()))));
    let mut lines = vec![summary.style(if session.focused {
        Style::default().bg(Color::DarkGray)
    } else {
        Style::default()
    })];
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
            let indent = width.saturating_sub(1).min(6);
            for line in wrap_styled_line(settings, width.saturating_sub(indent)) {
                let mut spans = vec![Span::raw(" ".repeat(indent))];
                spans.extend(line.spans);
                lines.push(Line::from(spans));
            }
        }
    }
    let height = lines.len().min(u16::MAX as usize) as u16;
    Row::new([Cell::from(UiText::from(lines))]).height(height)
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

/// 대상·상태·제목·Context·갱신 시각·펼침 표시를 같은 열 배치의 한 줄로 조합합니다.
/// 헤더와 세션 행이 이 함수를 함께 사용해 열 정렬을 맞춥니다.
fn summary_line(
    target: Span<'static>,
    status: &str,
    title: &str,
    context: Line<'static>,
    trailing: (&str, &str),
    width: usize,
    style: Style,
) -> Line<'static> {
    let mut spans = vec![
        target,
        Span::styled(fit(status, 12), style),
        Span::raw(format!(
            " {} ",
            fit(title, width.saturating_sub(30 + context.width()))
        )),
    ];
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

// Account reads may involve a service round trip. Keep their connection and
// 60-second polling independent from the 5-second thread metadata worker.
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
pub fn run(socket: PathBuf, path: PathBuf) -> Result<()> {
    run_with_language(socket, path, Language::default())
}

/// 선택 복원·백그라운드 조회·화면 그리기·키 입력·선택 저장을 조율하는 TUI 실행 함수입니다.
/// 조회 완료 후 세션 5초/계정 60초 간격으로 다시 요청하며 busy 플래그로 중복 요청을 막습니다.
/// 손상된 선택 JSON은 화면 준비 전에 오류로 반환하고, 실행 중 저장 실패는 화면에 표시합니다.
pub fn run_with_language(socket: PathBuf, path: PathBuf, lang: Language) -> Result<()> {
    anyhow::ensure!(
        io::stdout().is_terminal() && io::stdin().is_terminal(),
        lang.text(Text::Terminal)
    );
    // Invalid JSON stops before terminal setup and before any save is possible.
    let mut selection = Selection::load(&path)
        .with_context(|| format!("{}: {}", lang.text(Text::LoadFailed), path.display()))?;
    logging::event(
        "selection_loaded",
        json!({"count":selection.selected_threads.len(),"filter":selection.list_filter.label()}),
    );
    // 송신자/수신자를 각 스레드에 넘깁니다. UI가 종료해 채널이 닫히면 worker도 루프를 끝냅니다.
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
    let mut history_generation = 0u64;
    let quota_socket = socket.clone();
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
    let mut monitor = false;
    let mut table_state = TableState::default().with_selected(Some(0));
    let mut busy = false;
    let mut next_refresh = Instant::now();
    let mut connection_error = None;
    let mut save_error = None;
    let mut notice = None;
    let mut expanded: Option<String> = None;
    let mut token_usage = BTreeMap::new();
    let mut quota = None;
    let mut quota_busy = false;
    let mut next_quota_refresh = Instant::now();
    loop {
        while let Ok(update) = history_results.try_recv() {
            if let Some(view) = history
                .as_mut()
                .filter(|v| v.generation == update.generation)
            {
                view.busy = false;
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
        if !quota_busy && Instant::now() >= next_quota_refresh {
            quota_commands.send(())?;
            quota_busy = true;
        }
        while let Ok(update) = quota_results.try_recv() {
            quota_busy = false;
            next_quota_refresh = Instant::now() + Duration::from_secs(60);
            quota = Some(update);
        }
        if !busy && Instant::now() >= next_refresh {
            commands.send(Query {
                candidates: !monitor,
                selected: selection.monitor_ids(),
            })?;
            busy = true;
        }
        // 2. 완료된 세션 조회를 메모리에 반영합니다. 선택 JSON은 이 단계에서 바꾸지 않습니다.
        while let Ok(update) = results.try_recv() {
            busy = false;
            next_refresh = Instant::now() + Duration::from_secs(5);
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
        let mut candidates: Vec<_> = loaded
            .iter()
            .filter(|id| {
                threads
                    .get(*id)
                    .is_none_or(|t| selection.list_filter.contains(t.created_at, now))
            })
            .collect();
        candidates.sort_by_key(|id| {
            (
                std::cmp::Reverse(threads.get(*id).map(|t| t.created_at).unwrap_or(i64::MAX)),
                *id,
            )
        });
        let count = if monitor {
            selection.selected_threads.len()
        } else {
            candidates.len()
        };
        if count == 0 {
            table_state.select(None);
        } else {
            table_state.select(Some(table_state.selected().unwrap_or(0).min(count - 1)));
        }
        let outside = selection
            .selected_threads
            .iter()
            .filter(|s| !candidates.iter().any(|id| **id == s.thread_id))
            .count();
        let focused_id = table_state.selected().and_then(|index| {
            if monitor {
                selection
                    .selected_threads
                    .get(index)
                    .map(|s| s.thread_id.clone())
            } else {
                candidates.get(index).map(|id| (*id).clone())
            }
        });
        // 4. 현재 메모리 상태로 화면을 그립니다. 이 클로저 안에서 데몬 조회를 하지 않습니다.
        terminal.draw(|frame| {
            if let Some(view) = &mut history {
                let ko = lang == Language::Kor;
                let title = if ko { "대화 · 저장된 메시지" } else { "Conversation · persisted messages" };
                let notice = if ko { "Esc 돌아가기 | ↑/↓ PgUp/PgDn 스크롤 | n/ㅜ 이전 대화 p/ㅔ 복귀 | r/ㄱ 최신 갱신 | q/ㅂ 종료" } else { "Esc back | arrows/PgUp/PgDn scroll | n older p newer | r latest | q quit" };
                let mut body = format!("{notice}\nThread: {} · Page {}\n", clean(&view.id), view.cursors.len());
                if let Some(checked) = &view.checked { body.push_str(&format!("Updated: {checked} KST\n")); }
                if view.busy { body.push_str(if ko { "조회 중…\n" } else { "Loading…\n" }); }
                if let Some(error) = &view.error { body.push_str(&clean(error)); }
                if let Some(page) = &view.page {
                    if page.messages.is_empty() { body.push_str(if ko { "표시할 메시지 없음" } else { "No messages" }); }
                    body.push_str(&page.messages.join("\n"));
                }
                render_conversation(frame, &body, title, &mut view.scroll);
                return;
            }
            let mut heading_lines = heading_lines(
                lang,
                monitor,
                selection.list_filter,
                selection.selected_threads.len(),
                outside,
                busy,
                frame.area().width.saturating_sub(2) as usize,
            );
            let mut quota_lines: Vec<_> = weekly_lines(quota.as_ref(), lang, now)
                .into_iter()
                .flat_map(|line| {
                    wrapped_lines(&line, frame.area().width.saturating_sub(2) as usize, 0)
                })
                .collect();
            let max_quota_lines = (frame.area().height as usize)
                .saturating_sub(11 + heading_lines.len())
                .max(1);
            if quota_lines.len() > max_quota_lines {
                quota_lines.truncate(max_quota_lines - 1);
                quota_lines.push(Line::raw(lang.text(Text::MoreUsage)));
            }
            let areas = Layout::vertical([
                Constraint::Length(
                    (2 + heading_lines.len() + quota_lines.len()).min(u16::MAX as usize) as u16,
                ),
                Constraint::Min(2),
                Constraint::Length(5),
            ])
            .split(frame.area());
            heading_lines.extend(quota_lines);
            frame.render_widget(
                Paragraph::new(UiText::from(heading_lines))
                    .block(Block::default().borders(Borders::ALL)),
                areas[0],
            );
            let display: Vec<_> = if monitor {
                monitor_rows(&selection, &threads)
                    .into_iter()
                    .map(|(s, t)| (s.thread_id.as_str(), s.label.as_str(), t))
                    .collect()
            } else {
                candidates
                    .iter()
                    .map(|id| {
                        let t = threads.get(*id);
                        (
                            id.as_str(),
                            t.map(|t| t.title()).unwrap_or(lang.text(Text::Missing)),
                            t,
                        )
                    })
                    .collect()
            };
            let row_width = areas[1].width.saturating_sub(2) as usize;
            let rows = display.into_iter().map(|(id, title, thread)| {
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
                    let label = if ko { "세션 설정 (요청별 실행 정보 아님)" } else { "Session settings (not per-request telemetry)" };
                    detail = format!("{detail} | {label}");
                    Some(session_settings(thread, error.is_none() && !stale, lang))
                } else { None };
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
                session_row(
                    SessionDisplay {
                        id,
                        title,
                        status: match status {
                            "Unavailable" => lang.text(Text::Unavailable),
                            "Stale" => lang.text(Text::Stale),
                            _ => status,
                        },
                        checked: &checked,
                        detail: &detail,
                        settings,
                        selected: selection.has(id),
                        focused: focused_id.as_deref() == Some(id),
                        editable: !monitor,
                        expanded: expanded.as_deref() == Some(id),
                        token_usage: if error.is_none() && !stale {
                            token_usage.get(id)
                        } else {
                            None
                        },
                    },
                    row_width,
                    lang,
                    style,
                )
            });
            let table =
                Table::new(rows, [Constraint::Min(0)])
                    .header(
                        Row::new([Cell::from(summary_line(
                            Span::styled(
                                format!("{} ", fit(lang.text(Text::Target), 4)),
                                if monitor {
                                    Style::default().fg(Color::Gray)
                                } else {
                                    Style::default()
                                },
                            ),
                            lang.text(Text::Status),
                            lang.text(Text::Title),
                            Line::raw(fit("Context", context_column_width(row_width))),
                            (lang.text(Text::Checked), " "),
                            row_width,
                            Style::default(),
                        ))])
                        .style(Style::default().fg(Color::Cyan)),
                    )
                    .block(Block::default().borders(Borders::ALL).title(lang.text(
                        if count == 0 {
                            Text::Empty
                        } else if monitor {
                            Text::LockedTargets
                        } else {
                            Text::Threads
                        },
                    )));
            frame.render_stateful_widget(table, areas[1], &mut table_state);
            let mut footer: Vec<Line<'static>> = lang
                .text(if monitor {
                    Text::MonitorKeys
                } else {
                    Text::Keys
                })
                .lines()
                .map(|line| Line::raw(line.to_owned()))
                .collect();
            footer.push(Line::styled(
                save_error
                    .as_deref()
                    .unwrap_or_else(|| {
                        lang.text(notice.unwrap_or(if monitor {
                            Text::SelectionLocked
                        } else {
                            Text::Autosave
                        }))
                    })
                    .to_owned(),
                if save_error.is_some() {
                    Style::default().fg(Color::Red)
                } else if notice.is_some() {
                    Style::default().fg(Color::Yellow)
                } else if monitor {
                    Style::default().fg(Color::Gray)
                } else {
                    Style::default()
                },
            ));
            footer.push(Line::raw(clean(
                connection_error
                    .as_deref()
                    .unwrap_or(lang.text(Text::Polling)),
            )));
            footer.push(Line::raw(clean(
                &logging::error()
                    .map(|e| lang.log_error(&e))
                    .unwrap_or_else(|| lang.text(Text::Logs).into()),
            )));
            frame.render_widget(Paragraph::new(footer), areas[2]);
        })?;
        // 5. 키 입력을 최대 100ms 기다립니다. 주기 조회와 렌더링은 다음 루프에서 계속됩니다.
        if event::poll(Duration::from_millis(100))?
            && let Event::Key(key) = event::read()?
        {
            if key.kind != KeyEventKind::Press {
                continue;
            }
            if let Some(view) = history.as_mut() {
                let mut query = false;
                match key.code {
                    KeyCode::Char('q' | 'ㅂ') => break,
                    KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => break,
                    KeyCode::Esc => {
                        history = None;
                        continue;
                    }
                    KeyCode::Down => view.scroll = view.scroll.saturating_add(1),
                    KeyCode::Up => view.scroll = view.scroll.saturating_sub(1),
                    KeyCode::PageDown => view.scroll = view.scroll.saturating_add(10),
                    KeyCode::PageUp => view.scroll = view.scroll.saturating_sub(10),
                    KeyCode::Char('r' | 'ㄱ') if !view.busy => {
                        view.cursors = vec![None];
                        view.page = None;
                        query = true;
                    }
                    KeyCode::Char('n' | 'ㅜ') if !view.busy => {
                        if let Some(cursor) = view.page.as_ref().and_then(|p| p.next.clone()) {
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
                        view.cursors.pop();
                        view.page = None;
                        query = true;
                    }
                    _ => {}
                }
                if query {
                    history_generation += 1;
                    history_commands.send(view.query(history_generation))?;
                }
                continue;
            }
            let mut changed = false;
            match key.code {
                KeyCode::Char('q' | 'ㅂ') => break,
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => break,
                KeyCode::Char('c' | 'ㅊ') => {
                    if let Some(id) = focused_id {
                        let mut view = crate::history::View::new(id);
                        history_generation += 1;
                        history_commands.send(view.query(history_generation))?;
                        history = Some(view);
                    }
                }
                KeyCode::Down if count > 0 => {
                    table_state.select(Some((table_state.selected().unwrap_or(0) + 1) % count))
                }
                KeyCode::Up if count > 0 => table_state.select(Some(
                    (table_state.selected().unwrap_or(0) + count - 1) % count,
                )),
                KeyCode::Enter => {
                    if let Some(id) = focused_id {
                        if expanded.as_ref() == Some(&id) {
                            expanded = None;
                        } else {
                            expanded = Some(id);
                        }
                    }
                }
                KeyCode::Tab => {
                    if !monitor && selection.selected_threads.is_empty() {
                        notice = Some(Text::ChooseFirst);
                        logging::event("monitor_blocked", json!({"reason":"no_selection"}));
                    } else {
                        monitor = !monitor;
                        logging::event(
                            "screen",
                            json!({"mode":if monitor {"monitor"} else {"selection"}}),
                        );
                        notice = None;
                        expanded = None;
                        table_state.select(Some(0));
                        next_refresh = Instant::now();
                    }
                }
                KeyCode::Esc => {
                    if expanded.take().is_some() {
                        continue;
                    }
                    logging::event("screen", json!({"mode":"selection"}));
                    monitor = false;
                    notice = None;
                    table_state.select(Some(0));
                    next_refresh = Instant::now();
                }
                KeyCode::Char('f' | 'ㄹ') if !monitor => {
                    selection.list_filter = selection.list_filter.next();
                    expanded = None;
                    table_state.select(Some(0));
                    changed = true;
                }
                KeyCode::Char('f' | 'ㄹ') => notice = Some(Text::SelectionLocked),
                KeyCode::Char('r' | 'ㄱ') => {
                    logging::event("manual_refresh", json!({}));
                    next_refresh = Instant::now();
                    next_quota_refresh = Instant::now();
                }
                // 모니터에서는 대상을 고정하고, 선택 화면에서만 메모리 선택을 변경합니다.
                KeyCode::Char(' ') => {
                    if monitor {
                        notice = Some(Text::EditSelection);
                    } else if let Some(t) = table_state
                        .selected()
                        .and_then(|i| candidates.get(i))
                        .and_then(|id| threads.get(*id))
                    {
                        selection.toggle(t);
                        notice = None;
                        logging::event(
                            "selection_toggle",
                            json!({"thread_id":t.id.chars().take(128).collect::<String>(),"selected":selection.has(&t.id)}),
                        );
                        changed = true;
                    }
                }
                _ => {}
            }
            // 선택/기간이 바뀐 경우에만 파일 저장을 시도합니다. 실패해도 메모리 선택은 유지합니다.
            if changed {
                let result = selection.save(&path);
                logging::event(
                    "selection_save",
                    json!({"ok":result.is_ok(),"count":selection.selected_threads.len(),"filter":selection.list_filter.label(),"failure":result.as_ref().err().map(logging::failure)}),
                );
                save_error = result
                    .err()
                    .map(|e| format!("{}: {e:#}", lang.text(Text::SaveFailed)));
            }
        }
    }
    Ok(())
}
