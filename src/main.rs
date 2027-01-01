mod catalog;
mod model;
mod render;
mod scanner;
mod tokens;

use clap::{Parser, ValueEnum};
use std::io::IsTerminal;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum OutputFormat {
    Table,
    Json,
    Markdown,
}

#[derive(Debug, Parser)]
#[command(
    name = "tokendiet",
    version,
    about = "Audit local AI coding agent configs for per-turn token tax, duplicate MCP servers, and lower-token alternatives."
)]
struct Cli {
    /// Output format
    #[arg(short, long, value_enum, default_value_t = OutputFormat::Table)]
    format: OutputFormat,

    /// Optional custom directory to scan (expects mcp/, skills/, or mcp.json)
    #[arg(short, long)]
    path: Option<PathBuf>,

    /// Disable ANSI colors and decorative styling
    #[arg(long)]
    no_color: bool,
}

fn should_use_color(no_color_flag: bool) -> bool {
    if no_color_flag || std::env::var_os("NO_COLOR").is_some() {
        return false;
    }
    std::io::stdout().is_terminal()
}

fn main() {
    let cli = Cli::parse();
    let report = scanner::scan_local_setup(cli.path.as_deref());

    let output = match cli.format {
        OutputFormat::Table => render::render_table(&report, should_use_color(cli.no_color)),
        OutputFormat::Json => {
            serde_json::to_string_pretty(&report).expect("serializing AuditReport cannot fail")
        }
        OutputFormat::Markdown => render::render_markdown(&report),
    };

    print!("{output}");
}
