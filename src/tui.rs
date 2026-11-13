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
    widgets::{Block, Borders, Cell, Paragraph, Row, Table, TableState},
};
use serde_json::json;
use std::{
    collections::{BTreeMap, HashSet},
    io::{self, IsTerminal},
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

struct Query {
    candidates: bool,
    selected: Vec<String>,
}
struct Update {
    loaded: Option<Vec<String>>,
    rows: Vec<(String, std::result::Result<Thread, String>, DateTime<Utc>)>,
    error: Option<String>,
    token_usage: BTreeMap<String, TokenUsageObservation>,
}
struct RateLimitUpdate {
    result: std::result::Result<AccountRateLimits, String>,
    checked: DateTime<Utc>,
}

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
    checked: Option<DateTime<Utc>>,
    error: Option<String>,
}
struct ScreenGuard;

struct SessionDisplay<'a> {
    id: &'a str,
    title: &'a str,
    status: &'a str,
    checked: &'a str,
    detail: &'a str,
    selected: bool,
    focused: bool,
    editable: bool,
    expanded: bool,
    token_usage: Option<&'a TokenUsageObservation>,
}

// Keep one table row per session, even when its cell contains several detail lines.
// This lets arrow keys and TableState continue to refer to sessions, not detail lines.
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
    }
    let height = lines.len().min(u16::MAX as usize) as u16;
    Row::new([Cell::from(UiText::from(lines))]).height(height)
}

fn remaining_bar(percent: u8, size: usize) -> String {
    let filled = (usize::from(percent.min(100)) * size + 50) / 100;
    format!("[{}{}]", "█".repeat(filled), "░".repeat(size - filled))
}

fn context_column_width(width: usize) -> usize {
    match width {
        60.. => 14,
        _ => width.saturating_sub(30).min(7),
    }
}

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

fn detail_lines(text: &str, width: usize) -> Vec<Line<'static>> {
    wrapped_lines(text, width, 6)
}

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
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen, crossterm::cursor::Show);
    }
}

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

pub fn run(socket: PathBuf, path: PathBuf) -> Result<()> {
    run_with_language(socket, path, Language::default())
}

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
    let (commands, receiver) = mpsc::channel();
    let (sender, results) = mpsc::channel();
    let (quota_commands, quota_receiver) = mpsc::channel();
    let (quota_sender, quota_results) = mpsc::channel();
    let quota_socket = socket.clone();
    std::thread::spawn(move || worker(socket, receiver, sender));
    std::thread::spawn(move || rate_limit_worker(quota_socket, quota_receiver, quota_sender));
    enable_raw_mode()?;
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
        terminal.draw(|frame| {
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
                let detail = error.map(clean).unwrap_or_else(|| {
                    thread
                        .map(|t| format!("{} {}", lang.waiting(t), clean(&t.cwd)))
                        .unwrap_or_default()
                });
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
        if event::poll(Duration::from_millis(100))?
            && let Event::Key(key) = event::read()?
        {
            if key.kind != KeyEventKind::Press {
                continue;
            }
            let mut changed = false;
            match key.code {
                KeyCode::Char('q' | 'ㅂ') => break,
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => break,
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
