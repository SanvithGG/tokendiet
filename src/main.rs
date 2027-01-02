mod catalog;
mod model;
mod render;
mod scanner;
mod tokens;

use clap::{Parser, Subcommand, ValueEnum};
use std::io::IsTerminal;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum OutputFormat {
    Table,
    Json,
    Markdown,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Rank the heaviest installed skills by frontmatter token cost
    Skills {
        /// Number of skills to show per client
        #[arg(long, default_value_t = 15)]
        top: usize,
    },
}

#[derive(Debug, Parser)]
#[command(
    name = "tokendiet",
    version,
    about = "Audit local AI coding agent configs for per-turn token tax, duplicate MCP servers, and lower-token alternatives."
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Output format
    #[arg(short, long, value_enum, default_value_t = OutputFormat::Table, global = true)]
    format: OutputFormat,

    /// Optional custom directory to scan (expects mcp/, skills/, or mcp.json)
    #[arg(short, long, global = true)]
    path: Option<PathBuf>,

    /// Filter output to a specific client (e.g. Antigravity, Claude Code, Claude Desktop)
    #[arg(long, global = true)]
    client: Option<String>,

    /// Show all rows including <1% servers with no swap suggestion
    #[arg(long, global = true)]
    all: bool,

    /// Disable ANSI colors and decorative styling
    #[arg(long, global = true)]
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
    let report = scanner::scan_local_setup(cli.path.as_deref(), cli.client.as_deref());
    let use_color = should_use_color(cli.no_color);

    let output = match cli.command {
        Some(Commands::Skills { top }) => match cli.format {
            OutputFormat::Json => {
                let mut skills = report.skills;
                for summary in &mut skills {
                    summary.top_skills.truncate(top);
                }
                serde_json::to_string_pretty(&skills).expect("serializing skills cannot fail")
            }
            OutputFormat::Markdown => render::render_skills_markdown(&report, top),
            OutputFormat::Table => render::render_skills(&report, top, use_color),
        },
        None => match cli.format {
            OutputFormat::Table => render::render_table(&report, use_color, cli.all),
            OutputFormat::Json => {
                serde_json::to_string_pretty(&report).expect("serializing AuditReport cannot fail")
            }
            OutputFormat::Markdown => render::render_markdown(&report),
        },
    };

    print!("{output}");
}
