use anyhow::{Result, bail};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand, ValueEnum};
use codex_session_probe::{
    client::{Client, default_socket},
    i18n::{Language, Text},
    logging,
    model::{Range, clean, seoul},
    selection::state_path,
    tui,
};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    version,
    about = "Read-only Codex session monitor. Never starts or resumes sessions."
)]
struct Args {
    #[arg(long, global = true, value_enum, default_value = "kor")]
    lang: Language,
    /// Existing daemon's absolute UDS path; default: CODEX_HOME/app-server-control/app-server-control.sock
    #[arg(long, global = true)]
    socket: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
}
#[derive(Subcommand)]
enum Command {
    /// Connect and print daemon metadata; do not request a session list
    Info,
    /// Read thread metadata once and exit
    List {
        #[arg(long, value_enum, default_value = "stored")]
        scope: Scope,
        #[arg(long, value_enum, default_value = "all")]
        range: Range,
        #[arg(long)]
        json: bool,
    },
    /// Select threads and monitor only the selected IDs
    Tui,
}
#[derive(Clone, Copy, Debug, ValueEnum)]
enum Scope {
    Loaded,
    Stored,
}

fn language_hint(argv: &[std::ffi::OsString]) -> Language {
    let mut args = argv.iter().skip(1);
    let mut lang = Language::default();
    while let Some(arg) = args.next() {
        if arg == "--" {
            break;
        }
        if arg == "--socket" {
            args.next();
            continue;
        }
        let value = if arg == "--lang" {
            args.next().and_then(|v| v.to_str())
        } else {
            arg.to_str().and_then(|v| v.strip_prefix("--lang="))
        };
        if let Some(value) = value {
            lang = Language::from_str(value, false).unwrap_or_default();
        }
    }
    lang
}
fn localized_command(lang: Language) -> clap::Command {
    let ko = lang == Language::Kor;
    let command = Args::command()
        .about(lang.text(Text::About))
        .mut_arg("lang", |a| {
            a.help(if ko {
                "표시 언어 (기본: 한국어, eng: 영어)"
            } else {
                "Display language (kor: Korean, eng: English)"
            })
        })
        .mut_arg("socket", |a| {
            a.help(if ko {
                "기존 데몬의 절대 UDS 경로"
            } else {
                "Absolute UDS path of an existing daemon"
            })
        });
    let command = command
        .mut_subcommand("info", |c| {
            c.about(if ko {
                "데몬 연결 정보 조회 (세션 목록 요청 없음)"
            } else {
                "Print daemon metadata without requesting sessions"
            })
        })
        .mut_subcommand("tui", |c| {
            c.about(if ko {
                "세션 선택 및 상태 모니터링"
            } else {
                "Select threads and monitor their status"
            })
        })
        .mut_subcommand("list", |c| {
            c.about(if ko {
                "세션 정보를 한 번 조회한 뒤 종료"
            } else {
                "Read thread metadata once and exit"
            })
            .mut_arg("scope", |a| {
                a.help(if ko {
                    "조회 범위: loaded 또는 stored"
                } else {
                    "Listing scope: loaded or stored"
                })
            })
            .mut_arg("range", |a| {
                a.help(if ko {
                    "생성일 기준 기간"
                } else {
                    "Date range by creation time"
                })
            })
            .mut_arg("json", |a| {
                a.help(if ko {
                    "JSON 형식 출력 (언어와 무관)"
                } else {
                    "Output JSON independent of display language"
                })
            })
        });
    localize_help(command, lang)
}

fn localize_help(command: clap::Command, lang: Language) -> clap::Command {
    if lang == Language::Eng {
        return command;
    }
    let ids: Vec<_> = command
        .get_arguments()
        .map(|arg| arg.get_id().clone())
        .collect();
    let mut command = command;
    for id in ids {
        command = command.mut_arg(id, |arg| arg.help_heading("옵션"));
    }
    command
        .disable_help_flag(true)
        .arg(
            clap::Arg::new("help")
                .short('h')
                .long("help")
                .action(clap::ArgAction::Help)
                .help("도움말 표시")
                .help_heading("옵션"),
        )
        .help_template("{about}\n\n사용법: {usage}\n\n{all-args}")
        .subcommand_help_heading("명령")
        .mut_subcommands(|command| localize_help(command, lang))
}

fn main() -> Result<()> {
    let argv: Vec<_> = std::env::args_os().collect();
    let language = language_hint(&argv);
    let matches = localized_command(language).get_matches_from(argv);
    let args = Args::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
    let lang = args.lang;
    logging::init();
    if let Some(error) = logging::error() {
        eprintln!("{}", lang.log_error(&error));
    }
    let result = run(args);
    logging::event(
        "app_exit",
        serde_json::json!({"ok":result.is_ok(), "failure":result.as_ref().err().map(logging::failure)}),
    );
    if let Some(error) = logging::error() {
        eprintln!("{}", lang.log_error(&error));
    }
    result
}

fn run(args: Args) -> Result<()> {
    let lang = args.lang;
    let socket = args.socket.map(Ok).unwrap_or_else(default_socket)?;
    match args.command.unwrap_or(Command::Tui) {
        Command::Tui => tui::run_with_language(socket, state_path()?, lang),
        Command::Info => {
            let client = Client::connect(&socket)?;
            println!(
                "{}: unix://{}\n{}\n{}",
                lang.text(Text::Endpoint),
                socket.display(),
                serde_json::to_string_pretty(&client.metadata)?,
                lang.text(Text::Connected)
            );
            Ok(())
        }
        Command::List { scope, range, json } => {
            let mut client = Client::connect(&socket)?;
            let mut errors = Vec::new();
            let mut threads = match scope {
                Scope::Stored => client.stored()?,
                Scope::Loaded => {
                    let mut threads = Vec::new();
                    for id in client.loaded_ids()? {
                        match client.read_thread(&id) {
                            Ok(t) => threads.push(t),
                            Err(e) => errors.push(format!("{}: {e:#}", clean(&id))),
                        }
                    }
                    threads
                }
            };
            let now = chrono::Utc::now();
            threads.retain(|t| range.contains(t.created_at, now));
            threads.sort_by_key(|t| std::cmp::Reverse(t.created_at));
            if json {
                println!("{}", serde_json::to_string_pretty(&threads)?);
            } else {
                println!(
                    "{} {} | {}={scope:?} | {}={} | {}=Asia/Seoul",
                    threads.len(),
                    lang.text(Text::Count),
                    lang.text(Text::Scope),
                    lang.text(Text::Range),
                    lang.range(range),
                    lang.text(Text::Timezone)
                );
                for t in &threads {
                    let date = chrono::DateTime::from_timestamp(t.created_at, 0)
                        .map(|d| {
                            d.with_timezone(&seoul())
                                .format("%Y-%m-%dT%H:%M:%S")
                                .to_string()
                        })
                        .unwrap_or_else(|| lang.text(Text::UnknownDate).into());
                    println!(
                        "{date}  {:<11}  {}  {}  {}",
                        t.label(),
                        clean(&t.id),
                        clean(t.title()),
                        lang.waiting(t)
                    );
                }
                if matches!(scope, Scope::Stored) && threads.is_empty() {
                    println!("{}", lang.text(Text::StoredEmpty));
                }
            }
            if !errors.is_empty() {
                bail!("{}:\n{}", lang.text(Text::Partial), errors.join("\n"));
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn language_default_global_option_and_help() {
        assert_eq!(Args::try_parse_from(["probe"]).unwrap().lang, Language::Kor);
        for argv in [
            vec!["probe", "--lang=eng", "tui"],
            vec!["probe", "list", "--lang", "eng"],
        ] {
            assert_eq!(Args::try_parse_from(&argv).unwrap().lang, Language::Eng);
            let argv: Vec<_> = argv.into_iter().map(std::ffi::OsString::from).collect();
            assert_eq!(language_hint(&argv), Language::Eng);
        }
        assert!(Args::try_parse_from(["probe", "--lang=fra"]).is_err());
        assert!(
            localized_command(Language::Kor)
                .render_help()
                .to_string()
                .contains("사용법")
        );
        assert!(
            localized_command(Language::Eng)
                .render_help()
                .to_string()
                .contains("Display language")
        );
    }
}
