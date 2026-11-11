use crate::{
    client::Client,
    model::{Thread, clean, seoul},
    selection::{Selection, monitor_rows},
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
    style::{Color, Style},
    widgets::{Block, Borders, Cell, Paragraph, Row, Table, TableState},
};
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
}
#[derive(Default)]
struct Observation {
    checked: Option<DateTime<Utc>>,
    error: Option<String>,
}
struct ScreenGuard;
impl Drop for ScreenGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen, crossterm::cursor::Show);
    }
}

fn worker(path: PathBuf, commands: mpsc::Receiver<Query>, results: mpsc::Sender<Update>) {
    let mut client = None;
    while let Ok(query) = commands.recv() {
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
            Ok(Update {
                loaded,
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
                client = None;
                Update {
                    loaded: None,
                    rows: Vec::new(),
                    error: Some(format!("{e:#}")),
                }
            }
        };
        if results.send(update).is_err() {
            break;
        }
    }
}

pub fn run(socket: PathBuf, path: PathBuf) -> Result<()> {
    anyhow::ensure!(
        io::stdout().is_terminal() && io::stdin().is_terminal(),
        "TUI needs an interactive terminal; use info or list for noninteractive output"
    );
    // Invalid JSON stops before terminal setup and before any save is possible.
    let mut selection =
        Selection::load(&path).with_context(|| format!("Cannot load {}", path.display()))?;
    let (commands, receiver) = mpsc::channel();
    let (sender, results) = mpsc::channel();
    std::thread::spawn(move || worker(socket, receiver, sender));
    enable_raw_mode()?;
    let _guard = ScreenGuard;
    execute!(io::stdout(), EnterAlternateScreen)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let mut observations: BTreeMap<String, Observation> = BTreeMap::new();
    let mut threads = BTreeMap::new();
    let mut loaded = HashSet::new();
    let mut monitor = false;
    let mut table_state = TableState::default().with_selected(Some(0));
    let mut busy = false;
    let mut next_refresh = Instant::now();
    let mut connection_error = None;
    let mut save_error = None;
    loop {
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
            if let Some(ids) = update.loaded {
                loaded = ids.into_iter().collect();
            }
            for (id, result, checked) in update.rows {
                let observation = observations.entry(id.clone()).or_default();
                match result {
                    Ok(thread) => {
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
        terminal.draw(|frame| {
            let areas = Layout::vertical([Constraint::Length(3), Constraint::Min(2), Constraint::Length(4)]).split(frame.area());
            let heading = format!("Codex Session Monitor | {} | {} | selected {} | outside view {}{}", if monitor {"Monitor"} else {"Select loaded threads"}, selection.list_filter.label(), selection.selected_threads.len(), outside, if busy {" | refreshing"} else {""});
            frame.render_widget(Paragraph::new(heading).block(Block::default().borders(Borders::ALL)), areas[0]);
            let display: Vec<_> = if monitor {monitor_rows(&selection,&threads).into_iter().map(|(s,t)| (s.thread_id.as_str(), s.label.as_str(), t)).collect()}
                else {candidates.iter().map(|id| {let t = threads.get(*id); (id.as_str(),t.map(|t| t.title()).unwrap_or("Metadata unavailable"),t)}).collect()};
            let rows = display.into_iter().map(|(id,title,thread)| {
                let observation = observations.get(id);
                let stale = observation.and_then(|o| o.checked).is_none_or(|time| (now-time).num_seconds() > 15);
                let error = connection_error.as_deref().or_else(|| observation.and_then(|o| o.error.as_deref()));
                let status = if error.is_some() {"Unavailable"} else if stale {"Stale"} else {thread.map(|t| t.label()).unwrap_or("Unavailable")};
                let checked = observation.and_then(|o| o.checked).map(|d| d.with_timezone(&seoul()).format("%H:%M:%S").to_string()).unwrap_or_else(|| "never".into());
                let detail = error.map(clean).unwrap_or_else(|| thread.map(|t| format!("{} {}",t.waiting_reason(), clean(&t.cwd))).unwrap_or_default());
                let style = match status {"Working" => Style::default().fg(Color::Green), "Needs input" => Style::default().fg(Color::Yellow), "Error" | "Unavailable" | "Stale" => Style::default().fg(Color::Red), _ => Style::default()};
                Row::new(vec![Cell::from(if selection.has(id) {"[x]"} else {"[ ]"}), Cell::from(status), Cell::from(clean(title)), Cell::from(clean(id)), Cell::from(checked), Cell::from(detail)]).style(style)
            });
            let table = Table::new(rows, [Constraint::Length(3),Constraint::Length(12),Constraint::Percentage(28),Constraint::Length(36),Constraint::Length(8),Constraint::Min(10)])
                .header(Row::new(["", "Status", "Title", "Thread ID", "Checked", "Detail"]).style(Style::default().fg(Color::Cyan)))
                .block(Block::default().borders(Borders::ALL).title(if count == 0 {"No threads in this view"} else {"Threads"}))
                .row_highlight_style(Style::default().bg(Color::DarkGray));
            frame.render_stateful_widget(table, areas[1], &mut table_state);
            let footer = format!("Up/Down: move  Space: select  Enter: monitor  Esc: selection  f: date filter  r: refresh  q: quit\n{}\n{}", save_error.as_deref().unwrap_or("Selection changes are saved automatically."), clean(connection_error.as_deref().unwrap_or("Read-only metadata polling every 5s. Loaded threads are not terminal windows.")));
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
                KeyCode::Char('q') => break,
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => break,
                KeyCode::Down if count > 0 => {
                    table_state.select(Some((table_state.selected().unwrap_or(0) + 1) % count))
                }
                KeyCode::Up if count > 0 => table_state.select(Some(
                    (table_state.selected().unwrap_or(0) + count - 1) % count,
                )),
                KeyCode::Enter => {
                    monitor = true;
                    table_state.select(Some(0));
                    next_refresh = Instant::now();
                }
                KeyCode::Esc => {
                    monitor = false;
                    table_state.select(Some(0));
                    next_refresh = Instant::now();
                }
                KeyCode::Char('f') => {
                    selection.list_filter = selection.list_filter.next();
                    table_state.select(Some(0));
                    changed = true;
                }
                KeyCode::Char('r') => next_refresh = Instant::now(),
                KeyCode::Char(' ') => {
                    if monitor {
                        if let Some(index) = table_state.selected() {
                            selection.selected_threads.remove(index);
                            changed = true;
                        }
                    } else if let Some(t) = table_state
                        .selected()
                        .and_then(|i| candidates.get(i))
                        .and_then(|id| threads.get(*id))
                    {
                        selection.toggle(t);
                        changed = true;
                    }
                }
                _ => {}
            }
            if changed {
                save_error = selection
                    .save(&path)
                    .err()
                    .map(|e| format!("SAVE FAILED (memory only): {e:#}"));
            }
        }
    }
    Ok(())
}
