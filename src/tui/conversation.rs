//! 대화의 페이지 이동과 터미널 표시만 담당합니다. 조회 세대는 Reader가 관리합니다.
use crate::{
    history::{Input, Message, Page, Reader},
    i18n::Language,
    model::clean,
};
use anyhow::Result;
use chrono::{DateTime, Utc};

pub(super) struct View {
    pub id: String,
    pub cursors: Vec<Option<String>>,
    pub body: Option<String>,
    pub error: Option<String>,
    pub busy: bool,
    pub scroll: u16,
    pub checked: Option<DateTime<Utc>>,
    next: Option<String>,
}

impl View {
    pub fn new(id: String) -> Self {
        Self {
            id,
            cursors: vec![None],
            body: None,
            next: None,
            error: None,
            busy: false,
            scroll: 0,
            checked: None,
        }
    }

    pub fn request(&mut self, reader: &mut Reader) -> Result<()> {
        reader.request(&self.id, self.cursors.last().cloned().flatten())?;
        self.body = None;
        self.next = None;
        self.error = None;
        self.busy = true;
        self.scroll = 0;
        Ok(())
    }

    pub fn older(&mut self) -> bool {
        let Some(cursor) = self.next.as_ref() else {
            return false;
        };
        if self.cursors.iter().any(|c| c.as_ref() == Some(cursor)) {
            self.error = Some("Repeated history cursor".into());
            return false;
        }
        self.cursors.push(self.next.take());
        true
    }

    pub fn apply(&mut self, result: Result<Page>, lang: Language, now: DateTime<Utc>) {
        self.busy = false;
        self.checked = Some(now);
        match result {
            Ok(page) => {
                self.next = page.next;
                self.body = Some(
                    page.messages
                        .into_iter()
                        .map(|m| format_message(m, lang))
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            }
            Err(error) => self.error = Some(format!("{error:#}")),
        }
    }
}

fn format_message(message: Message, lang: Language) -> String {
    let ko = lang == Language::Kor;
    let (role, text) = match message {
        Message::User(inputs) => {
            let mut text = String::new();
            for input in inputs {
                match input {
                    Input::Text(part) => text.push_str(&part),
                    Input::Attachment => {
                        text.push_str(if ko { " [첨부] " } else { " [attachment] " })
                    }
                }
            }
            ("User", text)
        }
        Message::Agent {
            mut text,
            questions,
        } => {
            for question in questions {
                text.push_str(if ko {
                    "\n[질문 기록 · 현재 처리 여부 미확인] "
                } else {
                    "\n[Recorded question · resolution unknown] "
                });
                text.push_str(&question.title);
                for option in question.options {
                    text.push_str("\n- ");
                    text.push_str(&option);
                }
            }
            ("Codex", text)
        }
    };
    // 기존 메시지당 64 KiB 표시 한도와 UTF-8 경계를 보존합니다.
    let mut end = text.len().min(65536);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let body = text[..end]
        .split('\n')
        .map(clean)
        .collect::<Vec<_>>()
        .join("\n");
    let suffix = if end < text.len() {
        "\n[truncated / 표시 한도 초과]"
    } else {
        ""
    };
    format!("{role}:\n{body}{suffix}\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Question;

    #[test]
    fn localized_messages_keep_utf8_boundaries_and_clean_controls() {
        for lang in [Language::Eng, Language::Kor] {
            let user = format_message(
                Message::User(vec![Input::Text("hello\n\x1b".into()), Input::Attachment]),
                lang,
            );
            assert!(user.starts_with("User:\nhello\n "));
            assert!(user.contains(if lang == Language::Kor {
                "[첨부]"
            } else {
                "[attachment]"
            }));
            let agent = format_message(
                Message::Agent {
                    text: "hi".into(),
                    questions: vec![Question {
                        title: "question".into(),
                        options: vec!["option".into()],
                    }],
                },
                lang,
            );
            assert!(agent.ends_with("question\n- option\n"));
            assert!(agent.contains(if lang == Language::Kor {
                "질문 기록"
            } else {
                "Recorded question"
            }));
            let long = format_message(
                Message::Agent {
                    text: "가".repeat(30000),
                    questions: vec![],
                },
                lang,
            );
            assert_eq!(long.matches('가').count(), 65536 / 3);
            assert!(long.contains("truncated"));
        }
    }

    #[test]
    fn repeated_cursor_preserves_page_without_requesting_again() {
        let mut view = View::new("t".into());
        view.cursors.push(Some("older".into()));
        view.apply(
            Ok(Page {
                messages: vec![],
                next: Some("older".into()),
            }),
            Language::Eng,
            Utc::now(),
        );
        assert!(!view.older());
        assert_eq!(view.cursors.len(), 2);
        assert!(view.error.is_some());
        assert!(view.body.is_some());
    }
}
