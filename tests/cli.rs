use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
use tempfile::tempdir;

fn audit(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tokendiet"))
        .arg("--path")
        .arg(dir)
        .args(["--format", "json"])
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn codex_excludes_disabled_servers_and_credentials() {
    let root = tempdir().unwrap();
    fs::write(
        root.path().join("config.toml"),
        r#"[mcp_servers.example]
command="local"
env={TOKEN="secret_marker"}
[mcp_servers.off]
enabled=false"#,
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_tokendiet"))
        .env("CODEX_HOME", root.path())
        .args(["--client", "Codex", "--format", "json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(!String::from_utf8_lossy(&output.stdout).contains("secret_marker"));
    let data: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(data["mcp_servers"].as_array().unwrap().len(), 1);
    assert_eq!(data["mcp_servers"][0]["name"], "example");
    assert_eq!(
        data["scanned_paths"],
        serde_json::json!([root.path().join("config.toml")])
    );
}
#[test]
fn invalid_files_warn_without_leaking_contents_or_losing_valid_tools() {
    let root = tempdir().unwrap();
    let server = root.path().join("mcp/test");
    fs::create_dir_all(&server).unwrap();
    for file in ["mcp.json", "config.toml", "mcp/test/bad.json"] {
        fs::write(root.path().join(file), "[secret_marker").unwrap();
    }
    fs::write(server.join("alias.json"), r#"{"name":"real_name"}"#).unwrap();
    let output = audit(root.path(), &[]);
    let warnings = String::from_utf8_lossy(&output.stderr);
    assert!(!warnings.contains("secret_marker"));
    for file in ["mcp.json", "config.toml", "bad.json"] {
        assert!(warnings.contains(file));
    }
    let data: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        data["mcp_servers"][0]["tool_names"],
        serde_json::json!(["real_name"])
    );
    assert!(!audit(&root.path().join("absent"), &[]).status.success());
}
#[test]
fn skills_json_respects_top_without_changing_totals() {
    let dir = tempdir().unwrap();
    for (name, description) in [
        ("light", "Short."),
        (
            "heavy",
            "A much longer skill description that requires substantially more prompt tokens.",
        ),
    ] {
        let skill = dir.path().join("skills").join(name);
        fs::create_dir_all(&skill).unwrap();
        fs::write(
            skill.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {description}\n---\n"),
        )
        .unwrap();
    }

    let run_json = |args: &[&str]| {
        let output = audit(dir.path(), args);
        assert!(output.status.success(), "{:?}", output.stderr);
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let report = run_json(&[]);
    let full = &report["skills"][0];
    let entries = full["top_skills"].as_array().unwrap();
    assert_eq!(full["client"], "Custom");
    assert_eq!(full["skill_count"], 2);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["name"], "heavy");

    for (top, expected_len) in [("1", 1), ("0", 0), ("10", 2)] {
        let result = run_json(&["skills", "--top", top]);
        let summaries = result.as_array().unwrap();
        assert_eq!(summaries.len(), 1);

        let limited = &summaries[0];
        assert_eq!(limited["client"], full["client"]);
        assert_eq!(limited["directory"], full["directory"]);
        assert_eq!(limited["skill_count"], full["skill_count"]);
        assert_eq!(limited["tokens_per_turn"], full["tokens_per_turn"]);
        assert_eq!(
            limited["top_skills"].as_array().unwrap().as_slice(),
            &entries[..expected_len],
            "--top {top} must limit the ranked entries only"
        );
    }
}

#[test]
fn default_mode_labels_estimates_and_unknowns() {
    let root = tempdir().unwrap();
    fs::write(
        root.path().join("mcp.json"),
        r#"{"mcpServers":{"example":{}}}"#,
    )
    .unwrap();
    let output = audit(root.path(), &[]);
    let data: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(data["model"], "heuristic");
    assert_eq!(data["mcp_servers"][0]["accuracy"], "unknown");
    assert!(!audit(root.path(), &["--model", "unrecognized"])
        .status
        .success());
}

#[cfg(not(feature = "tokenizer"))]
#[test]
fn lightweight_build_explains_how_to_enable_models() {
    let root = tempdir().unwrap();
    let output = audit(root.path(), &["--model", "gpt-5"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--features tokenizer"));
}

#[cfg(feature = "tokenizer")]
#[test]
fn tokenizer_counts_local_text_only() {
    let root = tempdir().unwrap();
    let server = root.path().join("mcp/sample");
    let skill = root.path().join("skills/demo");
    fs::create_dir_all(&server).unwrap();
    fs::create_dir_all(&skill).unwrap();
    fs::write(server.join("tool.json"), r#"{ "name": "hello" }"#).unwrap();
    fs::write(
        root.path().join("mcp.json"),
        r#"{"mcpServers":{"unknown":{}}}"#,
    )
    .unwrap();
    fs::write(
        skill.join("SKILL.md"),
        "---\nname: hello\ndescription: world\n---\nignored",
    )
    .unwrap();
    let output = audit(root.path(), &["--model", "gpt-5"]);
    let data: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(data["model"], "gpt-5");
    let rows = data["mcp_servers"].as_array().unwrap();
    let sample = rows.iter().find(|r| r["name"] == "sample").unwrap();
    assert_eq!(sample["accuracy"], "tokenized (o200k_base)");
    assert_eq!(sample["tokens_per_turn"], 5);
    assert!(rows.iter().any(|r| r["accuracy"] == "unknown"));
    let output = audit(root.path(), &["skills", "--model", "gpt-4"]);
    let skills: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(skills[0]["accuracy"], "tokenized (cl100k_base)");
    assert_eq!(skills[0]["tokens_per_turn"], 3);
}

#[test]
fn custom_sources_share_names_and_review_actions() {
    let root = tempdir().unwrap();
    for name in ["demo", "demo_mcp"] {
        let server = root.path().join("mcp").join(name);
        fs::create_dir_all(&server).unwrap();
        fs::write(server.join("tool.json"), r#"{"name":"run"}"#).unwrap();
    }
    fs::write(
        root.path().join("config.toml"),
        "[mcp_servers.demo]\n[mcp_servers.extra]",
    )
    .unwrap();
    fs::write(
        root.path().join("mcp.json"),
        r#"{"mcpServers":{"extra":{}}}"#,
    )
    .unwrap();
    let output = audit(root.path(), &["--client", "Custom"]);
    let data: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(data["mcp_servers"].as_array().unwrap().len(), 3);
    assert_eq!(data["duplicate_count"], 1);
    assert_eq!(data["total_estimated_savings"], 0);
    let table = Command::new(env!("CARGO_BIN_EXE_tokendiet"))
        .arg("--path")
        .arg(root.path())
        .output()
        .unwrap();
    let text = String::from_utf8(table.stdout).unwrap();
    assert!(text
        .split_once("TOP ACTIONS")
        .unwrap()
        .1
        .contains("Matching tool set"));
}

#[test]
fn projections_are_optional_and_unknown_costs_are_excluded() {
    let root = tempdir().unwrap();
    let server = root.path().join("mcp/github");
    fs::create_dir_all(&server).unwrap();
    fs::write(
        server.join("tool.json"),
        r#"{"name":"example","description":"a test tool"}"#,
    )
    .unwrap();
    fs::write(
        root.path().join("mcp.json"),
        r#"{"mcpServers":{"vercel":{}}}"#,
    )
    .unwrap();
    for flags in [vec![], vec!["--scenario"]] {
        let result = audit(root.path(), &flags);
        let data: Value = serde_json::from_slice(&result.stdout).unwrap();
        let assumption = &data["mcp_servers"][0]["suggestion"]["assumed_savings_pct"];
        if flags.is_empty() {
            assert!(assumption.is_null());
        } else {
            assert_eq!(assumption, 95);
        }
        assert_eq!(data["unknown_schema_count"], 1);
        assert_eq!(
            data["total_mcp_tokens"],
            data["mcp_servers"][0]["tokens_per_turn"]
        );
        assert_eq!(data["total_estimated_savings"] == 0, flags.is_empty());
    }
}

#[test]
fn compare_reports_signed_change_and_rejects_unpaired_runs() {
    let run = |after: &str| {
        Command::new(env!("CARGO_BIN_EXE_tokendiet"))
            .args([
                "compare", "--before", "100,200", "--after", after, "--format", "json",
            ])
            .output()
            .unwrap()
    };
    let data: Value = serde_json::from_slice(&run("50,220").stdout).unwrap();
    assert_eq!(data["change_percent"], -10.0);
    assert_eq!(data["lower_pairs"], 1);
    assert!(!run("50").status.success());
}

#[test]
fn no_match_fails_and_unknown_is_null() {
    let root = tempdir().unwrap();
    fs::write(
        root.path().join("mcp.json"),
        r#"{"mcpServers":{"demo":{}}}"#,
    )
    .unwrap();
    let miss = audit(root.path(), &["--client", "typo"]);
    assert!(!miss.status.success() && miss.stdout.is_empty());
    assert!(String::from_utf8_lossy(&miss.stderr).contains("No matching client"));
    let data: Value = serde_json::from_slice(&audit(root.path(), &[]).stdout).unwrap();
    assert_eq!(
        data["mcp_servers"][0].get("tokens_per_turn"),
        Some(&Value::Null)
    );
    assert_eq!(data["total_mcp_tokens"], 0);
}
#[test]
fn narrow_table_and_conditional_skills() {
    let root = tempdir().unwrap();
    let dir = root.path().join("skills/demo");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        "---\nname: demo\ndescription: sample\n---",
    )
    .unwrap();
    for args in [vec![], vec!["skills"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_tokendiet"))
            .env("COLUMNS", "40")
            .arg("--path")
            .arg(root.path())
            .args(args)
            .output()
            .unwrap();
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(out.status.success() && text.contains("demo") || text.contains("Installed skills"));
        assert!(text.lines().all(|l| l.chars().count() <= 40));
        assert!(!text.contains("tokens/turn"));
    }
}
#[test]
fn sessions_use_last_total_and_median_paired_delta() {
    let root = tempdir().unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tokendiet"));
    cmd.args(["sessions", "--format", "json"]);
    for (i, n) in [10, 20, 100, 20, 10, 110].iter().enumerate() {
        let p = root.path().join(i.to_string());
        let event = |v| serde_json::json!({"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":v,"cached_input_tokens":5}}}});
        fs::write(&p, format!("{}\n{}", event(5), event(*n))).unwrap();
        cmd.arg(if i < 3 { "--before" } else { "--after" }).arg(p);
    }
    let data: Value = serde_json::from_slice(&cmd.output().unwrap().stdout).unwrap();
    assert_eq!(data["median_paired_change"], 10.0);
    assert_eq!(data["median_input_before"], 20.0);
    assert_eq!(data["median_cached_before"], 5.0);
}

#[test]
fn unrelated_client_never_reads_custom_config() {
    let root = tempdir().unwrap();
    fs::write(root.path().join("mcp.json"), "{invalid").unwrap();
    let result = audit(root.path(), &["--client", "Codex"]);
    assert_eq!(result.status.code(), Some(2));
    assert!(!String::from_utf8_lossy(&result.stderr).contains("mcp.json"));
}

#[test]
fn disabled_config_overrides_cached_tools_in_both_directions() {
    let root = tempdir().unwrap();
    fs::write(
        root.path().join("config.toml"),
        "[mcp_servers.off]\nenabled=false\n[mcp_servers.other]\nenabled=true",
    )
    .unwrap();
    fs::write(
        root.path().join("mcp.json"),
        r#"{"mcpServers":{"off":{},"other":{"disabled":true},"on":{}}}"#,
    )
    .unwrap();
    for name in ["off", "other", "on"] {
        let dir = root.path().join("mcp").join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("valid.json"), r#"{"name":"click"}"#).unwrap();
        if name != "on" {
            fs::write(dir.join("bad.json"), "{").unwrap();
        }
    }
    let output = audit(root.path(), &[]);
    assert!(output.stderr.is_empty());
    let data: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(data["mcp_servers"].as_array().unwrap().len(), 1);
    assert_eq!(data["mcp_servers"][0]["name"], "on");
    assert_eq!(data["mcp_servers"][0]["measured"], true);
}

#[test]
fn invalid_objects_do_not_inflate_schema_coverage() {
    let root = tempdir().unwrap();
    let dir = root.path().join("mcp/demo");
    fs::create_dir_all(&dir).unwrap();
    for (i, obj) in ["{}", r#"{"name":false}"#, r#"{"name":" "}"#]
        .iter()
        .enumerate()
    {
        fs::write(dir.join(format!("{i}.json")), obj).unwrap();
    }
    fs::write(
        root.path().join("mcp.json"),
        r#"{"mcpServers":{"demo":{}}}"#,
    )
    .unwrap();
    let result = audit(root.path(), &[]);
    assert_eq!(
        String::from_utf8_lossy(&result.stderr)
            .matches("invalid tool name")
            .count(),
        3
    );
    let data: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(data["unknown_schema_count"], 1);
    assert_eq!(data["total_mcp_tokens"], 0);
}

#[test]
fn browser_products_keep_distinct_identities() {
    let root = tempdir().unwrap();
    for name in ["chrome-devtools", "playwright", "puppeteer"] {
        let dir = root.path().join("mcp").join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("click.json"), r#"{"name":"click"}"#).unwrap();
    }
    let data: Value = serde_json::from_slice(&audit(root.path(), &[]).stdout).unwrap();
    assert_eq!(data["duplicate_count"], 0);
    for row in data["mcp_servers"].as_array().unwrap() {
        assert_eq!(row["name"], row["canonical_key"]);
    }
}

#[test]
fn markdown_keeps_pipes_and_newlines_inside_cells() {
    let root = tempdir().unwrap();
    fs::write(
        root.path().join("mcp.json"),
        r#"{"mcpServers":{"a|b\nc":{}}}"#,
    )
    .unwrap();
    let dir = root.path().join("skills/example");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        "---\nname: x|y\ndescription: demo\n---",
    )
    .unwrap();
    for (args, expected) in [(vec![], r"a\|b c"), (vec!["skills"], r"x\|y")] {
        let result = Command::new(env!("CARGO_BIN_EXE_tokendiet"))
            .arg("--path")
            .arg(root.path())
            .args(["--format", "markdown"])
            .args(args)
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&result.stdout).contains(expected));
    }
}

#[test]
fn session_cache_cannot_decrease_across_missing_samples() {
    let root = tempdir().unwrap();
    let log = root.path().join("usage.jsonl");
    let events=[(100,Some(90)),(110,None),(120,Some(5))].map(|(n,c)|serde_json::json!({"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":n,"cached_input_tokens":c}}}}).to_string());
    fs::write(&log, events.join("\n")).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_tokendiet"))
        .args(["sessions", "--before"])
        .arg(&log)
        .arg("--after")
        .arg(&log)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&result.stderr).contains("Inconsistent cumulative usage"));
}

#[test]
fn json_totals_track_schema_coverage_without_losing_skill_costs() {
    let root = tempdir().unwrap();
    let skills = root.path().join("skills/demo");
    fs::create_dir_all(&skills).unwrap();
    fs::write(
        skills.join("SKILL.md"),
        "---\nname: demo\ndescription: useful skill\n---",
    )
    .unwrap();
    fs::write(
        root.path().join("mcp.json"),
        r#"{"mcpServers":{"one":{},"two":{}}}"#,
    )
    .unwrap();
    for (known, name) in ["one", "two", ""].iter().enumerate() {
        let output = audit(root.path(), &[]);
        assert!(output.status.success());
        let data: Value = serde_json::from_slice(&output.stdout).unwrap();
        let client = &data["client_totals"][0];
        for row in [&data, client] {
            assert_eq!(row["unknown_schema_count"], 2 - known);
            assert_eq!(row["totals_complete"], known == 2);
            assert_eq!(
                row["totals_basis"],
                if known == 2 {
                    "all_reported_sources"
                } else {
                    "known_sources_only"
                }
            );
        }
        let skills = data["total_skill_tokens"].as_u64().unwrap();
        let mcp = data["total_mcp_tokens"].as_u64().unwrap();
        assert!(skills > 0);
        assert_eq!(mcp == 0, known == 0);
        assert_eq!(data["total_tokens_per_turn"], skills + mcp);
        assert_eq!(client["total_tokens"], skills + mcp);
        if known < 2 {
            let dir = root.path().join("mcp").join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("tool.json"), r#"{"name":"run"}"#).unwrap();
        }
    }
}

#[test]
fn malformed_json_sibling_preserves_valid_servers() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("mcp.json"),r#"{"mcpServers":{"good":{"command":"node"},"bad":{"disabled":"secret_marker"},"off":{"disabled":true},"broken":42}}"#).unwrap();
    let out = audit(dir.path(), &[]);
    assert!(out.status.success());
    let data: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(data["mcp_servers"].as_array().unwrap().len(), 1);
    assert_eq!(data["mcp_servers"][0]["name"], "good");
    let warnings = String::from_utf8_lossy(&out.stderr);
    assert_eq!(warnings.matches("invalid server entry").count(), 2);
    assert!(!warnings.contains("secret_marker"));
}

#[test]
fn malformed_toml_sibling_does_not_reactivate_cached_server() {
    let dir = tempdir().unwrap();
    let cache = dir.path().join("mcp/off");
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join("run.json"), r#"{"name":"run"}"#).unwrap();
    fs::write(dir.path().join("config.toml"),"[mcp_servers.off]\nenabled=false\n[mcp_servers.bad]\nenabled=\"yes\"\n[mcp_servers.good]\nenabled=true").unwrap();
    let out = audit(dir.path(), &[]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("invalid server entry"));
    let data: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(data["mcp_servers"].as_array().unwrap().len(), 1);
    assert_eq!(data["mcp_servers"][0]["name"], "good");
    assert_eq!(data["total_mcp_tokens"], 0);
}

#[test]
fn equivalent_backups_count_once_and_conflicts_warn() {
    let dir = tempdir().unwrap();
    let cache = dir.path().join("mcp/demo");
    fs::create_dir_all(&cache).unwrap();
    fs::write(
        cache.join("a.json"),
        r#"{"name":"click","description":"demo"}"#,
    )
    .unwrap();
    let baseline = audit(dir.path(), &[]);
    assert!(baseline.status.success());
    fs::write(
        cache.join("b.json"),
        r#"{ "description": "demo", "name": "click" }"#,
    )
    .unwrap();
    let backup = audit(dir.path(), &[]);
    assert_eq!(baseline.stdout, backup.stdout);
    assert!(backup.stderr.is_empty());
    fs::write(
        cache.join("c.json"),
        r#"{"name":"click","description":"a much longer alternative description"}"#,
    )
    .unwrap();
    let conflict = audit(dir.path(), &[]);
    assert_eq!(baseline.stdout, conflict.stdout);
    assert!(String::from_utf8_lossy(&conflict.stderr).contains("conflicting tool definition"));
}

#[test]
fn unrelated_session_shapes_are_ignored_but_bad_usage_is_rejected() {
    let dir = tempdir().unwrap();
    let log = dir.path().join("session.jsonl");
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_tokendiet"))
            .args(["sessions", "--before"])
            .arg(&log)
            .arg("--after")
            .arg(&log)
            .args(["--format", "json"])
            .output()
            .unwrap()
    };
    let valid = r#"{"type":"other","payload":"unrelated"}
{"type":"event_msg","payload":{"type":"other","info":[1,2]}}
{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":123}}}}"#;
    fs::write(&log, valid).unwrap();
    let out = run();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let data: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(data["median_input_before"], 123.0);
    fs::write(&log, valid.replace("123", "false")).unwrap();
    let out = run();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("line 3"));
}

#[test]
fn compare_help_and_output_identify_supplied_pairs() {
    let cli = || Command::new(env!("CARGO_BIN_EXE_tokendiet"));
    let help = cli().args(["compare", "--help"]).output().unwrap();
    assert!(String::from_utf8_lossy(&help.stdout)
        .contains("--before 1200,1300,1100 --after 900,950,1000"));
    let result = cli()
        .args([
            "compare",
            "--before",
            "1200,1300,1100",
            "--after",
            "900,950,1000",
        ])
        .output()
        .unwrap();
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.contains("Supplied input tokens: 3600 -> 2850 (-750, -20.8%)"));
    assert!(!text.contains("Observed"));
}

#[test]
fn unknown_tool_count_is_null_and_known_shares_wrap() {
    let root = tempdir().unwrap();
    let dir = root.path().join("mcp/github");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("tool.json"), r#"{"name":"list"}"#).unwrap();
    fs::write(
        root.path().join("mcp.json"),
        r#"{"mcpServers":{"external":{}}}"#,
    )
    .unwrap();
    let output = audit(root.path(), &[]);
    let data: Value = serde_json::from_slice(&output.stdout).unwrap();
    let rows = data["mcp_servers"].as_array().unwrap();
    let known = rows.iter().find(|r| r["name"] == "github").unwrap();
    let unknown = rows.iter().find(|r| r["name"] == "external").unwrap();
    assert_eq!(unknown.get("tool_count"), Some(&Value::Null));
    assert_eq!(known["tool_count"], 1);
    assert!(known["suggestion"]["alternative"]
        .as_str()
        .unwrap()
        .starts_with("Consider "));
    for width in [32, 60, 113, 114, 160] {
        let result = Command::new(env!("CARGO_BIN_EXE_tokendiet"))
            .env("COLUMNS", width.to_string())
            .arg("--path")
            .arg(root.path())
            .output()
            .unwrap();
        let text = String::from_utf8(result.stdout).unwrap();
        assert!(result.status.success());
        assert!(
            text.lines()
                .all(|line| textwrap::core::display_width(line) <= width),
            "{text}"
        );
        assert!(text.to_lowercase().contains("% of known"), "{text}");
        let actions = text.split_once("TOP ACTIONS").unwrap().1;
        assert!(
            actions
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .contains("Consider the \x60gh\x60 CLI"),
            "{actions}"
        );
        assert!(!actions.contains('\u{2026}'));
    }
}
