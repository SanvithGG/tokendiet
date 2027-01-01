use crate::model::AuditReport;

struct Palette {
    color: bool,
}

impl Palette {
    fn paint(&self, code: &str, text: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    fn bold(&self, text: &str) -> String {
        self.paint("1", text)
    }

    fn dim(&self, text: &str) -> String {
        self.paint("2", text)
    }

    fn cyan(&self, text: &str) -> String {
        self.paint("1;36", text)
    }

    fn green(&self, text: &str) -> String {
        self.paint("32", text)
    }

    fn bold_green(&self, text: &str) -> String {
        self.paint("1;32", text)
    }

    fn yellow(&self, text: &str) -> String {
        self.paint("33", text)
    }

    fn red(&self, text: &str) -> String {
        self.paint("1;31", text)
    }
}

fn fmt_num(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

/// Renders a visual progress bar using linear scale for summary percentages.
fn linear_bar(value: usize, max: usize, width: usize) -> String {
    if max == 0 || value == 0 {
        return "░".repeat(width);
    }
    let filled = ((value as f64 / max as f64) * width as f64)
        .round()
        .clamp(1.0, width as f64) as usize;
    format!("{}{}", "█".repeat(filled), "░".repeat(width - filled))
}

/// Renders a square-root-scaled bar so skewed distributions (e.g. one 300-tool server
/// alongside several 20-tool servers) remain readable instead of collapsing to 1 cell.
fn share_bar(value: usize, max: usize, width: usize) -> String {
    if max == 0 || value == 0 {
        return "░".repeat(width);
    }
    let ratio = (value as f64 / max as f64).sqrt();
    let filled = (ratio * width as f64).round().clamp(1.0, width as f64) as usize;
    format!("{}{}", "█".repeat(filled), "░".repeat(width - filled))
}

fn severity_color<'a>(p: &'a Palette, tokens: usize, is_dup: bool) -> impl Fn(&str) -> String + 'a {
    move |text: &str| {
        if is_dup || tokens >= 15_000 {
            p.red(text)
        } else if tokens >= 5_000 {
            p.yellow(text)
        } else {
            p.green(text)
        }
    }
}

fn fmt_pct(part: usize, total: usize) -> String {
    if total == 0 {
        return "  0%".to_string();
    }
    let pct = (part as f64 / total as f64) * 100.0;
    if pct > 0.0 && pct < 1.0 {
        " <1%".to_string()
    } else {
        format!("{pct:>3.0}%")
    }
}

const RULE_WIDTH: usize = 114;
const BOX_INNER_WIDTH: usize = 86;

/// Pads a box line using plain visible character length so ANSI codes never misalign the border.
fn box_line(p: &Palette, plain_len: usize, content: String) -> String {
    let pad = BOX_INNER_WIDTH.saturating_sub(plain_len);
    format!(
        "  {}{}{}{}\n",
        p.dim("│  "),
        content,
        " ".repeat(pad),
        p.dim("  │")
    )
}

pub fn render_table(report: &AuditReport, use_color: bool) -> String {
    let p = Palette { color: use_color };
    let rule = "─".repeat(RULE_WIDTH);
    let mut out = String::new();

    if report.mcp_servers.is_empty() && report.skills.is_empty() {
        out.push_str(&p.yellow("No local MCP server schemas or skills found.\n"));
        out.push_str("Try `tokendiet --path <dir>` to scan a specific directory.\n");
        return out;
    }

    // Header banner
    out.push('\n');
    out.push_str(&format!(
        "  {} {}  {}\n",
        p.cyan("◆ tokendiet"),
        p.dim(&format!("v{}", env!("CARGO_PKG_VERSION"))),
        p.dim("static AI agent token audit")
    ));
    out.push_str(&format!("  {}\n\n", p.dim(&rule)));

    let max_mcp = report
        .mcp_servers
        .iter()
        .map(|s| s.tokens_per_turn)
        .max()
        .unwrap_or(1);

    if !report.mcp_servers.is_empty() {
        let header = format!(
            "  {:<28} {:<15} {:>5}  {:>9}  {:<13}  {}",
            "MCP SERVER", "CLIENT", "TOOLS", "TOK/TURN", "SHARE", "SUGGESTION"
        );
        out.push_str(&format!("{}\n", p.bold(&header)));
        out.push_str(&format!("  {}\n", p.dim(&rule)));

        for s in &report.mcp_servers {
            let tools = if s.measured {
                s.tool_count.to_string()
            } else {
                "~est".to_string()
            };
            let is_dup = s.duplicate_of.is_some();
            let raw_name = if is_dup {
                format!("{} (dup!)", s.name)
            } else {
                s.name.clone()
            };
            let name_padded = format!("{:<28}", truncate(&raw_name, 28));
            let name_styled = if is_dup {
                p.red(&name_padded)
            } else {
                name_padded
            };

            let share = share_bar(s.tokens_per_turn, max_mcp, 8);
            let pct_str = fmt_pct(s.tokens_per_turn, report.total_tokens_per_turn);
            let paint_sev = severity_color(&p, s.tokens_per_turn, is_dup);
            let tok_str = format!("{:>9}", fmt_num(s.tokens_per_turn));

            let sug = match &s.suggestion {
                Some(sg) => format!(
                    "{} {}",
                    sg.alternative,
                    p.bold_green(&format!("(-{})", fmt_num(sg.estimated_savings_tokens)))
                ),
                None => p.dim("—"),
            };

            out.push_str(&format!(
                "  {} {} {:>5}  {}  {} {}  {}\n",
                name_styled,
                p.dim(&format!("{:<15}", truncate(&s.client, 15))),
                tools,
                paint_sev(&tok_str),
                paint_sev(&share),
                p.dim(&pct_str),
                sug
            ));
        }
        out.push('\n');
    }

    if !report.skills.is_empty() {
        out.push_str(&format!("  {}\n", p.bold("SKILLS FRONTMATTER")));
        out.push_str(&format!("  {}\n", p.dim(&rule)));
        for sk in &report.skills {
            let pct_str = fmt_pct(sk.tokens_per_turn, report.total_tokens_per_turn);
            let share = share_bar(sk.tokens_per_turn, max_mcp, 8);
            out.push_str(&format!(
                "  {:<28} {} {:>5}  {:>9}  {} {}  {}\n",
                "Installed skills",
                p.dim(&format!("{:<15}", truncate(&sk.client, 15))),
                sk.skill_count,
                fmt_num(sk.tokens_per_turn),
                p.dim(&share),
                p.dim(&pct_str),
                p.dim("Prune unused skills to reduce description overhead")
            ));
        }
        out.push('\n');
    }

    let pct = if report.total_tokens_per_turn > 0 {
        (report.total_estimated_savings as f64 / report.total_tokens_per_turn as f64) * 100.0
    } else {
        0.0
    };
    let savings_bar = linear_bar(
        report.total_estimated_savings,
        report.total_tokens_per_turn,
        18,
    );

    // Properly closed summary box (width aligned independent of ANSI codes)
    let border = "─".repeat(BOX_INNER_WIDTH + 4);
    out.push_str(&format!("  {}\n", p.dim(&format!("╭{border}╮"))));

    let line1_val = format!("{} tokens/turn", fmt_num(report.total_tokens_per_turn));
    let line1_note = "(if eagerly loaded)";
    let line1_plain = format!("{:<23}{}  {}", "Schema surface:", line1_val, line1_note);
    out.push_str(&box_line(
        &p,
        line1_plain.chars().count(),
        format!(
            "{:<23}{}  {}",
            "Schema surface:",
            p.bold(&line1_val),
            p.dim(line1_note)
        ),
    ));

    let sav_text = format!("-{} ({:.0}%)", fmt_num(report.total_estimated_savings), pct);
    let dup_text = if report.duplicate_count > 0 {
        format!("{} dup(s)", report.duplicate_count)
    } else {
        "0 dups".to_string()
    };
    let line2_plain = format!(
        "{:<23}{:<18}  {}  {}",
        "Potential MCP savings:", sav_text, savings_bar, dup_text
    );
    out.push_str(&box_line(
        &p,
        line2_plain.chars().count(),
        format!(
            "{:<23}{}  {}  {}",
            "Potential MCP savings:",
            p.bold_green(&format!("{:<18}", sav_text)),
            p.green(&savings_bar),
            if report.duplicate_count > 0 {
                p.red(&dup_text)
            } else {
                p.dim(&dup_text)
            }
        ),
    ));

    out.push_str(&format!("  {}\n", p.dim(&format!("╰{border}╯"))));
    out.push_str(&format!(
        "  {}\n",
        p.dim("Read-only audit · Zero network calls · Secrets skipped via streaming IgnoredAny")
    ));
    out
}

pub fn render_markdown(report: &AuditReport) -> String {
    let mut out = String::new();
    let pct = if report.total_tokens_per_turn > 0 {
        (report.total_estimated_savings as f64 / report.total_tokens_per_turn as f64) * 100.0
    } else {
        0.0
    };

    out.push_str(&format!(
        "### tokendiet Audit — ~{} tokens/turn overhead\n\n",
        fmt_num(report.total_tokens_per_turn)
    ));
    out.push_str("| Source | Client | Tools | Tokens/turn | Suggestion |\n");
    out.push_str("| --- | --- | ---: | ---: | --- |\n");

    for s in &report.mcp_servers {
        let tools = if s.measured {
            s.tool_count.to_string()
        } else {
            "~est".to_string()
        };
        let name = if s.duplicate_of.is_some() {
            format!("`{}` (dup)", s.name)
        } else {
            format!("`{}`", s.name)
        };
        let sug = match &s.suggestion {
            Some(sg) => format!(
                "{} (`-{}`)",
                sg.alternative,
                fmt_num(sg.estimated_savings_tokens)
            ),
            None => "—".to_string(),
        };
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            name,
            s.client,
            tools,
            fmt_num(s.tokens_per_turn),
            sug
        ));
    }

    for sk in &report.skills {
        out.push_str(&format!(
            "| *Installed skills* | {} | {} | {} | Prune unused skills |\n",
            sk.client,
            sk.skill_count,
            fmt_num(sk.tokens_per_turn)
        ));
    }

    out.push_str(&format!(
        "\n**Potential MCP savings:** `-{}` tokens/turn (**{:.0}%** reduction)\n",
        fmt_num(report.total_estimated_savings),
        pct
    ));
    out
}

fn truncate(s: &str, max_len: usize) -> String {
    if s.chars().count() <= max_len {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max_len.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}
