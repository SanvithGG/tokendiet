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
            ClientRow::Mcp(s) => s.tokens_per_turn.unwrap_or_default(),
            ClientRow::Skills { tokens, .. } => *tokens,
        }
    }
}

pub fn render_table(
    report: &AuditReport,
    use_color: bool,
    show_all: bool,
    compact: bool,
) -> String {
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

    let scenario = report.savings_basis == "catalog_assumptions_eager_load";
    out.push_str(&format!(
        "  Schema coverage: {}/{} servers. Unknown schemas excluded. Runtime loading unverified.\n",
        report.mcp_servers.len() - report.coverage.unknown_schema_count,
        report.mcp_servers.len()
    ));
    if scenario {
        out.push_str(
            "  Low confidence: projections assume eager loading and fixed catalog percentages.\n",
        );
    }
    out.push('\n');
    // Group MCP servers & skills per client so totals are never misleadingly conflated.
    for ct in &report.client_totals {
        let client_header = format!(
            "{}  ({} known tokens if loaded together)",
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

        let show_share = rows.len() > 1 && ct.total_tokens > 0;
        let col_header = if show_share {
            format!(
                "  {:<31} {:>5}  {:>9}  {:<13}  {}",
                "SOURCE", "COUNT", "TOKENS", "% OF KNOWN", "OPTIONS TO REVIEW"
            )
        } else {
            format!(
                "  {:<31} {:>5}  {:>9}  {}",
                "SOURCE", "COUNT", "TOKENS", "OPTIONS TO REVIEW"
            )
        };
        if !compact {
            out.push_str(&format!("{}\n", p.dim(&col_header)));
        }

        let mut hidden_count = 0usize;
        let mut hidden_tokens = 0usize;

        for row in &rows {
            match row {
                ClientRow::Mcp(s) => {
                    let pct_val = if ct.total_tokens > 0 {
                        (s.tokens_per_turn.unwrap_or_default() as f64 / ct.total_tokens as f64)
                            * 100.0
                    } else {
                        0.0
                    };
                    if !show_all
                        && s.measured
                        && s.duplicate_of.is_none()
                        && s.suggestion.is_none()
                        && pct_val < 1.0
                    {
                        hidden_count += 1;
                        hidden_tokens += s.tokens_per_turn.unwrap_or_default();
                        continue;
                    }

                    let count_str = s
                        .tool_count
                        .map_or_else(|| "?".into(), |count| count.to_string());
                    let tok_plain = if s.measured {
                        fmt_num(s.tokens_per_turn.unwrap_or_default())
                    } else {
                        "unknown".to_string()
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

                    let paint_cost = cost_color(&p, s.tokens_per_turn.unwrap_or_default());
                    let tok_padded = format!("{tok_plain:>9}");
                    let sug = match &s.suggestion {
                        Some(sg) if sg.estimated_savings_tokens == 0 => sg.alternative.clone(),
                        Some(sg) => format!(
                            "{} {}",
                            sg.alternative,
                            p.bold_green(&format!(
                                "(-{}, assumes {}%)",
                                fmt_num(sg.estimated_savings_tokens),
                                sg.assumed_savings_pct.unwrap_or_default()
                            ))
                        ),
                        None => p.dim("—"),
                    };

                    if compact {
                        let unit = if s.tool_count == Some(1) {
                            "tool"
                        } else {
                            "tools"
                        };
                        let tag = if is_dup { " DUP" } else { "" };
                        out.push_str(&format!(
                            "\n{}{tag}\n{count_str} {unit} | {tok_plain} tokens",
                            s.name
                        ));
                        if let Some(tokens) = s.tokens_per_turn.filter(|_| show_share) {
                            out.push_str(&format!(
                                "\n{} of known",
                                fmt_pct(tokens, ct.total_tokens).trim()
                            ));
                        }
                        out.push('\n');
                        if s.suggestion.is_some() {
                            out.push_str(&format!("{sug}\n"));
                        }
                        continue;
                    }
                    let cost = if s.tokens_per_turn.is_some() {
                        paint_cost(&tok_padded)
                    } else {
                        p.dim(&tok_padded)
                    };
                    let indent = if show_share { 67 } else { 52 };
                    let sug = textwrap::wrap(&sug, 114 - indent)
                        .join(&format!("\n{}", " ".repeat(indent)));
                    if show_share {
                        let bar = colored_bar(
                            &p,
                            s.tokens_per_turn.unwrap_or_default(),
                            ct.total_tokens,
                            8,
                            &paint_cost,
                        );
                        let (bar, pct_str) = if s.measured {
                            (
                                bar,
                                fmt_pct(s.tokens_per_turn.unwrap_or_default(), ct.total_tokens),
                            )
                        } else {
                            (" ".repeat(8), "   ?".into())
                        };
                        out.push_str(&format!(
                            "  {} {:>5}  {}  {} {}  {}\n",
                            name_styled,
                            count_str,
                            cost,
                            bar,
                            p.dim(&pct_str),
                            sug
                        ));
                    } else {
                        out.push_str(&format!(
                            "  {} {:>5}  {}  {}\n",
                            name_styled, count_str, cost, sug
                        ));
                    }
                }
                ClientRow::Skills { count, tokens } => {
                    let paint_cost = cost_color(&p, *tokens);
                    let tok_padded = format!("{:>9}", fmt_num(*tokens));
                    let sug = "Run `tokendiet skills` to see heaviest";
                    if compact {
                        out.push_str(&format!(
                            "\nInstalled skills ({count}) | {} tokens",
                            fmt_num(*tokens)
                        ));
                        if show_share {
                            out.push_str(&format!(
                                "\n{} of known",
                                fmt_pct(*tokens, ct.total_tokens).trim()
                            ));
                        }
                        out.push_str(&format!("\n{sug}\n"));
                        continue;
                    }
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
                    "… {hidden_count} server(s) with no action needed (~{} configured tokens) hidden — pass --all to expand",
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
                    "Projected MCP reduction: -{} of {} MCP tokens ({:.0}%)",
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
        .filter(|s| {
            s.suggestion.as_ref().is_some_and(|a| {
                a.estimated_savings_tokens > 0
                    || s.duplicate_of.is_some()
                    || (!scenario && s.measured)
            })
        })
        .collect();
    top_actions.sort_by_key(|a| {
        std::cmp::Reverse(if scenario {
            a.suggestion.as_ref().unwrap().estimated_savings_tokens
        } else {
            a.tokens_per_turn.unwrap_or_default()
        })
    });
    // Reserve one slot for a matching tool set even when swaps fill the box.
    if let Some(index) = top_actions.iter().position(|s| s.duplicate_of.is_some()) {
        if index >= 3 {
            top_actions.swap(2, index);
        }
    }
    top_actions.truncate(3);

    let border = "─".repeat(BOX_INNER_WIDTH + 4);
    out.push_str(&format!("  {}\n", p.dim(&format!("╭{border}╮"))));

    let title = "TOP ACTIONS";
    out.push_str(&box_line(&p, title.len(), p.bold(title)));

    if top_actions.is_empty() {
        let msg = "No ranked actions. Check individual server notes above.";
        out.push_str(&box_line(&p, msg.len(), p.green(msg)));
    } else {
        for (i, s) in top_actions.iter().enumerate() {
            let sg = s.suggestion.as_ref().unwrap();
            let action = format!(
                "{}. {} ({}) \u{2192} {}",
                i + 1,
                s.name,
                s.client,
                sg.alternative
            );
            let action = if sg.estimated_savings_tokens > 0 {
                format!(
                    "{action}  (-{} projected)",
                    fmt_num(sg.estimated_savings_tokens)
                )
            } else {
                action
            };
            if compact {
                out.push_str(&format!("{action}\n"));
            } else {
                for line in textwrap::wrap(&action, BOX_INNER_WIDTH) {
                    out.push_str(&box_line(
                        &p,
                        textwrap::core::display_width(&line),
                        line.into_owned(),
                    ));
                }
            }
        }
    }

    if scenario && report.total_mcp_tokens > 0 {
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
            "Scenario: -{} of {} MCP ({:.0}%)",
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
        p.dim("Read-only audit | --scenario shows hypothetical reductions | compare uses supplied input counts")
    ));
    out
}

pub fn render_skills(report: &AuditReport, top: usize, use_color: bool, compact: bool) -> String {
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
            "  {}  ({} skills · {} tokens if all loaded)\n",
            p.bold(&sk.client),
            sk.skill_count,
            fmt_num(sk.tokens_per_turn)
        ));
        out.push_str(&format!("  {}\n", p.dim(&rule)));
        let max_tok = sk.top_skills.first().map(|e| e.tokens).unwrap_or(1);
        for entry in sk.top_skills.iter().take(top) {
            if compact {
                out.push_str(&format!(
                    "{} | {} tokens\n",
                    entry.name,
                    fmt_num(entry.tokens)
                ));
                continue;
            }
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

// Keep user-controlled names inside one Markdown table cell.
fn markdown_cell(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
        .replace('\\', "&#92;")
        .replace('|', r"\|")
        .replace('\x60', "&#96;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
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
            "#### {} ({} skills · {} tokens if all loaded)\n\n",
            sk.client,
            sk.skill_count,
            fmt_num(sk.tokens_per_turn)
        ));
        out.push_str("| Skill | Tokens if loaded |\n");
        out.push_str("| --- | ---: |\n");
        for entry in sk.top_skills.iter().take(top) {
            out.push_str(&format!(
                "| `{}` | {} |\n",
                markdown_cell(&entry.name),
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

    out.push_str("### tokendiet Audit\n\nConfigured text only. Unknown schemas excluded. Runtime loading unverified.\n\n");
    out.push_str("| Source | Client | Count | Tokens | Options to review |\n");
    out.push_str("| --- | --- | ---: | ---: | --- |\n");

    for s in &report.mcp_servers {
        let tools = s
            .tool_count
            .map_or_else(|| "?".into(), |count| count.to_string());
        let tok = if s.measured {
            fmt_num(s.tokens_per_turn.unwrap_or_default())
        } else {
            "unknown".to_string()
        };
        let name = if s.duplicate_of.is_some() {
            format!("`{}` (DUP)", markdown_cell(&s.name))
        } else {
            format!("`{}`", markdown_cell(&s.name))
        };
        let sug = match &s.suggestion {
            Some(sg) if sg.estimated_savings_tokens == 0 => sg.alternative.clone(),
            Some(sg) => format!(
                "{} (-{}, assumes {}%)",
                sg.alternative,
                fmt_num(sg.estimated_savings_tokens),
                sg.assumed_savings_pct.unwrap_or_default()
            ),
            None => "—".to_string(),
        };
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            name,
            s.client,
            tools,
            tok,
            markdown_cell(&sug)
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
        "\nUnknown schemas excluded: {}.\n",
        report.coverage.unknown_schema_count
    ));
    if report.savings_basis == "catalog_assumptions_eager_load" && report.total_mcp_tokens > 0 {
        out.push_str(&format!("\n**Low-confidence scenario** assuming eager loading and fixed catalog percentages: {} of {} MCP tokens ({:.0}%).\n",fmt_num(report.total_estimated_savings),fmt_num(report.total_mcp_tokens),mcp_pct));
    }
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
            savings_basis: "catalog_assumptions_eager_load".into(),
            coverage: crate::model::TotalsCoverage::new(0),
            model: crate::tokens::Model::Heuristic,
            mcp_servers: Vec::new(),
            skills: vec![SkillSummary {
                model: crate::tokens::Model::Heuristic,
                accuracy: "estimated".into(),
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
        assert!(md.contains("| Skill | Tokens if loaded |"));
        assert!(md.contains("| `remotion-elements` | 92 |"));
    }

    #[test]
    fn render_table_keeps_top_actions_box_aligned_on_long_names() {
        let long_name = "very-long-mcp-server-name-that-exceeds-normal-limits-by-a-lot";
        let report = AuditReport {
            savings_basis: "catalog_assumptions_eager_load".into(),
            coverage: crate::model::TotalsCoverage::new(0),
            model: crate::tokens::Model::Heuristic,
            mcp_servers: vec![McpServerFinding {
                name: long_name.to_string(),
                canonical_key: "github".to_string(),
                client: "Antigravity".to_string(),
                config_path: PathBuf::from("test"),
                tool_count: Some(20),
                tool_names: Vec::new(),
                measured: true,
                accuracy: "estimated".into(),
                tokens_per_turn: Some(10_000),
                duplicate_of: None,
                duplicate_overlap: None,
                suggestion: Some(Suggestion {
                    kind: "cli-swap".to_string(),
                    alternative: "Use a very long CLI replacement description".to_string(),
                    example: "gh".to_string(),
                    reason: "test".to_string(),
                    assumed_savings_pct: Some(95),
                    estimated_savings_tokens: 9_500,
                }),
            }],
            skills: Vec::new(),
            client_totals: vec![ClientTotal {
                coverage: crate::model::TotalsCoverage::new(0),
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

        let out = render_table(&report, false, false, false);
        let actions = out.split_once("TOP ACTIONS").unwrap().1;
        assert!(actions.contains(long_name));
        assert!(actions.contains("replacement description"));
        assert!(!actions.contains('\u{2026}'));
        let mut unknown = report.clone();
        let server = &mut unknown.mcp_servers[0];
        server.measured = false;
        server.tool_count = None;
        server.tokens_per_turn = None;
        server.suggestion = None;
        unknown.coverage = crate::model::TotalsCoverage::new(1);
        let colored = render_table(&unknown, true, true, false);
        assert!(colored.contains("\x1b[2m  unknown\x1b[0m"));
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
