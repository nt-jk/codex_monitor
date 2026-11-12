use anyhow::{Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use codex_session_probe::{
    client::{Client, default_socket},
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

fn main() -> Result<()> {
    let args = Args::parse();
    logging::init();
    if let Some(error) = logging::error() {
        eprintln!("{error}");
    }
    let result = run(args);
    logging::event(
        "app_exit",
        serde_json::json!({"ok":result.is_ok(), "failure":result.as_ref().err().map(logging::failure)}),
    );
    if let Some(error) = logging::error() {
        eprintln!("{error}");
    }
    result
}

fn run(args: Args) -> Result<()> {
    let socket = args.socket.map(Ok).unwrap_or_else(default_socket)?;
    match args.command.unwrap_or(Command::Tui) {
        Command::Tui => tui::run(socket, state_path()?),
        Command::Info => {
            let client = Client::connect(&socket)?;
            println!(
                "Endpoint: unix://{}\n{}\nConnected. No session list requested.",
                socket.display(),
                serde_json::to_string_pretty(&client.metadata)?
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
                    "{} session(s) | scope={scope:?} | range={} | timezone=Asia/Seoul",
                    threads.len(),
                    range.label()
                );
                for t in &threads {
                    let date = chrono::DateTime::from_timestamp(t.created_at, 0)
                        .map(|d| {
                            d.with_timezone(&seoul())
                                .format("%Y-%m-%dT%H:%M:%S")
                                .to_string()
                        })
                        .unwrap_or_else(|| "Unknown date".into());
                    println!(
                        "{date}  {:<11}  {}  {}  {}",
                        t.label(),
                        clean(&t.id),
                        clean(t.title()),
                        t.waiting_reason()
                    );
                }
                if matches!(scope, Scope::Stored) && threads.is_empty() {
                    println!(
                        "Stored result is empty. This does not imply Loaded is empty; Stored 0 vs Loaded 2 remains unresolved."
                    );
                }
            }
            if !errors.is_empty() {
                bail!("Partial metadata read failure:\n{}", errors.join("\n"));
            }
            Ok(())
        }
    }
}
