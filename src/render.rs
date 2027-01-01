use crate::model::AuditReport;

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

pub fn render_table(report: &AuditReport) -> String {
    let mut out = String::new();

    if report.mcp_servers.is_empty() && report.skills.is_empty() {
        out.push_str("No local MCP server schemas or skills found.\n");
        out.push_str("Try `tokendiet --path <dir>` to scan a specific directory.\n");
        return out;
    }

    out.push_str(&format!(
        "tokendiet v{} — static agent token audit\n",
        env!("CARGO_PKG_VERSION")
    ));
    out.push_str(&format!(
        "Total configured schema surface (if eagerly loaded): ~{} tokens/turn\n\n",
        fmt_num(report.total_tokens_per_turn)
    ));

    if !report.mcp_servers.is_empty() {
        out.push_str(&format!(
            "  {:<26} {:<13} {:>5}  {:>9}  {}\n",
            "MCP SERVER", "CLIENT", "TOOLS", "TOK/TURN", "SUGGESTION"
        ));
        out.push_str(&format!("  {}\n", "-".repeat(94)));

        for s in &report.mcp_servers {
            let tools = if s.measured {
                s.tool_count.to_string()
            } else {
                "~est".to_string()
            };
            let label = if s.duplicate_of.is_some() {
                format!("{} (dup!)", s.name)
            } else {
                s.name.clone()
            };
            let sug = match &s.suggestion {
                Some(sg) => format!(
                    "{} (-{})",
                    sg.alternative,
                    fmt_num(sg.estimated_savings_tokens)
                ),
                None => "-".to_string(),
            };
            out.push_str(&format!(
                "  {:<26} {:<13} {:>5}  {:>9}  {}\n",
                truncate(&label, 26),
                truncate(&s.client, 13),
                tools,
                fmt_num(s.tokens_per_turn),
                sug
            ));
        }
        out.push('\n');
    }

    if !report.skills.is_empty() {
        out.push_str("  SKILLS FRONTMATTER\n");
        out.push_str(&format!("  {}\n", "-".repeat(94)));
        for sk in &report.skills {
            out.push_str(&format!(
                "  {:<26} {:<13} {:>5}  {:>9}  Prune unused skills to reduce description overhead\n",
                "Installed skills",
                truncate(&sk.client, 13),
                sk.skill_count,
                fmt_num(sk.tokens_per_turn)
            ));
        }
        out.push('\n');
    }

    let pct = if report.total_tokens_per_turn > 0 {
        (report.total_estimated_savings as f64 / report.total_tokens_per_turn as f64) * 100.0
    } else {
        0.0
    };

    out.push_str(&format!(
        "Potential MCP savings: -{} tokens/turn ({:.0}% reduction)",
        fmt_num(report.total_estimated_savings),
        pct
    ));
    if report.duplicate_count > 0 {
        out.push_str(&format!(
            " | {} duplicate server(s) detected",
            report.duplicate_count
        ));
    }
    out.push('\n');

    out.push_str("Note: Read-only audit — no files were modified and no secrets were read.\n");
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
