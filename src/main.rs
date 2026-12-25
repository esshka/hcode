use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use hcode::commit::Failure;
use hcode::mcp;
use hcode::session::{LookParams, Mode, RunParams, Session};

/// A headless code editor for agents: one script, one transaction.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct Script {
    /// The file with the script (default: stdin)
    file: Option<PathBuf>,
    /// Maximum tokens of the answer
    #[arg(long)]
    budget: Option<usize>,
    /// Never start cargo or a language server, which can run code of the project
    #[arg(long)]
    no_exec: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Run a script that only reads
    Look {
        #[command(flatten)]
        script: Script,
    },
    /// Run a script that can change code
    Run {
        #[command(flatten)]
        script: Script,
        /// What to do with new compiler errors
        #[arg(long, value_enum, default_value_t = Mode::Strict)]
        check: Mode,
        /// Time limit of the compiler in seconds (default 300)
        #[arg(long)]
        timeout: Option<u64>,
        /// Show the difference and write nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Print the language reference
    Spec,
    /// Start the MCP server on stdio
    Mcp {
        /// Directory that the server can open (default: the working directory). Repeatable
        #[arg(long)]
        root: Vec<PathBuf>,
        /// Never start cargo or a language server, which can run code of the project
        #[arg(long)]
        no_exec: bool,
    },
}

impl Script {
    fn text(&self) -> Result<String, String> {
        let Some(file) = &self.file else {
            let mut text = String::new();
            let read = std::io::stdin().read_to_string(&mut text);
            return read.map(|_| text).map_err(|e| e.to_string());
        };
        std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))
    }
}

fn run(command: Command) -> Result<String, Failure> {
    let cwd = Path::new(".");
    let rejected = Failure::Rejected;
    match command {
        Command::Look { script } => {
            let mut session = Session::new(cwd, &[], script.no_exec).map_err(rejected)?;
            let text = script.text().map_err(rejected)?;
            let p = LookParams {
                script: text,
                budget: script.budget,
            };
            session.look(&p).map_err(rejected)
        }
        Command::Run {
            script,
            check,
            timeout,
            dry_run,
        } => {
            let mut session = Session::new(cwd, &[], script.no_exec).map_err(rejected)?;
            session.run(&RunParams {
                script: script.text().map_err(rejected)?,
                check,
                timeout,
                dry_run,
                budget: script.budget,
            })
        }
        Command::Spec => Ok(include_str!("../docs/language.md").trim_end().to_string()),
        Command::Mcp { mut root, no_exec } => {
            if root.is_empty() {
                root.push(cwd.into());
            }
            let session = Session::new(cwd, &root, no_exec).map_err(rejected)?;
            mcp::serve(session).map(|_| String::new()).map_err(rejected)
        }
    }
}

fn main() -> ExitCode {
    let command = Cli::parse().command;
    let only_reads = !matches!(command, Command::Run { .. });
    match run(command) {
        Ok(text) => {
            if !text.is_empty() {
                println!("{text}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            match &e {
                Failure::Rejected(e) if only_reads => eprintln!("{e}"),
                e => eprintln!("{e}"),
            }
            ExitCode::from(match e {
                Failure::Rejected(_) => 1,
                Failure::Failed(_) => 3,
            })
        }
    }
}
