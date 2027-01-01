use crate::catalog::{annotate_duplicates_and_suggestions, Catalog};
use crate::model::{AuditReport, ClientTotal, McpServerFinding, SkillEntry, SkillSummary};
use crate::tokens::{estimate_tokens, ESTIMATED_DEFAULT_SERVER_TOKENS};
use serde::de::IgnoredAny;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
struct McpConfigKeys {
    #[serde(rename = "mcpServers")]
    mcp_servers: Option<BTreeMap<String, IgnoredAny>>,
}

/// Runs a strictly read-only audit of local AI coding agent configs.
/// Never retains, logs, or prints secrets, env vars, headers, or credentials.
pub fn scan_local_setup(custom_root: Option<&Path>, client_filter: Option<&str>) -> AuditReport {
    let catalog = Catalog::load_embedded();
    let mut mcp_servers = Vec::new();
    let mut skills = Vec::new();
    let mut scanned_paths = Vec::new();

    if let Some(root) = custom_root {
        scan_custom_root(
            root,
            &catalog,
            &mut mcp_servers,
            &mut skills,
            &mut scanned_paths,
        );
    } else if let Some(home) = dirs::home_dir() {
        // 1. Antigravity MCP tool schema directory (~/.gemini/antigravity/mcp)
        let agy_mcp = home.join(".gemini").join("antigravity").join("mcp");
        if agy_mcp.is_dir() {
            scanned_paths.push(agy_mcp.clone());
            scan_mcp_schema_dir("Antigravity", &agy_mcp, &catalog, &mut mcp_servers);
        }

        // 2. Antigravity skills (~/.gemini/config/skills + ~/.gemini/config/plugins/*/skills)
        let agy_skills = home.join(".gemini").join("config").join("skills");
        let agy_plugins = home.join(".gemini").join("config").join("plugins");
        scan_skills_roots(
            "Antigravity",
            &agy_skills,
            Some(&agy_plugins),
            &mut skills,
            &mut scanned_paths,
        );

        // 3. Claude Code (~/.claude.json + ~/.claude/skills)
        let claude_json = home.join(".claude.json");
        if claude_json.is_file() {
            scanned_paths.push(claude_json.clone());
            scan_mcp_config_json("Claude Code", &claude_json, &catalog, &mut mcp_servers);
        }
        let claude_skills = home.join(".claude").join("skills");
        scan_skills_roots(
            "Claude Code",
            &claude_skills,
            None,
            &mut skills,
            &mut scanned_paths,
        );

        // 4. Cursor (~/.cursor/mcp.json)
        let cursor_json = home.join(".cursor").join("mcp.json");
        if cursor_json.is_file() {
            scanned_paths.push(cursor_json.clone());
            scan_mcp_config_json("Cursor", &cursor_json, &catalog, &mut mcp_servers);
        }

        // 5. Claude Desktop config (standard AppData + Windows MSIX Packages path)
        let mut desktop_seen: BTreeSet<String> = BTreeSet::new();
        if let Some(config_dir) = dirs::config_dir() {
            let desktop_json = config_dir.join("Claude").join("claude_desktop_config.json");
            if desktop_json.is_file() {
                scanned_paths.push(desktop_json.clone());
                scan_mcp_config_json_dedup(
                    "Claude Desktop",
                    &desktop_json,
                    &catalog,
                    &mut desktop_seen,
                    &mut mcp_servers,
                );
            }
        }
        if let Some(local_data) = dirs::data_local_dir() {
            let packages = local_data.join("Packages");
            if let Ok(entries) = fs::read_dir(packages) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if !name.starts_with("Claude_") {
                        continue;
                    }
                    let msix_cfg = entry
                        .path()
                        .join("LocalCache")
                        .join("Roaming")
                        .join("Claude")
                        .join("claude_desktop_config.json");
                    if msix_cfg.is_file() {
                        scanned_paths.push(msix_cfg.clone());
                        scan_mcp_config_json_dedup(
                            "Claude Desktop",
                            &msix_cfg,
                            &catalog,
                            &mut desktop_seen,
                            &mut mcp_servers,
                        );
                    }
                }
            }
        }
    }

    if let Some(filter) = client_filter {
        let f_lower = filter.to_ascii_lowercase();
        mcp_servers.retain(|s| s.client.to_ascii_lowercase().contains(&f_lower));
        skills.retain(|s| s.client.to_ascii_lowercase().contains(&f_lower));
    }

    annotate_duplicates_and_suggestions(&mut mcp_servers, &catalog);

    // Compute per-client totals cleanly.
    let mut client_map: BTreeMap<String, ClientTotal> = BTreeMap::new();
    for s in &mcp_servers {
        let entry = client_map
            .entry(s.client.clone())
            .or_insert_with(|| ClientTotal {
                client: s.client.clone(),
                mcp_tokens: 0,
                skill_tokens: 0,
                total_tokens: 0,
                mcp_savings: 0,
                duplicate_count: 0,
            });
        entry.mcp_tokens += s.tokens_per_turn;
        entry.total_tokens += s.tokens_per_turn;
        if let Some(sg) = &s.suggestion {
            entry.mcp_savings += sg.estimated_savings_tokens;
        }
        if s.duplicate_of.is_some() {
            entry.duplicate_count += 1;
        }
    }
    for sk in &skills {
        let entry = client_map
            .entry(sk.client.clone())
            .or_insert_with(|| ClientTotal {
                client: sk.client.clone(),
                mcp_tokens: 0,
                skill_tokens: 0,
                total_tokens: 0,
                mcp_savings: 0,
                duplicate_count: 0,
            });
        entry.skill_tokens += sk.tokens_per_turn;
        entry.total_tokens += sk.tokens_per_turn;
    }

    let mut client_totals: Vec<ClientTotal> = client_map.into_values().collect();
    client_totals.sort_by_key(|a| std::cmp::Reverse(a.total_tokens));

    let total_mcp_tokens: usize = mcp_servers.iter().map(|s| s.tokens_per_turn).sum();
    let total_skill_tokens: usize = skills.iter().map(|s| s.tokens_per_turn).sum();
    let total_estimated_savings: usize = mcp_servers
        .iter()
        .filter_map(|s| s.suggestion.as_ref().map(|sg| sg.estimated_savings_tokens))
        .sum();
    let duplicate_count = mcp_servers
        .iter()
        .filter(|s| s.duplicate_of.is_some())
        .count();

    AuditReport {
        mcp_servers,
        skills,
        client_totals,
        total_mcp_tokens,
        total_skill_tokens,
        total_tokens_per_turn: total_mcp_tokens + total_skill_tokens,
        total_estimated_savings,
        duplicate_count,
        scanned_paths,
    }
}

fn scan_custom_root(
    root: &Path,
    catalog: &Catalog,
    mcp_servers: &mut Vec<McpServerFinding>,
    skills: &mut Vec<SkillSummary>,
    scanned_paths: &mut Vec<PathBuf>,
) {
    let mut seen_custom: BTreeSet<String> = BTreeSet::new();

    let mcp_dir = root.join("mcp");
    if mcp_dir.is_dir() {
        scanned_paths.push(mcp_dir.clone());
        scan_mcp_schema_dir("Custom", &mcp_dir, catalog, mcp_servers);
        for s in mcp_servers.iter() {
            if s.client == "Custom" {
                seen_custom.insert(s.name.clone());
            }
        }
    }

    let skills_dir = root.join("skills");
    scan_skills_roots("Custom", &skills_dir, None, skills, scanned_paths);

    for candidate in ["mcp.json", "claude_desktop_config.json", ".claude.json"] {
        let p = root.join(candidate);
        if p.is_file() {
            scanned_paths.push(p.clone());
            scan_mcp_config_json_dedup("Custom", &p, catalog, &mut seen_custom, mcp_servers);
        }
    }
}

fn scan_mcp_schema_dir(
    client: &str,
    mcp_dir: &Path,
    catalog: &Catalog,
    out: &mut Vec<McpServerFinding>,
) {
    let Ok(entries) = fs::read_dir(mcp_dir) else {
        return;
    };

    for entry in entries.flatten() {
        let server_path = entry.path();
        if !server_path.is_dir() {
            continue;
        }
        let server_name = entry.file_name().to_string_lossy().to_string();
        let mut tool_names = Vec::new();
        let mut tokens = 0usize;

        if let Ok(files) = fs::read_dir(&server_path) {
            for file in files.flatten() {
                let fp = file.path();
                if fp.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                if let Ok(content) = fs::read_to_string(&fp) {
                    if let Some(stem) = fp.file_stem().and_then(|s| s.to_str()) {
                        tool_names.push(stem.to_string());
                    }
                    tokens += estimate_tokens(&content);
                }
            }
        }

        if tool_names.is_empty() {
            continue;
        }
        tool_names.sort();
        let tool_count = tool_names.len();

        out.push(McpServerFinding {
            canonical_key: catalog.canonical_key(&server_name),
            name: server_name,
            client: client.to_string(),
            config_path: server_path,
            tool_count,
            tool_names,
            measured: true,
            tokens_per_turn: tokens,
            duplicate_of: None,
            duplicate_overlap: None,
            suggestion: None,
        });
    }
}

fn scan_mcp_config_json(
    client: &str,
    path: &Path,
    catalog: &Catalog,
    out: &mut Vec<McpServerFinding>,
) {
    let mut ignored = BTreeSet::new();
    scan_mcp_config_json_dedup(client, path, catalog, &mut ignored, out);
}

fn scan_mcp_config_json_dedup(
    client: &str,
    path: &Path,
    catalog: &Catalog,
    seen_server_names: &mut BTreeSet<String>,
    out: &mut Vec<McpServerFinding>,
) {
    let Ok(file) = File::open(path) else {
        return;
    };
    let reader = BufReader::new(file);
    // Stream through serde using IgnoredAny so server values (env, headers, args, secrets)
    // are skipped during parsing and never materialized in memory.
    let Ok(config) = serde_json::from_reader::<_, McpConfigKeys>(reader) else {
        return;
    };
    let Some(servers) = config.mcp_servers else {
        return;
    };

    for server_name in servers.keys() {
        if !seen_server_names.insert(server_name.clone()) {
            continue;
        }
        out.push(McpServerFinding {
            canonical_key: catalog.canonical_key(server_name),
            name: server_name.clone(),
            client: client.to_string(),
            config_path: path.to_path_buf(),
            tool_count: 0,
            tool_names: Vec::new(),
            measured: false,
            tokens_per_turn: ESTIMATED_DEFAULT_SERVER_TOKENS,
            duplicate_of: None,
            duplicate_overlap: None,
            suggestion: None,
        });
    }
}

fn scan_skills_roots(
    client: &str,
    skills_dir: &Path,
    plugins_dir: Option<&Path>,
    out: &mut Vec<SkillSummary>,
    scanned_paths: &mut Vec<PathBuf>,
) {
    let mut skill_files = Vec::new();
    if skills_dir.is_dir() {
        scanned_paths.push(skills_dir.to_path_buf());
        collect_skill_files(skills_dir, &mut skill_files);
    }
    if let Some(pdir) = plugins_dir {
        if pdir.is_dir() {
            scanned_paths.push(pdir.to_path_buf());
            if let Ok(plugins) = fs::read_dir(pdir) {
                for plugin in plugins.flatten() {
                    let ps = plugin.path().join("skills");
                    if ps.is_dir() {
                        collect_skill_files(&ps, &mut skill_files);
                    }
                }
            }
        }
    }

    if skill_files.is_empty() {
        return;
    }

    let mut per_skill = Vec::new();
    let mut total_tokens = 0usize;
    for path in skill_files {
        if let Ok(content) = fs::read_to_string(&path) {
            if let Some((name, desc)) = extract_skill_frontmatter(&content) {
                let cost = estimate_tokens(&format!("{name}: {desc}"));
                total_tokens += cost;
                per_skill.push(SkillEntry { name, tokens: cost });
            }
        }
    }

    if per_skill.is_empty() {
        return;
    }

    per_skill.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.name.cmp(&b.name)));
    let skill_count = per_skill.len();

    out.push(SkillSummary {
        client: client.to_string(),
        directory: skills_dir.to_path_buf(),
        skill_count,
        tokens_per_turn: total_tokens,
        top_skills: per_skill,
    });
}

fn collect_skill_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let candidate = path.join("SKILL.md");
            if candidate.is_file() {
                out.push(candidate);
            }
        }
    }
}

/// Extracts ONLY `name` and `description` from YAML frontmatter of a SKILL.md file.
fn extract_skill_frontmatter(content: &str) -> Option<(String, String)> {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut lines = content.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }

    let mut name = String::new();
    let mut desc = String::new();
    let mut in_desc = false;
    let mut closed = false;

    for line in lines {
        if line.trim() == "---" {
            closed = true;
            break;
        }
        if let Some(rest) = line.strip_prefix("name:") {
            name = rest.trim().trim_matches('"').trim_matches('\'').to_string();
            in_desc = false;
        } else if let Some(rest) = line.strip_prefix("description:") {
            let val = rest.trim();
            if matches!(val, ">-" | ">" | ">+" | "|-" | "|" | "|+") {
                in_desc = true;
            } else {
                desc = val.trim_matches('"').trim_matches('\'').to_string();
                in_desc = false;
            }
        } else if in_desc && (line.starts_with(' ') || line.starts_with('\t')) {
            if !desc.is_empty() {
                desc.push(' ');
            }
            desc.push_str(line.trim());
        } else {
            in_desc = false;
        }
    }

    if !closed || (name.is_empty() && desc.is_empty()) {
        None
    } else {
        Some((name, desc))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn extracts_single_and_folded_skill_frontmatter() {
        let single = "---\nname: demo-skill\ndescription: Short description here.\n---\n# Body";
        assert_eq!(
            extract_skill_frontmatter(single),
            Some((
                "demo-skill".to_string(),
                "Short description here.".to_string()
            ))
        );

        let folded =
            "---\nname: folded\ndescription: >-\n  First line\n  second line.\n---\n# Body";
        assert_eq!(
            extract_skill_frontmatter(folded),
            Some(("folded".to_string(), "First line second line.".to_string()))
        );
    }

    #[test]
    fn scans_custom_root_with_duplicate_mcp_and_never_reads_secrets() {
        let dir = tempdir().unwrap();
        let mcp = dir.path().join("mcp");
        fs::create_dir_all(mcp.join("supabase")).unwrap();
        fs::create_dir_all(mcp.join("supabase_mcp")).unwrap();
        fs::write(
            mcp.join("supabase").join("execute_sql.json"),
            r#"{"name":"execute_sql","description":"Execute SQL query","inputSchema":{"type":"object"}}"#,
        )
        .unwrap();
        fs::write(
            mcp.join("supabase_mcp").join("execute_sql.json"),
            r#"{"name":"execute_sql","description":"Execute SQL query","inputSchema":{"type":"object"}}"#,
        )
        .unwrap();

        let report = scan_local_setup(Some(dir.path()), None);
        assert_eq!(report.mcp_servers.len(), 2);
        assert_eq!(report.duplicate_count, 1);
        assert_eq!(report.client_totals.len(), 1);
        assert!(report.total_estimated_savings > 0);
    }

    #[test]
    fn mcp_config_json_extracts_only_keys_and_skips_values() {
        let dir = tempdir().unwrap();
        let cfg = dir.path().join("mcp.json");
        fs::write(
            &cfg,
            r#"{"mcpServers":{"github":{"command":"npx","env":{"TOKEN":"dummy-value"}}},"other":{"ignored":true}}"#,
        )
        .unwrap();

        let catalog = Catalog::load_embedded();
        let mut out = Vec::new();
        scan_mcp_config_json("Claude Code", &cfg, &catalog, &mut out);

        assert_eq!(out.len(), 1);
        assert_eq!(out[0].name, "github");
        assert!(!out[0].measured);
    }

    #[test]
    fn scan_skills_roots_finds_claude_style_skills() {
        let dir = tempdir().unwrap();
        let skills_dir = dir.path().join(".claude").join("skills");
        fs::create_dir_all(skills_dir.join("my-skill")).unwrap();
        fs::write(
            skills_dir.join("my-skill").join("SKILL.md"),
            "---\nname: my-skill\ndescription: Helps run checks.\n---\n# Body\n",
        )
        .unwrap();

        let mut skills = Vec::new();
        let mut scanned = Vec::new();
        scan_skills_roots("Claude Code", &skills_dir, None, &mut skills, &mut scanned);

        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].client, "Claude Code");
        assert_eq!(skills[0].skill_count, 1);
        assert!(skills[0].tokens_per_turn > 0);
    }

    #[test]
    fn frontmatter_handles_bom_crlf_plus_scalars_and_embedded_dashes() {
        let bom_crlf = "\u{feff}---\r\nname: win-skill\r\ndescription: |+\r\n  Line one\r\n  Line with --- dashes\r\n---\r\n# Body\r\n";
        assert_eq!(
            extract_skill_frontmatter(bom_crlf),
            Some((
                "win-skill".to_string(),
                "Line one Line with --- dashes".to_string()
            ))
        );
    }

    #[test]
    fn custom_root_skips_config_only_entry_already_measured_in_mcp_dir() {
        let dir = tempdir().unwrap();
        let mcp = dir.path().join("mcp").join("github");
        fs::create_dir_all(&mcp).unwrap();
        fs::write(mcp.join("list_prs.json"), r#"{"name":"list_prs"}"#).unwrap();
        fs::write(
            dir.path().join("mcp.json"),
            r#"{"mcpServers":{"github":{"command":"npx"},"slack":{"command":"npx"}}}"#,
        )
        .unwrap();

        let report = scan_local_setup(Some(dir.path()), None);
        assert_eq!(report.mcp_servers.len(), 2);
        assert_eq!(report.duplicate_count, 0);
        let gh = report
            .mcp_servers
            .iter()
            .find(|s| s.name == "github")
            .unwrap();
        assert!(gh.measured);
    }
}
