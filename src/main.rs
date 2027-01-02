mod catalog;
mod model;
mod render;
mod scanner;
mod sessions;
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
    /// Compare explicit pairs of complete Codex session JSONL files
    Sessions {
        #[arg(long, required = true)]
        before: Vec<PathBuf>,
        #[arg(long, required = true)]
        after: Vec<PathBuf>,
    },
    /// Compare paired input-token counts from equivalent runs
    #[command(
        after_help = "Example:\n  tokendiet compare --before 1200,1300,1100 --after 900,950,1000\nPair comma-separated counts in the same order."
    )]
    Compare {
        #[arg(long, value_delimiter = ',', required = true)]
        before: Vec<u32>,
        #[arg(long, value_delimiter = ',', required = true)]
        after: Vec<u32>,
    },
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

    /// Count local text using a model encoding (GPT models require --features tokenizer)
    #[arg(long, global = true, value_enum, default_value = "heuristic")]
    model: tokens::Model,

    /// Output format
    #[arg(short, long, value_enum, default_value_t = OutputFormat::Table, global = true)]
    format: OutputFormat,

    /// Optional custom directory to scan (expects mcp/, skills/, or mcp.json)
    #[arg(short, long, global = true)]
    path: Option<PathBuf>,

    /// Filter output to a specific client (e.g. Antigravity, Claude Code, Claude Desktop)
    #[arg(long, global = true)]
    client: Option<String>,

    /// Show hypothetical savings using fixed catalog percentages and eager loading
    #[arg(long)]
    scenario: bool,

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
    if cli.path.as_ref().is_some_and(|p| !p.is_dir()) {
        clap::Error::raw(
            clap::error::ErrorKind::InvalidValue,
            "--path must point to an existing directory\n",
        )
        .exit();
    }
    #[cfg(not(feature = "tokenizer"))]
    if cli.model != tokens::Model::Heuristic {
        clap::Error::raw(clap::error::ErrorKind::InvalidValue,"GPT models require the tokenizer feature. Rebuild with cargo install --path . --features tokenizer\n").exit();
    }
    if let Some(Commands::Sessions { before, after }) = &cli.command {
        match sessions::compare(before, after, matches!(cli.format, OutputFormat::Json)) {
            Ok(output) => println!("{output}"),
            Err(msg) => {
                clap::Error::raw(clap::error::ErrorKind::InvalidValue, format!("{msg}\n")).exit()
            }
        }
        return;
    }
    if let Some(Commands::Compare { before, after }) = &cli.command {
        if before.len() != after.len() || before.contains(&0) {
            clap::Error::raw(
                clap::error::ErrorKind::InvalidValue,
                "Provide equal numbers of paired runs with positive baseline counts.\n",
            )
            .exit();
        }
        let sum = |values: &[u32]| values.iter().map(|&v| i64::from(v)).sum::<i64>();
        let delta = sum(after) - sum(before);
        let pct = 100.0 * delta as f64 / sum(before) as f64;
        let lower = before.iter().zip(after).filter(|(a, b)| b < a).count();
        let pairs = before.len();
        if matches!(cli.format, OutputFormat::Json) {
            println!(
                "{}",
                serde_json::json!({"basis":"provided_input_counts","pairs":pairs,"lower_pairs":lower,"before":sum(before),"after":sum(after),"change_tokens":delta,"change_percent":pct})
            );
        } else {
            println!("Supplied input tokens: {} -> {} ({delta:+}, {pct:+.1}%)\nLower in {lower}/{pairs} pairs. Other prompt changes can affect this result.",sum(before),sum(after));
        }
        return;
    }
    let mut report = scanner::scan_local_setup(
        cli.path.as_deref(),
        cli.client.as_deref(),
        cli.model,
        cli.scenario,
    );
    if let Some(filter) = &cli.client {
        if filter.trim().is_empty() || report.client_totals.is_empty() {
            clap::Error::raw(clap::error::ErrorKind::InvalidValue,format!("No matching client data for {filter:?}. Run without --client to list detected clients.\n")).exit();
        }
    }
    let narrow = std::env::var("COLUMNS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|&w| w > 0)
        .or_else(|| terminal_size::terminal_size().map(|(w, _)| usize::from(w.0)))
        .filter(|&w| w < 114);
    let use_color = narrow.is_none() && should_use_color(cli.no_color);

    let output = match cli.command {
        Some(Commands::Compare { .. } | Commands::Sessions { .. }) => unreachable!(),
        Some(Commands::Skills { top }) => match cli.format {
            OutputFormat::Json => {
                for summary in &mut report.skills {
                    summary.top_skills.truncate(top);
                }
                serde_json::to_string_pretty(&report.skills)
                    .expect("serializing skills cannot fail")
            }
            OutputFormat::Markdown => render::render_skills_markdown(&report, top),
            OutputFormat::Table => render::render_skills(&report, top, use_color, narrow.is_some()),
        },
        None => match cli.format {
            OutputFormat::Table => {
                render::render_table(&report, use_color, cli.all, narrow.is_some())
            }
            OutputFormat::Json => {
                serde_json::to_string_pretty(&report).expect("serializing AuditReport cannot fail")
            }
            OutputFormat::Markdown => render::render_markdown(&report),
        },
    };

    if !matches!(cli.format, OutputFormat::Json) {
        let model = cli.model.to_possible_value().unwrap();
        let heading = format!(
            "{} | {} | Local text only\n",
            model.get_name(),
            cli.model.method()
        );
        if let (OutputFormat::Table, Some(width)) = (cli.format, narrow) {
            for line in heading.lines().chain(output.lines()) {
                let trimmed = line.trim();
                if trimmed.starts_with(['\u{256d}', '\u{2570}', '\u{2500}']) {
                    continue;
                }
                let compact = trimmed
                    .trim_matches('\u{2502}')
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                println!("{}", textwrap::fill(&compact, width.max(1)));
            }
            return;
        }
        println!("{heading}");
    }
    print!("{output}");
}
