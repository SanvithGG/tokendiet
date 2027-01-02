use serde_json::Value;
use std::{fs, path::Path, process::Command};
use tempfile::tempdir;

fn run_json(path: &Path, args: &[&str]) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_tokendiet"))
        .args(args)
        .arg("--path")
        .arg(path)
        .args(["--format", "json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "CLI failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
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

    let audit = run_json(dir.path(), &[]);
    let full = &audit["skills"][0];
    let entries = full["top_skills"].as_array().unwrap();
    assert_eq!(full["client"], "Custom");
    assert_eq!(full["skill_count"], 2);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["name"], "heavy");

    for (top, expected_len) in [("1", 1), ("0", 0), ("10", 2)] {
        let result = run_json(dir.path(), &["skills", "--top", top]);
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
