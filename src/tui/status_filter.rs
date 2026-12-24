use super::*;
use ratatui::widgets::{List, ListState};

const OPTIONS: &[&str] = &[
    "ALL",
    "Working",
    "Ready",
    "Needs input",
    "Completed",
    "Error",
    "Failed",
    "Inactive",
    "Recent",
    "Stale",
    "Unavailable",
    "Unknown",
    "Working*",
];

#[derive(Default)]
pub(super) struct Filter {
    hidden: HashSet<&'static str>,
    cursor: Option<usize>,
}

impl Filter {
    fn none_checked(&self) -> bool {
        self.hidden.len() == OPTIONS.len() - 1
    }

    pub fn active(&self) -> bool {
        !self.hidden.is_empty() && !self.none_checked()
    }

    pub fn includes(&self, status: &str) -> bool {
        !self.active() || self.checked(status)
    }

    fn checked(&self, status: &str) -> bool {
        !self.hidden.contains(status)
    }

    pub fn handle(&mut self, key: KeyEvent) -> bool {
        if key.kind != KeyEventKind::Press || key.modifiers.contains(KeyModifiers::CONTROL) {
            return false;
        }
        if self.cursor.is_none() && matches!(key.code, KeyCode::Char('d' | 'ㅇ')) {
            self.cursor = Some(0);
            return true;
        }
        let Some(i) = self.cursor else { return false };
        match key.code {
            KeyCode::Up => self.cursor = Some((i + OPTIONS.len() - 1) % OPTIONS.len()),
            KeyCode::Down => self.cursor = Some((i + 1) % OPTIONS.len()),
            KeyCode::Enter | KeyCode::Esc | KeyCode::Char('q' | 'ㅂ' | 'd' | 'ㅇ')
                if !self.none_checked() =>
            {
                self.cursor = None
            }
            KeyCode::Char(' ') if i == 0 => {
                if !self.hidden.is_empty() {
                    self.hidden.clear();
                } else {
                    self.hidden.extend(&OPTIONS[1..]);
                }
            }
            KeyCode::Char(' ') if self.checked(OPTIONS[i]) => {
                self.hidden.insert(OPTIONS[i]);
            }
            KeyCode::Char(' ') => {
                self.hidden.remove(OPTIONS[i]);
            }
            _ => {}
        }
        true
    }

    pub fn render(&self, frame: &mut ratatui::Frame, lang: Language) -> bool {
        let Some(i) = self.cursor else { return false };
        let items = OPTIONS.iter().enumerate().map(|(index, &name)| {
            let mark = if index == 0 {
                match self.hidden.len() {
                    0 => "x",
                    n if n == OPTIONS.len() - 1 => " ",
                    _ => "-",
                }
            } else if self.checked(name) {
                "x"
            } else {
                " "
            };
            let label = if name == "Needs input" { "Input" } else { name };
            format!("[{mark}] {label}")
        });
        let ko = lang == Language::Kor;
        let title = if self.none_checked() {
            Span::styled(
                if ko {
                    "상태를 하나 이상 체크하세요"
                } else {
                    "Check at least one status"
                },
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            )
        } else {
            Span::raw(if ko { "표시 상태" } else { "Status filter" })
        };
        let block = Block::bordered().title(title).title_bottom(if ko {
            "↑↓ 이동  Space 체크  Enter 닫기"
        } else {
            "↑↓ Move  Space Toggle  Enter Close"
        });
        let list = List::new(items)
            .block(block)
            .highlight_symbol("> ")
            .highlight_style(
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            );
        frame.render_stateful_widget(
            list,
            frame.area(),
            &mut ListState::default().with_selected(Some(i)),
        );
        true
    }
}

#[test]
fn toggle_all_and_combine_statuses() {
    let mut filter = Filter::default();
    let press =
        |filter: &mut Filter, code| assert!(filter.handle(KeyEvent::new(code, KeyModifiers::NONE)));
    press(&mut filter, KeyCode::Char('ㅇ'));
    press(&mut filter, KeyCode::Char(' '));
    assert!(!filter.active());
    for code in [
        KeyCode::Enter,
        KeyCode::Esc,
        KeyCode::Char('q'),
        KeyCode::Char('ㅂ'),
        KeyCode::Char('d'),
        KeyCode::Char('ㅇ'),
        KeyCode::Tab,
        KeyCode::Char('v'),
    ] {
        press(&mut filter, code);
        assert_eq!(filter.cursor, Some(0));
    }
    for lang in [Language::Kor, Language::Eng] {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(32, 18)).unwrap();
        terminal
            .draw(|frame| assert!(filter.render(frame, lang)))
            .unwrap();
        assert_eq!(terminal.backend().buffer()[(1, 0)].fg, Color::Red);
    }
    assert!(
        OPTIONS[1..]
            .iter()
            .all(|name| !filter.checked(name) && filter.includes(name))
    );
    press(&mut filter, KeyCode::Char(' '));
    assert!(OPTIONS[1..].iter().all(|name| filter.checked(name)));
    press(&mut filter, KeyCode::Char(' '));
    for _ in 0..2 {
        press(&mut filter, KeyCode::Down);
        press(&mut filter, KeyCode::Char(' '));
    }
    press(&mut filter, KeyCode::Esc);
    assert!(filter.cursor.is_none());
    assert!(filter.active());
    assert!(filter.includes("Working") && filter.includes("Ready"));
    assert!(!filter.includes("Working*") && !filter.includes("Completed"));
    press(&mut filter, KeyCode::Char('d'));
    press(&mut filter, KeyCode::Char(' '));
    assert!(!filter.active());
}
