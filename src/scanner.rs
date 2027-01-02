use crate::catalog::{annotate_duplicates_and_suggestions, Catalog};
use crate::model::{
    AuditReport, ClientTotal, McpServerFinding, SkillEntry, SkillSummary, TotalsCoverage,
};
use crate::tokens::Model;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
struct McpConfigKeys {
    #[serde(rename = "mcpServers")]
    mcp_servers: Option<BTreeMap<String, ServerEntry>>,
}

/// Runs a strictly read-only audit of local AI coding agent configs.
/// Config values may enter memory during parsing. Reports omit credential fields.
pub fn scan_local_setup(
    custom_root: Option<&Path>,
    client_filter: Option<&str>,
    model: Model,
    scenario: bool,
) -> AuditReport {
    let catalog = Catalog::load_embedded();
    let mut mcp_servers = Vec::new();
    let mut skills = Vec::new();
    let mut scanned_paths = Vec::new();

    let query = client_filter.map(|f| f.trim().to_ascii_lowercase());
    let selected = |client: &str| {
        query
            .as_ref()
            .is_none_or(|q| !q.is_empty() && client.to_ascii_lowercase().contains(q))
    };
    if let Some(root) = custom_root {
        if selected("Custom") {
            scan_custom_root(
                model,
                root,
                &catalog,
                &mut mcp_servers,
                &mut skills,
                &mut scanned_paths,
            );
        }
    } else if let Some(home) = dirs::home_dir() {
        if selected("Codex") {
            let codex = std::env::var_os("CODEX_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".codex"));
            scan_codex(
                "Codex",
                &mut BTreeSet::new(),
                &codex,
                &catalog,
                &mut mcp_servers,
                &mut scanned_paths,
            );
            scan_skills_roots(
                model,
                "Codex",
                &codex.join("skills"),
                None,
                &mut skills,
                &mut scanned_paths,
            );
        }
        if selected("Antigravity") {
            // 1. Antigravity MCP tool schema directory (~/.gemini/antigravity/mcp)
            let agy_mcp = home.join(".gemini").join("antigravity").join("mcp");
            if agy_mcp.is_dir() {
                scanned_paths.push(agy_mcp.clone());
                scan_mcp_schema_dir(
                    model,
                    "Antigravity",
                    &agy_mcp,
                    &catalog,
                    &mut mcp_servers,
                    &BTreeSet::new(),
                );
            }

            // 2. Antigravity skills (~/.gemini/config/skills + ~/.gemini/config/plugins/*/skills)
            let agy_skills = home.join(".gemini").join("config").join("skills");
            let agy_plugins = home.join(".gemini").join("config").join("plugins");
            scan_skills_roots(
                model,
                "Antigravity",
                &agy_skills,
                Some(&agy_plugins),
                &mut skills,
                &mut scanned_paths,
            );
        }
        if selected("Claude Code") {
            // 3. Claude Code (~/.claude.json + ~/.claude/skills)
            let claude_json = home.join(".claude.json");
            if claude_json.is_file() {
                scanned_paths.push(claude_json.clone());
                scan_mcp_config_json("Claude Code", &claude_json, &catalog, &mut mcp_servers);
            }
            let claude_skills = home.join(".claude").join("skills");
            scan_skills_roots(
                model,
                "Claude Code",
                &claude_skills,
                None,
                &mut skills,
                &mut scanned_paths,
            );
        }
        if selected("Cursor") {
            // 4. Cursor (~/.cursor/mcp.json)
            let cursor_json = home.join(".cursor").join("mcp.json");
            if cursor_json.is_file() {
                scanned_paths.push(cursor_json.clone());
                scan_mcp_config_json("Cursor", &cursor_json, &catalog, &mut mcp_servers);
            }
        }
        if selected("Claude Desktop") {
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
                if let Some(entries) = list_dir(&packages) {
                    for entry in readable_entries(entries, &packages) {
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
    }
    annotate_duplicates_and_suggestions(&mut mcp_servers, &catalog);

    if !scenario {
        for server in &mut mcp_servers {
            if let Some(advice) = &mut server.suggestion {
                advice.estimated_savings_tokens = 0;
                advice.assumed_savings_pct = None;
            }
        }
    }
    // Compute per-client totals cleanly.
    let mut missing = BTreeMap::new();
    for server in &mcp_servers {
        if server.tokens_per_turn.is_none() {
            *missing.entry(server.client.as_str()).or_insert(0usize) += 1;
        }
    }
    let mut client_map: BTreeMap<String, ClientTotal> = BTreeMap::new();
    for s in &mcp_servers {
        let entry = client_map
            .entry(s.client.clone())
            .or_insert_with(|| ClientTotal {
                client: s.client.clone(),
                coverage: TotalsCoverage::new(
                    missing.get(s.client.as_str()).copied().unwrap_or_default(),
                ),
                mcp_tokens: 0,
                skill_tokens: 0,
                total_tokens: 0,
                mcp_savings: 0,
                duplicate_count: 0,
            });
        entry.mcp_tokens += s.tokens_per_turn.unwrap_or_default();
        entry.total_tokens += s.tokens_per_turn.unwrap_or_default();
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
                coverage: TotalsCoverage::new(0),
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

    let total_mcp_tokens: usize = mcp_servers.iter().filter_map(|s| s.tokens_per_turn).sum();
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
        savings_basis: if scenario {
            "catalog_assumptions_eager_load"
        } else {
            "not_projected"
        }
        .into(),
        coverage: TotalsCoverage::new(missing.values().sum()),
        model,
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
    model: Model,
    root: &Path,
    catalog: &Catalog,
    mcp_servers: &mut Vec<McpServerFinding>,
    skills: &mut Vec<SkillSummary>,
    scanned_paths: &mut Vec<PathBuf>,
) {
    let mut seen_custom: BTreeSet<String> = BTreeSet::new();

    scan_codex(
        "Custom",
        &mut seen_custom,
        root,
        catalog,
        mcp_servers,
        scanned_paths,
    );
    let skills_dir = root.join("skills");
    scan_skills_roots(model, "Custom", &skills_dir, None, skills, scanned_paths);

    for candidate in ["mcp.json", "claude_desktop_config.json", ".claude.json"] {
        let p = root.join(candidate);
        if p.is_file() {
            scanned_paths.push(p.clone());
            scan_mcp_config_json_dedup("Custom", &p, catalog, &mut seen_custom, mcp_servers);
        }
    }
    // A disabled name has been seen but has no active config row.
    let mcp_dir = root.join("mcp");
    if mcp_dir.is_dir() {
        scanned_paths.push(mcp_dir.clone());
        for server in mcp_servers.iter() {
            seen_custom.remove(&server.name);
        }
        let mut schemas = Vec::new();
        scan_mcp_schema_dir(
            model,
            "Custom",
            &mcp_dir,
            catalog,
            &mut schemas,
            &seen_custom,
        );
        let measured: BTreeSet<_> = schemas.iter().map(|s| &s.name).collect();
        mcp_servers.retain(|s| !measured.contains(&s.name));
        mcp_servers.extend(schemas);
    }
}

fn list_dir(path: &Path) -> Option<fs::ReadDir> {
    match fs::read_dir(path) {
        Ok(entries) => Some(entries),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            eprintln!("Warning: cannot list {}: {e}", path.display());
            None
        }
    }
}
fn readable_entries<'a, T: 'a>(
    items: impl Iterator<Item = std::io::Result<T>> + 'a,
    dir: &'a Path,
) -> impl Iterator<Item = T> + 'a {
    items.filter_map(move |item| match item {
        Ok(entry) => Some(entry),
        Err(err) => {
            eprintln!("Warning: cannot read entry in {}: {err}", dir.display());
            None
        }
    })
}

fn scan_mcp_schema_dir(
    model: Model,
    client: &str,
    mcp_dir: &Path,
    catalog: &Catalog,
    out: &mut Vec<McpServerFinding>,
    disabled: &BTreeSet<String>,
) {
    let Ok(entries) = fs::read_dir(mcp_dir) else {
        eprintln!("Warning: cannot list {}", mcp_dir.display());
        return;
    };

    for entry in readable_entries(entries, mcp_dir) {
        let server_path = entry.path();
        if !server_path.is_dir() {
            continue;
        }
        let server_name = entry.file_name().to_string_lossy().to_string();
        if disabled.contains(&server_name) {
            continue;
        }
        let mut definitions = BTreeMap::new();

        if let Ok(files) = fs::read_dir(&server_path) {
            // Stable precedence for conflicting definitions, independent of read_dir order.
            let mut paths: Vec<_> = readable_entries(files, &server_path)
                .map(|file| file.path())
                .collect();
            paths.sort();
            for fp in paths {
                if fp.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                let Ok(content) = fs::read_to_string(&fp) else {
                    eprintln!("Warning: cannot read {}", fp.display());
                    continue;
                };
                let Ok(serde_json::Value::Object(schema)) = serde_json::from_str(&content) else {
                    eprintln!("Warning: invalid schema {}", fp.display());
                    continue;
                };
                let name = schema
                    .get("name")
                    .and_then(|v| v.as_str())
                    .filter(|n| !n.trim().is_empty());
                if let Some(name) = name {
                    let definition = serde_json::to_string(&schema).unwrap();
                    if let Some(previous) = definitions.get(name) {
                        if previous != &definition {
                            eprintln!("Warning: conflicting tool definition {:?} in {}. Keeping the first file by name.",name,fp.display());
                        }
                        continue;
                    }
                    definitions.insert(name.to_owned(), definition);
                } else {
                    eprintln!("Warning: missing or invalid tool name in {}", fp.display());
                }
            }
        } else {
            eprintln!("Warning: cannot list {}", server_path.display());
        }

        if definitions.is_empty() {
            continue;
        }
        let tokens = definitions.values().map(|text| model.count(text)).sum();
        let tool_names: Vec<_> = definitions.into_keys().collect();
        let tool_count = tool_names.len();

        out.push(McpServerFinding {
            canonical_key: catalog.canonical_key(&server_name),
            name: server_name,
            client: client.to_string(),
            config_path: server_path,
            tool_count: Some(tool_count),
            tool_names,
            measured: true,
            accuracy: model.method().into(),
            tokens_per_turn: Some(tokens),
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
        eprintln!("Warning: cannot open {}", path.display());
        return;
    };
    let reader = BufReader::new(file);
    // Deserialize only activation flags, ignoring credentials and arguments.
    let Ok(config) = serde_json::from_reader::<_, McpConfigKeys>(reader) else {
        eprintln!("Warning: invalid or unreadable JSON in {}", path.display());
        return;
    };
    let Some(servers) = config.mcp_servers else {
        return;
    };

    add_servers(client, path, &servers, catalog, seen_server_names, out);
}

#[derive(Deserialize, Default)]
struct CodexConfig {
    #[serde(default)]
    mcp_servers: BTreeMap<String, ServerEntry>,
}
// A bad flag must not discard activation settings for sibling servers.
#[derive(Deserialize)]
#[serde(untagged)]
enum ServerEntry {
    Valid(ServerFlags),
    Invalid(serde::de::IgnoredAny),
}

#[derive(Deserialize)]
struct ServerFlags {
    enabled: Option<bool>,
    disabled: Option<bool>,
}

fn scan_codex(
    client: &str,
    seen: &mut BTreeSet<String>,
    root: &Path,
    catalog: &Catalog,
    out: &mut Vec<McpServerFinding>,
    paths: &mut Vec<PathBuf>,
) {
    let path = root.join("config.toml");
    let content = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(_) => {
            eprintln!("Warning: cannot read {}", path.display());
            return;
        }
    };
    paths.push(path.clone());
    let Ok(config) = toml::from_str::<CodexConfig>(&content) else {
        eprintln!("Warning: invalid TOML in {}", path.display());
        return;
    };
    drop(content);
    add_servers(client, &path, &config.mcp_servers, catalog, seen, out);
}

fn add_servers(
    client: &str,
    path: &Path,
    servers: &BTreeMap<String, ServerEntry>,
    catalog: &Catalog,
    seen_server_names: &mut BTreeSet<String>,
    out: &mut Vec<McpServerFinding>,
) {
    for (server_name, entry) in servers {
        let ServerEntry::Valid(flags) = entry else {
            eprintln!(
                "Warning: skipping invalid server entry {:?} in {}",
                server_name,
                path.display()
            );
            continue;
        };
        if flags.enabled == Some(false) || flags.disabled == Some(true) {
            seen_server_names.insert(server_name.clone());
            out.retain(|s| s.name != *server_name);
            continue;
        }
        if !seen_server_names.insert(server_name.clone()) {
            continue;
        }
        out.push(McpServerFinding {
            canonical_key: catalog.canonical_key(server_name),
            name: server_name.clone(),
            client: client.to_string(),
            config_path: path.to_path_buf(),
            tool_count: None,
            tool_names: Vec::new(),
            measured: false,
            accuracy: "unknown".into(),
            tokens_per_turn: None,
            duplicate_of: None,
            duplicate_overlap: None,
            suggestion: None,
        });
    }
}

fn scan_skills_roots(
    model: Model,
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
            if let Some(plugins) = list_dir(pdir) {
                for plugin in readable_entries(plugins, pdir) {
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
                let cost = model.count(&format!("{name}: {desc}"));
                total_tokens += cost;
                per_skill.push(SkillEntry { name, tokens: cost });
            }
        } else {
            eprintln!("Warning: cannot read {}", path.display());
        }
    }

    if per_skill.is_empty() {
        return;
    }

    per_skill.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.name.cmp(&b.name)));
    let skill_count = per_skill.len();

    out.push(SkillSummary {
        model,
        accuracy: model.method().into(),
        client: client.to_string(),
        directory: skills_dir.to_path_buf(),
        skill_count,
        tokens_per_turn: total_tokens,
        top_skills: per_skill,
    });
}

fn collect_skill_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        eprintln!("Warning: cannot list {}", dir.display());
        return;
    };
    for entry in readable_entries(entries, dir) {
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

        let report = scan_local_setup(Some(dir.path()), None, Model::Heuristic, true);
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
        scan_skills_roots(
            Model::Heuristic,
            "Claude Code",
            &skills_dir,
            None,
            &mut skills,
            &mut scanned,
        );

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

        let report = scan_local_setup(Some(dir.path()), None, Model::Heuristic, true);
        assert_eq!(report.mcp_servers.len(), 2);
        assert_eq!(report.duplicate_count, 0);
        let gh = report
            .mcp_servers
            .iter()
            .find(|s| s.name == "github")
            .unwrap();
        assert!(gh.measured);
    }

    #[test]
    fn directory_entry_errors_do_not_hide_later_files() {
        let items = [
            Ok(1),
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied)),
            Ok(2),
        ];
        assert_eq!(
            readable_entries(items.into_iter(), Path::new("fixture")).collect::<Vec<_>>(),
            [1, 2]
        );
    }
}
