use crate::model::{AuditReport, McpServerFinding};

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

    fn magenta(&self, text: &str) -> String {
        self.paint("1;35", text)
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

/// Linear horizontal bar using a thin line glyph (`━`/`─`) so stacked rows stay readable.
fn linear_bar(value: usize, total: usize, width: usize) -> String {
    if total == 0 || value == 0 {
        return "─".repeat(width);
    }
    let filled = ((value as f64 / total as f64) * width as f64)
        .round()
        .clamp(1.0, width as f64) as usize;
    format!("{}{}", "━".repeat(filled), "─".repeat(width - filled))
}

/// Red/yellow/green strictly represent **cost** (duplicates get a dedicated magenta DUP tag).
fn cost_color<'a>(p: &'a Palette, tokens: usize) -> impl Fn(&str) -> String + 'a {
    move |text: &str| {
        if tokens >= 15_000 {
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

const RULE_WIDTH: usize = 112;
const BOX_INNER_WIDTH: usize = 86;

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

pub fn render_table(report: &AuditReport, use_color: bool, show_all: bool) -> String {
    let p = Palette { color: use_color };
    let rule = "─".repeat(RULE_WIDTH);
    let mut out = String::new();

    if report.mcp_servers.is_empty() && report.skills.is_empty() {
        out.push_str(&p.yellow("No local MCP server schemas or skills found.\n"));
        out.push_str("Try `tokendiet --path <dir>` to scan a specific directory.\n");
        return out;
    }

    out.push('\n');
    out.push_str(&format!(
        "  {} {}  {}\n",
        p.cyan("◆ tokendiet"),
        p.dim(&format!("v{}", env!("CARGO_PKG_VERSION"))),
        p.dim("static AI agent token audit")
    ));
    out.push_str(&format!("  {}\n\n", p.dim(&rule)));

    let mut hidden_small = 0usize;
    let mut hidden_tokens = 0usize;

    // Group MCP servers & skills per client so totals are never misleadingly conflated.
    for ct in &report.client_totals {
        let ctx_pct = (ct.total_tokens as f64 / 200_000.0) * 100.0;
        let client_header = format!(
            "{}  ({} tok/turn · ~{:.0}% of 200k ctx)",
            ct.client,
            fmt_num(ct.total_tokens),
            ctx_pct
        );
        out.push_str(&format!("  {}\n", p.bold(&client_header)));
        out.push_str(&format!("  {}\n", p.dim(&rule)));

        let client_mcps: Vec<&McpServerFinding> = report
            .mcp_servers
            .iter()
            .filter(|s| s.client == ct.client)
            .collect();

        if !client_mcps.is_empty() {
            let col_header = format!(
                "  {:<31} {:>5}  {:>9}  {:<13}  {}",
                "MCP SERVER", "TOOLS", "TOK/TURN", "SHARE", "SUGGESTION"
            );
            out.push_str(&format!("{}\n", p.dim(&col_header)));

            for s in &client_mcps {
                let pct_val = if ct.total_tokens > 0 {
                    (s.tokens_per_turn as f64 / ct.total_tokens as f64) * 100.0
                } else {
                    0.0
                };
                if !show_all && s.duplicate_of.is_none() && s.suggestion.is_none() && pct_val < 1.0
                {
                    hidden_small += 1;
                    hidden_tokens += s.tokens_per_turn;
                    continue;
                }

                let tools = if s.measured {
                    s.tool_count.to_string()
                } else {
                    "?".to_string()
                };
                let tok_plain = if s.measured {
                    fmt_num(s.tokens_per_turn)
                } else {
                    format!("~{}", fmt_num(s.tokens_per_turn))
                };

                let is_dup = s.duplicate_of.is_some();
                let name_styled = if is_dup {
                    let short = truncate(&s.name, 25);
                    let plain = format!("{short} DUP");
                    let pad = 31usize.saturating_sub(plain.chars().count());
                    format!("{short} {}{}", p.magenta("DUP"), " ".repeat(pad))
                } else {
                    format!("{:<31}", truncate(&s.name, 31))
                };

                let share = linear_bar(s.tokens_per_turn, ct.total_tokens, 8);
                let pct_str = fmt_pct(s.tokens_per_turn, ct.total_tokens);
                let paint_cost = cost_color(&p, s.tokens_per_turn);
                let tok_padded = format!("{tok_plain:>9}");

                let sug = match &s.suggestion {
                    Some(sg) => format!(
                        "{} {}",
                        sg.alternative,
                        p.bold_green(&format!("(-{})", fmt_num(sg.estimated_savings_tokens)))
                    ),
                    None => p.dim("—"),
                };

                out.push_str(&format!(
                    "  {} {:>5}  {}  {} {}  {}\n",
                    name_styled,
                    tools,
                    paint_cost(&tok_padded),
                    paint_cost(&share),
                    p.dim(&pct_str),
                    sug
                ));
            }
        }

        if let Some(sk) = report.skills.iter().find(|k| k.client == ct.client) {
            let share = linear_bar(sk.tokens_per_turn, ct.total_tokens, 8);
            let pct_str = fmt_pct(sk.tokens_per_turn, ct.total_tokens);
            let paint_cost = cost_color(&p, sk.tokens_per_turn);
            let tok_padded = format!("{:>9}", fmt_num(sk.tokens_per_turn));
            out.push_str(&format!(
                "  {:<31} {:>5}  {}  {} {}  {}\n",
                "Installed skills (frontmatter)",
                sk.skill_count,
                paint_cost(&tok_padded),
                paint_cost(&share),
                p.dim(&pct_str),
                p.dim("Run `tokendiet skills` to see heaviest")
            ));
        }

        if hidden_small > 0 {
            out.push_str(&format!(
                "  {}\n",
                p.dim(&format!(
                    "… {hidden_small} small server(s) (<1%, ~{} tok/turn) hidden — pass --all to expand",
                    fmt_num(hidden_tokens)
                ))
            ));
            hidden_small = 0;
            hidden_tokens = 0;
        }

        // Client subtotal line
        let mcp_pct = if ct.mcp_tokens > 0 {
            (ct.mcp_savings as f64 / ct.mcp_tokens as f64) * 100.0
        } else {
            0.0
        };
        if ct.mcp_savings > 0 {
            out.push_str(&format!(
                "  {}\n",
                p.dim(&format!(
                    "Subtotal MCP savings: -{} of {} MCP tokens ({:.0}%)",
                    fmt_num(ct.mcp_savings),
                    fmt_num(ct.mcp_tokens),
                    mcp_pct
                ))
            ));
        }
        out.push('\n');
    }

    // Top 3 highest-impact actions inside the rounded summary box
    let mut top_actions: Vec<&McpServerFinding> = report
        .mcp_servers
        .iter()
        .filter(|s| s.suggestion.is_some())
        .collect();
    top_actions.sort_by(|a, b| {
        b.suggestion
            .as_ref()
            .unwrap()
            .estimated_savings_tokens
            .cmp(&a.suggestion.as_ref().unwrap().estimated_savings_tokens)
    });
    top_actions.truncate(3);

    let border = "─".repeat(BOX_INNER_WIDTH + 4);
    out.push_str(&format!("  {}\n", p.dim(&format!("╭{border}╮"))));

    let title = "TOP ACTIONS";
    out.push_str(&box_line(&p, title.len(), p.bold(title)));

    if top_actions.is_empty() {
        let msg = "No high-impact swaps detected — setup looks lean.";
        out.push_str(&box_line(&p, msg.len(), p.green(msg)));
    } else {
        for (i, s) in top_actions.iter().enumerate() {
            let sg = s.suggestion.as_ref().unwrap();
            let sav = format!("-{}", fmt_num(sg.estimated_savings_tokens));
            let label = format!("{}. {} ({})", i + 1, s.name, s.client);
            let max_alt = BOX_INNER_WIDTH.saturating_sub(label.chars().count() + sav.len() + 6);
            let alt = truncate(&sg.alternative, max_alt);
            let plain = format!("{label} → {alt}  {sav}");
            out.push_str(&box_line(
                &p,
                plain.chars().count(),
                format!(
                    "{} {} {}  {}",
                    p.bold(&label),
                    p.dim("→"),
                    alt,
                    p.bold_green(&sav)
                ),
            ));
        }
    }

    if report.total_mcp_tokens > 0 {
        let mcp_pct =
            (report.total_estimated_savings as f64 / report.total_mcp_tokens as f64) * 100.0;
        let sav_bar = linear_bar(report.total_estimated_savings, report.total_mcp_tokens, 16);
        let sav_txt = format!(
            "-{} of {} MCP ({:.0}%)",
            fmt_num(report.total_estimated_savings),
            fmt_num(report.total_mcp_tokens),
            mcp_pct
        );
        let dup_txt = if report.duplicate_count > 0 {
            format!("{} dup(s)", report.duplicate_count)
        } else {
            "0 dups".to_string()
        };
        let plain = format!("{sav_txt}  {sav_bar}  {dup_txt}");
        out.push_str(&box_line(
            &p,
            plain.chars().count(),
            format!(
                "{}  {}  {}",
                p.bold_green(&sav_txt),
                p.green(&sav_bar),
                if report.duplicate_count > 0 {
                    p.magenta(&dup_txt)
                } else {
                    p.dim(&dup_txt)
                }
            ),
        ));
    }

    out.push_str(&format!("  {}\n", p.dim(&format!("╰{border}╯"))));
    out.push_str(&format!(
        "  {}\n",
        p.dim("Read-only audit · Zero network · ? / ~650 = config-only fallback (no schema on disk) · IgnoredAny skips secrets")
    ));
    out
}

pub fn render_skills(report: &AuditReport, top: usize, use_color: bool) -> String {
    let p = Palette { color: use_color };
    let rule = "─".repeat(78);
    let mut out = String::new();

    if report.skills.is_empty() {
        out.push_str(&p.yellow("No installed skills found.\n"));
        return out;
    }

    out.push('\n');
    out.push_str(&format!(
        "  {} {}  {}\n",
        p.cyan("◆ tokendiet skills"),
        p.dim(&format!("v{}", env!("CARGO_PKG_VERSION"))),
        p.dim(&format!("top {top} heaviest skill descriptions"))
    ));
    out.push_str(&format!("  {}\n\n", p.dim(&rule)));

    for sk in &report.skills {
        out.push_str(&format!(
            "  {}  ({} skills · {} tokens/turn)\n",
            p.bold(&sk.client),
            sk.skill_count,
            fmt_num(sk.tokens_per_turn)
        ));
        out.push_str(&format!("  {}\n", p.dim(&rule)));
        let max_tok = sk.top_skills.first().map(|e| e.tokens).unwrap_or(1);
        for entry in sk.top_skills.iter().take(top) {
            let b = linear_bar(entry.tokens, max_tok, 12);
            let paint_cost = cost_color(&p, entry.tokens * 30);
            out.push_str(&format!(
                "  {:<42}  {:>6} tok  {}\n",
                truncate(&entry.name, 42),
                fmt_num(entry.tokens),
                paint_cost(&b)
            ));
        }
        out.push('\n');
    }

    out
}

pub fn render_markdown(report: &AuditReport) -> String {
    let mut out = String::new();
    let mcp_pct = if report.total_mcp_tokens > 0 {
        (report.total_estimated_savings as f64 / report.total_mcp_tokens as f64) * 100.0
    } else {
        0.0
    };

    out.push_str("### tokendiet Audit\n\n");
    out.push_str("| Source | Client | Tools | Tokens/turn | Suggestion |\n");
    out.push_str("| --- | --- | ---: | ---: | --- |\n");

    for s in &report.mcp_servers {
        let tools = if s.measured {
            s.tool_count.to_string()
        } else {
            "?".to_string()
        };
        let tok = if s.measured {
            fmt_num(s.tokens_per_turn)
        } else {
            format!("~{}", fmt_num(s.tokens_per_turn))
        };
        let name = if s.duplicate_of.is_some() {
            format!("`{}` (DUP)", s.name)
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
            name, s.client, tools, tok, sug
        ));
    }

    for sk in &report.skills {
        out.push_str(&format!(
            "| *Installed skills* | {} | {} | {} | Run `tokendiet skills` |\n",
            sk.client,
            sk.skill_count,
            fmt_num(sk.tokens_per_turn)
        ));
    }

    out.push_str(&format!(
        "\n**Potential MCP savings:** `-{}` of `{}` MCP tokens (**{:.0}%** reduction)\n",
        fmt_num(report.total_estimated_savings),
        fmt_num(report.total_mcp_tokens),
        mcp_pct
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
