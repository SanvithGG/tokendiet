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

/// Linear horizontal bar with **distinct colored fill** and **dim grey empty track**
/// so small values remain visually clear.
fn colored_bar(
    p: &Palette,
    value: usize,
    total: usize,
    width: usize,
    fill_paint: &dyn Fn(&str) -> String,
) -> String {
    if total == 0 || value == 0 {
        return p.dim(&"─".repeat(width));
    }
    let filled = ((value as f64 / total as f64) * width as f64)
        .round()
        .clamp(1.0, width as f64) as usize;
    let empty = width.saturating_sub(filled);
    format!(
        "{}{}",
        fill_paint(&"━".repeat(filled)),
        p.dim(&"─".repeat(empty))
    )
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

enum ClientRow<'a> {
    Mcp(&'a McpServerFinding),
    Skills { count: usize, tokens: usize },
}

impl<'a> ClientRow<'a> {
    fn tokens(&self) -> usize {
        match self {
            ClientRow::Mcp(s) => s.tokens_per_turn,
            ClientRow::Skills { tokens, .. } => *tokens,
        }
    }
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

    // Group MCP servers & skills per client so totals are never misleadingly conflated.
    for ct in &report.client_totals {
        let client_header = format!(
            "{}  ({} tok/turn · if all loaded eagerly)",
            ct.client,
            fmt_num(ct.total_tokens)
        );
        out.push_str(&format!("  {}\n", p.bold(&client_header)));
        out.push_str(&format!("  {}\n", p.dim(&rule)));

        let mut rows: Vec<ClientRow<'_>> = report
            .mcp_servers
            .iter()
            .filter(|s| s.client == ct.client)
            .map(ClientRow::Mcp)
            .collect();
        if let Some(sk) = report.skills.iter().find(|k| k.client == ct.client) {
            rows.push(ClientRow::Skills {
                count: sk.skill_count,
                tokens: sk.tokens_per_turn,
            });
        }
        // Sort MCP servers and skills together by token cost so the true #2 cost stands out.
        rows.sort_by_key(|r| std::cmp::Reverse(r.tokens()));

        let show_share = rows.len() > 1;
        let col_header = if show_share {
            format!(
                "  {:<31} {:>5}  {:>9}  {:<13}  {}",
                "SOURCE", "COUNT", "TOK/TURN", "SHARE", "SUGGESTION"
            )
        } else {
            format!(
                "  {:<31} {:>5}  {:>9}  {}",
                "SOURCE", "COUNT", "TOK/TURN", "SUGGESTION"
            )
        };
        out.push_str(&format!("{}\n", p.dim(&col_header)));

        let mut hidden_count = 0usize;
        let mut hidden_tokens = 0usize;

        for row in &rows {
            match row {
                ClientRow::Mcp(s) => {
                    let pct_val = if ct.total_tokens > 0 {
                        (s.tokens_per_turn as f64 / ct.total_tokens as f64) * 100.0
                    } else {
                        0.0
                    };
                    if !show_all
                        && s.duplicate_of.is_none()
                        && s.suggestion.is_none()
                        && pct_val < 1.0
                    {
                        hidden_count += 1;
                        hidden_tokens += s.tokens_per_turn;
                        continue;
                    }

                    let count_str = if s.measured {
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

                    if show_share {
                        let bar =
                            colored_bar(&p, s.tokens_per_turn, ct.total_tokens, 8, &paint_cost);
                        let pct_str = fmt_pct(s.tokens_per_turn, ct.total_tokens);
                        out.push_str(&format!(
                            "  {} {:>5}  {}  {} {}  {}\n",
                            name_styled,
                            count_str,
                            paint_cost(&tok_padded),
                            bar,
                            p.dim(&pct_str),
                            sug
                        ));
                    } else {
                        out.push_str(&format!(
                            "  {} {:>5}  {}  {}\n",
                            name_styled,
                            count_str,
                            paint_cost(&tok_padded),
                            sug
                        ));
                    }
                }
                ClientRow::Skills { count, tokens } => {
                    let paint_cost = cost_color(&p, *tokens);
                    let tok_padded = format!("{:>9}", fmt_num(*tokens));
                    let sug = "Run `tokendiet skills` to see heaviest";
                    if show_share {
                        let bar = colored_bar(&p, *tokens, ct.total_tokens, 8, &paint_cost);
                        let pct_str = fmt_pct(*tokens, ct.total_tokens);
                        out.push_str(&format!(
                            "  {:<31} {:>5}  {}  {} {}  {}\n",
                            "Installed skills (frontmatter)",
                            count,
                            paint_cost(&tok_padded),
                            bar,
                            p.dim(&pct_str),
                            sug
                        ));
                    } else {
                        out.push_str(&format!(
                            "  {:<31} {:>5}  {}  {}\n",
                            "Installed skills (frontmatter)",
                            count,
                            paint_cost(&tok_padded),
                            sug
                        ));
                    }
                }
            }
        }

        if hidden_count > 0 {
            out.push_str(&format!(
                "  {}\n",
                p.dim(&format!(
                    "… {hidden_count} server(s) with no action needed (~{} tok/turn) hidden — pass --all to expand",
                    fmt_num(hidden_tokens)
                ))
            ));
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
    top_actions.sort_by_key(|a| {
        std::cmp::Reverse(a.suggestion.as_ref().unwrap().estimated_savings_tokens)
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
            let max_label = BOX_INNER_WIDTH.saturating_sub(sav.len() + 18);
            let label = truncate(&label, max_label);
            // " → " is 3 chars and "  " before savings is 2 chars = 5 total separator chars.
            let max_alt = BOX_INNER_WIDTH.saturating_sub(label.chars().count() + sav.len() + 5);
            let alt = truncate(&sg.alternative, max_alt.max(1));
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
        let fill_green = |t: &str| p.green(t);
        let sav_bar = colored_bar(
            &p,
            report.total_estimated_savings,
            report.total_mcp_tokens,
            16,
            &fill_green,
        );
        let sav_txt = format!(
            "Total savings: -{} of {} MCP ({:.0}%)",
            fmt_num(report.total_estimated_savings),
            fmt_num(report.total_mcp_tokens),
            mcp_pct
        );
        let dup_txt = if report.duplicate_count > 0 {
            format!("{} dup(s)", report.duplicate_count)
        } else {
            "0 dups".to_string()
        };
        let plain = format!("{sav_txt}  {}  {dup_txt}", "━".repeat(16));
        out.push_str(&box_line(
            &p,
            plain.chars().count(),
            format!(
                "{}  {}  {}",
                p.bold_green(&sav_txt),
                sav_bar,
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
            let paint_cost = cost_color(&p, entry.tokens * 30);
            let b = colored_bar(&p, entry.tokens, max_tok, 12, &paint_cost);
            out.push_str(&format!(
                "  {:<42}  {:>6} tok  {}\n",
                truncate(&entry.name, 42),
                fmt_num(entry.tokens),
                b
            ));
        }
        out.push('\n');
    }

    out
}

pub fn render_skills_markdown(report: &AuditReport, top: usize) -> String {
    let mut out = String::new();
    if report.skills.is_empty() {
        out.push_str("No installed skills found.\n");
        return out;
    }

    out.push_str(&format!(
        "### tokendiet skills (top {top} heaviest per client)\n\n"
    ));
    for sk in &report.skills {
        out.push_str(&format!(
            "#### {} ({} skills · {} tokens/turn)\n\n",
            sk.client,
            sk.skill_count,
            fmt_num(sk.tokens_per_turn)
        ));
        out.push_str("| Skill | Tokens/turn |\n");
        out.push_str("| --- | ---: |\n");
        for entry in sk.top_skills.iter().take(top) {
            out.push_str(&format!(
                "| `{}` | {} |\n",
                entry.name,
                fmt_num(entry.tokens)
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
    out.push_str("| Source | Client | Count | Tokens/turn | Suggestion |\n");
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
        "\n**Total savings:** `-{}` of `{}` MCP tokens (**{:.0}%** reduction)\n",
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ClientTotal, SkillEntry, SkillSummary, Suggestion};
    use std::path::PathBuf;

    #[test]
    fn render_skills_markdown_outputs_markdown_table() {
        let report = AuditReport {
            mcp_servers: Vec::new(),
            skills: vec![SkillSummary {
                client: "Claude Code".to_string(),
                directory: PathBuf::from("skills"),
                skill_count: 1,
                tokens_per_turn: 92,
                top_skills: vec![SkillEntry {
                    name: "remotion-elements".to_string(),
                    tokens: 92,
                }],
            }],
            client_totals: Vec::new(),
            total_mcp_tokens: 0,
            total_skill_tokens: 92,
            total_tokens_per_turn: 92,
            total_estimated_savings: 0,
            duplicate_count: 0,
            scanned_paths: Vec::new(),
        };

        let md = render_skills_markdown(&report, 5);
        assert!(md.contains("| Skill | Tokens/turn |"));
        assert!(md.contains("| `remotion-elements` | 92 |"));
    }

    #[test]
    fn render_table_keeps_top_actions_box_aligned_on_long_names() {
        let long_name = "very-long-mcp-server-name-that-exceeds-normal-limits-by-a-lot";
        let report = AuditReport {
            mcp_servers: vec![McpServerFinding {
                name: long_name.to_string(),
                canonical_key: "github".to_string(),
                client: "Antigravity".to_string(),
                config_path: PathBuf::from("test"),
                tool_count: 20,
                tool_names: Vec::new(),
                measured: true,
                tokens_per_turn: 10_000,
                duplicate_of: None,
                duplicate_overlap: None,
                suggestion: Some(Suggestion {
                    kind: "cli-swap".to_string(),
                    alternative: "Use a very long CLI replacement description".to_string(),
                    example: "gh".to_string(),
                    reason: "test".to_string(),
                    estimated_savings_tokens: 9_500,
                }),
            }],
            skills: Vec::new(),
            client_totals: vec![ClientTotal {
                client: "Antigravity".to_string(),
                mcp_tokens: 10_000,
                skill_tokens: 0,
                total_tokens: 10_000,
                mcp_savings: 9_500,
                duplicate_count: 0,
            }],
            total_mcp_tokens: 10_000,
            total_skill_tokens: 0,
            total_tokens_per_turn: 10_000,
            total_estimated_savings: 9_500,
            duplicate_count: 0,
            scanned_paths: Vec::new(),
        };

        let out = render_table(&report, false, false);
        let box_widths: Vec<usize> = out
            .lines()
            .filter(|l| {
                let t = l.trim_start();
                t.starts_with('╭') || t.starts_with('│') || t.starts_with('╰')
            })
            .map(|l| l.chars().count())
            .collect();
        assert!(box_widths.len() >= 4);
        assert!(
            box_widths.iter().all(|&w| w == box_widths[0]),
            "misaligned box lines: {box_widths:?}\n{out}"
        );
    }
}
