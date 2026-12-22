//! 실행 파일의 진입점과 CLI 인수·도움말 처리입니다.
//! Clap의 derive 매크로가 Args/Command를 명령줄 파서로 만들고 실제 동작은 라이브러리에 맡깁니다.

use anyhow::{Result, bail};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand, ValueEnum};
use codex_session_probe::{
    client::{Client, default_socket},
    i18n::{Language, Text},
    logging,
    model::{Range, clean, seoul},
    tui, web,
};
use std::path::PathBuf;

// Args는 프로그램 인수의 자료형이며 derive(Parser)가 파싱 코드를 생성합니다.
// Clap은 문서 주석을 도움말로 쓰므로 기존 옵션의 /// 설명은 그대로 유지합니다.
#[derive(Parser)]
#[command(
    name = env!("CARGO_BIN_NAME"),
    version,
    about = "Read-only Codex session monitor. Never starts or resumes sessions."
)]
struct Args {
    #[arg(long, global = true, value_enum, default_value = "kor")]
    lang: Language,
    /// Existing daemon's absolute UDS path; default: CODEX_HOME/app-server-control/app-server-control.sock
    #[arg(long, global = true)]
    socket: Option<PathBuf>,
    /// Enable developer diagnostic files beside the executable (off by default)
    #[arg(long, global = true)]
    debug_logs: bool,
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
    /// Serve the monitor on a random loopback port
    Web {
        /// Load a trusted external UI directory instead of the embedded UI
        #[arg(long)]
        ui: Option<PathBuf>,
    },
    /// Open the dashboard in a standalone window
    #[cfg(feature = "desktop")]
    App {
        /// Load a trusted external UI directory instead of the embedded UI
        #[arg(long)]
        ui: Option<PathBuf>,
    },
}
#[derive(Clone, Copy, Debug, ValueEnum)]
enum Scope {
    Loaded,
    Stored,
}

/// 도움말을 만들기 전에 명령줄에서 표시 언어만 먼저 읽습니다.
/// `&[OsString]`은 인수 목록을 빌려 보는 형태이며, 실제 유효성 검사는 뒤에서 Clap이 합니다.
fn language_hint(argv: &[std::ffi::OsString]) -> Language {
    let mut args = argv.iter().skip(1);
    let mut lang = Language::default();
    while let Some(arg) = args.next() {
        if arg == "--" {
            break;
        }
        if arg == "--socket" || arg == "--ui" {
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
/// Clap이 생성한 명령 정의에 한·영 도움말을 넣습니다.
/// 옵션 이름과 기본값은 그대로 두고 사용자에게 보이는 설명만 바꿉니다.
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
        .mut_arg("debug_logs", |a| {
            a.help(if ko {
                "개발용 진단 로그 기록 (기본: 꺼짐, EXE 옆 logs 폴더)"
            } else {
                "Enable developer diagnostic logs (default: off, executable folder/logs)"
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
        .mut_subcommand("web", |c| {
            if ko {
                c.about("이 컴퓨터에서만 접속 가능한 웹 모니터 실행")
                    .mut_arg("ui", |a| {
                        a.help("신뢰하는 외부 UI 폴더 사용 (기본은 내장 UI)")
                    })
            } else {
                c
            }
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
    #[cfg(feature = "desktop")]
    let command = command.mut_subcommand("app", |c| {
        if ko {
            c.about("독립 창에서 모니터 실행").mut_arg("ui", |a| {
                a.help("신뢰하는 외부 UI 폴더 사용 (기본은 내장 UI)")
            })
        } else {
            c
        }
    });
    localize_help(command, lang)
}

/// 한국어일 때 옵션 제목·도움말 형식을 바꾸고 하위 명령에도 재귀적으로 적용합니다.
/// `Command`를 값으로 받아 수정된 명령을 반환하므로 호출자가 반환값을 이어서 사용합니다.
fn localize_help(command: clap::Command, lang: Language) -> clap::Command {
    if lang == Language::Eng {
        return command;
    }
    let ids: Vec<_> = command
        .get_arguments()
        .map(|arg| arg.get_id().clone())
        .collect();
    let mut command = command;
    // 위에서 ID를 복사해 모았으므로 명령을 읽는 빌림은 끝났습니다. 이제 명령을 수정할 수 있습니다.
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

/// 프로그램의 시작점: 인수 해석 → 로그 초기화 → 명령 실행 → 종료 결과 기록 순서입니다.
/// `Result<()>`는 성공 시 별도 값 없이 `Ok(())`, 실패 시 오류를 돌려준다는 뜻입니다.
fn main() -> Result<()> {
    let argv: Vec<_> = std::env::args_os().collect();
    let language = language_hint(&argv);
    let matches = localized_command(language).get_matches_from(argv);
    // --help/--version은 위 파서에서 종료하므로 아래 로그 생성이나 데몬 연결을 실행하지 않습니다.
    let args = Args::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
    let lang = args.lang;
    logging::init(args.debug_logs);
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

/// 해석된 명령을 실행합니다. 명령 생략 시 TUI, info는 연결 정보, list는 일회성 목록 조회입니다.
/// Loaded의 개별 조회 실패는 모아 보고하고, Stored 조회 오류는 즉시 반환합니다.
/// 날짜 필터·정렬은 수신 후 로컬에서 적용하며 세션을 생성하거나 재개하지 않습니다.
fn run(args: Args) -> Result<()> {
    let lang = args.lang;
    // Option::map은 값이 있을 때만 변환합니다. 없을 때만 기본 경로를 계산합니다.
    let socket = args.socket.map(Ok).unwrap_or_else(default_socket)?;
    match args.command.unwrap_or(Command::Tui) {
        Command::Tui => tui::run_with_language(socket, lang),
        Command::Web { ui } => web::run(socket, lang, ui),
        #[cfg(feature = "desktop")]
        Command::App { ui } => web::desktop::run(socket, lang, ui),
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
            // retain은 조건에 맞는 원소만 남깁니다. 서버의 목록이나 저장된 선택은 바뀌지 않습니다.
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
                        clean(&t.title()),
                        lang.waiting(t)
                    );
                }
                if matches!(scope, Scope::Stored) && threads.is_empty() {
                    println!("{}", lang.text(Text::StoredEmpty));
                }
            }
            if !errors.is_empty() {
                // 성공한 행을 출력했더라도 일부 ID 조회가 실패했다면 전체 성공으로 종료하지 않습니다.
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
    fn debug_logs_are_opt_in_and_global() {
        assert!(!Args::try_parse_from(["probe"]).unwrap().debug_logs);
        assert!(!Args::try_parse_from(["probe", "info"]).unwrap().debug_logs);
        for argv in [
            vec!["probe", "--debug-logs"],
            vec!["probe", "--debug-logs", "tui"],
            vec!["probe", "info", "--debug-logs"],
            vec!["probe", "list", "--debug-logs"],
        ] {
            assert!(Args::try_parse_from(argv).unwrap().debug_logs);
        }
        for lang in [Language::Kor, Language::Eng] {
            assert!(
                localized_command(lang)
                    .render_help()
                    .to_string()
                    .contains("--debug-logs")
            );
        }
    }
    #[test]
    /// 기본 한국어, 전역 언어 옵션의 위치, 잘못된 언어 및 한·영 도움말을 검증합니다.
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
