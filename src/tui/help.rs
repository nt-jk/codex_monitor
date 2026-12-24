//! Help-only layout. Rendering reads supplied text and changes only the scroll position.
use super::wrapped_lines;
use crate::i18n::{Language, Text};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{
        Block, BorderType, Borders, Clear, Padding, Paragraph, Scrollbar, ScrollbarOrientation,
        ScrollbarState,
    },
};

fn key_style() -> Style {
    Style::default()
        .fg(Color::Yellow)
        .add_modifier(Modifier::BOLD)
}

/// Wrap at spaces where possible; split long Korean phrases/tokens by display width.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut result = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let needed =
            Line::raw(&line).width() + usize::from(!line.is_empty()) + Line::raw(word).width();
        if !line.is_empty() && needed > width {
            result.push(std::mem::take(&mut line));
        }
        if Line::raw(word).width() > width {
            let mut parts = wrapped_lines(word, width, 0)
                .into_iter()
                .map(|part| part.to_string())
                .collect::<Vec<_>>();
            line = parts.pop().unwrap_or_default();
            result.extend(parts);
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    if !line.is_empty() {
        result.push(line);
    }
    result
}

fn section(lines: &mut Vec<Line<'static>>, title: &str, width: usize) {
    if !lines.is_empty() {
        lines.push(Line::default());
    }
    for text in wrap(title, width) {
        lines.push(Line::from(Span::styled(
            text,
            Style::default()
                .fg(Color::LightBlue)
                .add_modifier(Modifier::BOLD),
        )));
    }
}

fn shortcut(lines: &mut Vec<Line<'static>>, key: &str, description: &str, width: usize) {
    let column = 16;
    // Stack key and description when two columns would leave little room for text.
    if width < 38 {
        for text in wrap(key, width) {
            lines.push(Line::from(Span::styled(text, key_style())));
        }
        for text in wrap(description, width.saturating_sub(2)) {
            lines.push(Line::from(vec![Span::raw("  "), Span::raw(text)]));
        }
    } else {
        for (index, text) in wrap(description, width - column).into_iter().enumerate() {
            lines.push(Line::from(vec![
                Span::styled(
                    if index == 0 {
                        format!("{key:<column$}")
                    } else {
                        " ".repeat(column)
                    },
                    key_style(),
                ),
                Span::raw(text),
            ]));
        }
    }
}

fn note(lines: &mut Vec<Line<'static>>, text: &str, width: usize) {
    for (index, text) in wrap(text, width.saturating_sub(2)).into_iter().enumerate() {
        lines.push(Line::from(vec![
            Span::styled(
                if index == 0 { "• " } else { "  " },
                Style::default().fg(Color::DarkGray),
            ),
            Span::styled(text, Style::default().fg(Color::Gray)),
        ]));
    }
}

/// Two aligned columns on wide terminals, otherwise the same sections in reading order.
fn content(lang: Language, coverage: &str, width: usize) -> Vec<Line<'static>> {
    let two_columns = width >= 100;
    let gap = 5;
    let column = if two_columns {
        (width - gap) / 2
    } else {
        width
    };
    let mut left = Vec::new();
    for (title, entries) in [
        (
            Text::HelpBrowse,
            &[
                ("↑ / ↓", Text::HelpMove),
                ("← / →", Text::HelpTree),
                ("g", Text::HelpGrouping),
                ("Enter", Text::HelpDetail),
                ("PgUp / PgDn", Text::HelpDetailScroll),
                ("Home / End", Text::HelpEdges),
                ("c", Text::HelpOpenConversation),
                ("r", Text::HelpRefresh),
            ][..],
        ),
        (
            Text::HelpSelection,
            &[
                ("Space", Text::HelpPick),
                ("d", Text::HelpStatusFilter),
                ("f", Text::HelpDates),
                ("Tab", Text::HelpSwitch),
                ("v", Text::HelpVertical),
            ][..],
        ),
        (
            Text::HelpClose,
            &[
                ("Esc", Text::HelpBack),
                ("q", Text::HelpQuit),
                ("Ctrl+C", Text::HelpExit),
            ][..],
        ),
    ] {
        section(&mut left, lang.text(title), column);
        for (key, label) in entries {
            shortcut(&mut left, key, lang.text(*label), column);
            if *key == "f" {
                shortcut(
                    &mut left,
                    "s",
                    if lang == Language::Kor {
                        "유형 필터 · ❯ CLI / ▶ EXEC · Working* 최근 작업 감지, 종료 여부 미확인"
                    } else {
                        "Source · ❯ CLI / ▶ EXEC · Working* recent activity, liveness unknown"
                    },
                    column,
                );
            }
        }
    }
    let mut right = Vec::new();
    section(&mut right, lang.text(Text::HelpConversation), column);
    for (key, label) in [
        ("↑ / ↓", Text::HelpScroll),
        ("PgUp / PgDn", Text::HelpScroll),
        ("Home / End", Text::HelpConversationEdges),
        ("n", Text::HelpOlder),
        ("p", Text::HelpNewer),
        ("r", Text::HelpLatest),
        ("q / Esc", Text::HelpReturn),
    ] {
        shortcut(&mut right, key, lang.text(label), column);
    }
    section(&mut right, lang.text(Text::HelpNotes), column);
    right.push(Line::from(vec![
        Span::styled("[✓] ", Style::default().fg(Color::Cyan)),
        Span::raw(lang.text(Text::Selected)),
    ]));
    right.push(Line::from(vec![
        Span::styled("[ ] ", Style::default().fg(Color::DarkGray)),
        Span::raw(lang.text(Text::HelpUnselected)),
    ]));
    note(
        &mut right,
        if lang == Language::Kor {
            "세로 보기는 제목 아래에 상태·갱신 시각, 모델·Effort, Context 막대·잔여율을 표시합니다. 미니 보기의 모델 옆 ● 색은 Effort를 나타냅니다. 저·중·고 단계는 흰색(low)·초록(medium)·노랑(high), xhigh·max는 두 주황, ultra는 보라입니다. 청록은 장시간 작업 모드인 Persistent를 나타냅니다. Enter로 상세와 활동을 확인합니다."
        } else {
            "Vertical view shows status and update time, Model and Effort, and the Context bar and percentage below the title. In mini view, the ● next to the model shows Effort by color. Low is white, medium green, high yellow, xhigh and max shades of orange, and ultra magenta. Teal marks Persistent mode for long-running work. Enter shows details and activity."
        },
        column,
    );
    note(
        &mut right,
        "● Working · ✓ Ready · ? Needs input · × Error · ○ Inactive · ! Unavailable · ~ Stale",
        column,
    );
    for text in [
        lang.text(Text::SelectionLifetime),
        lang.text(Text::HelpLocked),
        lang.text(Text::Polling),
        coverage,
        lang.text(Text::Logs),
    ] {
        note(&mut right, text, column);
    }
    if !two_columns {
        left.push(Line::default());
        left.extend(right);
        return left;
    }
    let mut lines = Vec::new();
    for index in 0..left.len().max(right.len()) {
        let mut line = left.get(index).cloned().unwrap_or_default();
        let padding = column.saturating_sub(line.width()) + gap;
        line.spans.push(Span::raw(" ".repeat(padding)));
        if let Some(other) = right.get(index) {
            line.spans.extend(other.spans.clone());
        }
        lines.push(line);
    }
    lines
}

/// Same header/footer geometry as render; page keys move one body viewport.
pub(super) fn page_height(height: u16) -> usize {
    let inner = height.saturating_sub(2);
    inner
        .saturating_sub(if inner >= 8 { 2 } else { 0 })
        .saturating_sub(3)
        .max(1) as usize
}

pub(super) fn render(frame: &mut Frame, lang: Language, coverage: &str, scroll: &mut u16) {
    frame.render_widget(Clear, frame.area());
    let full = frame.area();
    let width = full.width.min(116);
    let area = Rect::new(
        full.x + (full.width - width) / 2,
        full.y,
        width,
        full.height,
    );
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(Color::DarkGray))
        .padding(Padding::horizontal(1))
        .title(Line::from(vec![
            Span::styled(" ? ", key_style()),
            Span::styled(
                format!("{} ", lang.text(Text::HelpTitle)),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
    let inner = block.inner(area);
    let regions = Layout::vertical([
        Constraint::Length(if inner.height >= 8 { 2 } else { 0 }),
        Constraint::Min(1),
        Constraint::Length(3),
    ])
    .split(inner);
    let subtitle = Line::styled(
        lang.text(Text::HelpSubtitle),
        Style::default().fg(Color::Gray),
    );
    frame.render_widget(Paragraph::new(subtitle), regions[0]);
    let text_area = Rect {
        width: regions[1].width.saturating_sub(2),
        ..regions[1]
    };
    let lines = content(lang, coverage, text_area.width as usize);
    let total = lines.len();
    let height = usize::from(regions[1].height);
    let maximum = total.saturating_sub(height).min(u16::MAX as usize);
    *scroll = (*scroll).min(maximum as u16);
    let position = usize::from(*scroll);
    let percent = (position * 100).checked_div(maximum).unwrap_or(100);
    frame.render_widget(
        block.title_bottom(Line::styled(
            format!(" {percent}% "),
            Style::default().fg(Color::Cyan),
        )),
        area,
    );
    frame.render_widget(Paragraph::new(lines).scroll((*scroll, 0)), text_area);
    // Controls stay visible while the help body scrolls.
    let controls = vec![
        Line::styled(
            "─".repeat(usize::from(regions[2].width)),
            Style::default().fg(Color::DarkGray),
        ),
        Line::from(vec![
            Span::styled("? / Esc / q", key_style()),
            Span::raw(format!("  {}", lang.text(Text::HelpCloseHint))),
        ]),
        Line::from(vec![
            Span::styled("↑/↓ · PgUp/PgDn", key_style()),
            Span::raw(format!("  {}", lang.text(Text::HelpScrollHint))),
        ]),
    ];
    frame.render_widget(Paragraph::new(controls), regions[2]);
    if maximum > 0 && height > 0 {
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
            regions[1],
            &mut state,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    fn screen(terminal: &Terminal<TestBackend>) -> String {
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    #[test]
    fn help_sections_reflow_without_losing_labels_or_shortcut_colors() {
        for lang in [Language::Kor, Language::Eng] {
            for width in [24, 26, 32, 54, 74, 94, 100, 110] {
                let lines = content(
                    lang,
                    "Extra information checked · a-long-unbroken-description",
                    width,
                );
                let text = lines.iter().map(Line::to_string).collect::<String>();
                let compact: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
                for title in [
                    Text::HelpBrowse,
                    Text::HelpSelection,
                    Text::HelpClose,
                    Text::HelpConversation,
                    Text::HelpNotes,
                    Text::Logs,
                ] {
                    let title: String = lang
                        .text(title)
                        .chars()
                        .filter(|ch| !ch.is_whitespace())
                        .collect();
                    // Two-column composition inserts right-column text between left wrapped lines.
                    if width < 100 {
                        assert!(compact.contains(&title), "{width}: {title}");
                    }
                }
                for line in &lines {
                    assert!(line.width() <= width, "width {width}: {line}");
                }
                assert!(!text.chars().any(|ch| ('ㄱ'..='ㅣ').contains(&ch)));
                for key in [
                    "Enter", "Space", "Tab", "Ctrl+C", "g", "d", "f", "c", "n", "p",
                ] {
                    assert!(
                        lines
                            .iter()
                            .flat_map(|line| &line.spans)
                            .any(|span| span.content.trim() == key
                                && span.style.fg == Some(Color::Yellow)
                                && span.style.add_modifier.contains(Modifier::BOLD)),
                        "{width}: {key}"
                    );
                }
            }
        }
    }

    #[test]
    fn help_render_keeps_controls_and_colors_visible_and_reaches_final_notes() {
        for lang in [Language::Kor, Language::Eng] {
            for width in [32, 60, 80, 104, 118, 160] {
                let mut terminal = Terminal::new(TestBackend::new(width, 24)).unwrap();
                let mut scroll = 0;
                terminal
                    .draw(|frame| render(frame, lang, "COVERAGE", &mut scroll))
                    .unwrap();
                let first = screen(&terminal);
                assert!(first.contains("? / Esc / q"));
                assert!(
                    first
                        .chars()
                        .filter(|ch| !ch.is_whitespace())
                        .collect::<String>()
                        .contains(
                            &lang
                                .text(Text::HelpBrowse)
                                .chars()
                                .filter(|ch| !ch.is_whitespace())
                                .collect::<String>()
                        ),
                    "{width}: {first}"
                );
                assert!(
                    terminal
                        .backend()
                        .buffer()
                        .content
                        .iter()
                        .any(|cell| cell.symbol() == "E"
                            && cell.fg == Color::Yellow
                            && cell.modifier.contains(Modifier::BOLD))
                );
                assert!(
                    terminal
                        .backend()
                        .buffer()
                        .content
                        .iter()
                        .any(|cell| cell.fg == Color::LightBlue)
                );
                scroll = u16::MAX;
                terminal
                    .draw(|frame| render(frame, lang, "COVERAGE", &mut scroll))
                    .unwrap();
                let last = screen(&terminal);
                assert!(last.contains("100%"));
                assert!(last.contains("logs"));
                assert!(last.contains("COVERAGE"));
                assert!(last.contains("? / Esc / q"));
                assert!(last.contains("↑/↓ · PgUp/PgDn"));
                assert!(scroll < u16::MAX);
                // Resize/reflow from the previous endpoint must never leave an empty viewport.
                terminal.backend_mut().resize(60, 80);
                terminal.autoresize().unwrap();
                terminal
                    .draw(|frame| render(frame, lang, "COVERAGE", &mut scroll))
                    .unwrap();
                assert_eq!(scroll, 0);
                assert!(screen(&terminal).contains("logs"));
            }
        }
    }
}
