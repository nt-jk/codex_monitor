//! Finder 등에서 실행하는 독립 창 진입점. 외부 UI와 진단 로그는 CLI에서만 지정한다.
#![cfg_attr(windows, windows_subsystem = "windows")]

use codex_session_probe::{client::default_socket, i18n::Language, web::desktop};

fn main() -> anyhow::Result<()> {
    desktop::run(default_socket()?, Language::default(), None)
}
