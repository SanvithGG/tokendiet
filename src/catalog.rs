use crate::model::{McpServerFinding, Suggestion};
use serde::Deserialize;
use std::collections::BTreeSet;

const EMBEDDED_CATALOG: &str = include_str!("../data/alternatives.json");
const TOOL_OVERLAP_THRESHOLD: f64 = 0.60;

#[derive(Debug, Clone, Deserialize)]
pub struct CatalogEntry {
    pub id: String,
    pub match_names: Vec<String>,
    pub alternative: String,
    pub example: String,
    pub estimated_savings_pct: usize,
    pub kind: String,
    pub reason: String,
}

pub struct Catalog {
    entries: Vec<CatalogEntry>,
}

impl Catalog {
    pub fn load_embedded() -> Self {
        let entries: Vec<CatalogEntry> =
            serde_json::from_str(EMBEDDED_CATALOG).expect("embedded alternatives.json is valid");
        Self { entries }
    }

    pub fn canonical_key(&self, server_name: &str) -> String {
        let lower = server_name.to_ascii_lowercase();
        for entry in &self.entries {
            if entry
                .match_names
                .iter()
                .any(|m| lower == m.to_ascii_lowercase())
            {
                return entry.id.clone();
            }
        }
        let stripped = lower
            .trim_end_matches("-mcp-server")
            .trim_end_matches("_mcp_server")
            .trim_end_matches("-mcp")
            .trim_end_matches("_mcp")
            .trim_start_matches("mcp-server-")
            .trim_start_matches("mcp_");
        if stripped.is_empty() {
            lower
        } else {
            stripped.to_string()
        }
    }

    pub fn suggest(&self, canonical_key: &str, tokens_per_turn: usize) -> Option<Suggestion> {
        let entry = self.entries.iter().find(|e| e.id == canonical_key)?;
        let savings = tokens_per_turn.saturating_mul(entry.estimated_savings_pct) / 100;
        Some(Suggestion {
            kind: entry.kind.clone(),
            alternative: format!("Consider {}", entry.alternative),
            example: entry.example.clone(),
            reason: entry.reason.clone(),
            assumed_savings_pct: (tokens_per_turn > 0).then_some(entry.estimated_savings_pct),
            estimated_savings_tokens: savings,
        })
    }
}

fn tool_overlap(a: &BTreeSet<String>, b: &BTreeSet<String>) -> Option<(usize, usize)> {
    if a.len() < 2 || b.len() < 2 {
        return None;
    }
    let matches = a.intersection(b).count();
    let union = a.union(b).count();
    if union == 0 {
        return None;
    }
    // Use Jaccard similarity (intersection / union) so a large server sharing 2 generic
    // tool names (e.g. `search`, `list`) with a tiny 3-tool server does not false-positive.
    if (matches as f64 / union as f64) >= TOOL_OVERLAP_THRESHOLD {
        Some((matches, b.len()))
    } else {
        None
    }
}

/// Matching tool names cannot establish account or endpoint equivalence.
pub fn annotate_duplicates_and_suggestions(findings: &mut [McpServerFinding], catalog: &Catalog) {
    findings.sort_by(|a, b| {
        a.client
            .cmp(&b.client)
            .then_with(|| b.tokens_per_turn.cmp(&a.tokens_per_turn))
            .then_with(|| a.name.cmp(&b.name))
    });
    let sets: Vec<BTreeSet<String>> = findings
        .iter()
        .map(|f| {
            f.tool_names
                .iter()
                .map(|t| t.to_ascii_lowercase())
                .collect()
        })
        .collect();
    for i in 0..findings.len() {
        let (previous, rest) = findings.split_at_mut(i);
        let current = &mut rest[0];
        current.suggestion = catalog.suggest(
            &current.canonical_key,
            current.tokens_per_turn.unwrap_or_default(),
        );
        current.duplicate_of = None;
        current.duplicate_overlap = None;
        // Prefer the strongest evidence, preserving scan order for ties.
        let best = previous
            .iter()
            .enumerate()
            .filter(|(_, other)| other.client == current.client)
            .filter_map(|(j, other)| {
                let same_key = other.canonical_key == current.canonical_key;
                let rank = if !sets[i].is_empty() && sets[i] == sets[j] {
                    if same_key {
                        0
                    } else {
                        1
                    }
                } else if tool_overlap(&sets[j], &sets[i]).is_some() {
                    2
                } else if same_key {
                    3
                } else {
                    return None;
                };
                Some((rank, j, other))
            })
            .min_by_key(|(rank, _, _)| *rank);
        if let Some((rank, j, other)) = best {
            let (kind, label) = match rank {
                0 => {
                    current.duplicate_of = Some(other.name.clone());
                    current.duplicate_overlap = Some((sets[i].len(), sets[i].len()));
                    ("duplicate", "Matching tool set")
                }
                2 => ("partial_overlap", "Partial overlap"),
                _ => ("possible_duplicate", "Possible duplicate"),
            };
            current.suggestion = Some(Suggestion {
                kind: kind.into(),
                alternative: format!("{label} with `{}` — review before disabling", other.name),
                example: "Compare accounts, scopes and unique tools".into(),
                reason: format!(
                    "{} shared tool names. Access may differ.",
                    sets[i].intersection(&sets[j]).count()
                ),
                assumed_savings_pct: None,
                estimated_savings_tokens: 0,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn sample_finding(
        client: &str,
        name: &str,
        tokens: usize,
        tools: &[&str],
        catalog: &Catalog,
    ) -> McpServerFinding {
        McpServerFinding {
            name: name.to_string(),
            canonical_key: catalog.canonical_key(name),
            client: client.to_string(),
            config_path: PathBuf::from("test"),
            tool_count: Some(tools.len()),
            tool_names: tools.iter().map(|s| s.to_string()).collect(),
            measured: true,
            accuracy: "estimated".into(),
            tokens_per_turn: Some(tokens),
            duplicate_of: None,
            duplicate_overlap: None,
            suggestion: None,
        }
    }

    #[test]
    fn canonical_key_collapses_supabase_variants() {
        let catalog = Catalog::load_embedded();
        assert_eq!(catalog.canonical_key("supabase"), "supabase");
        assert_eq!(catalog.canonical_key("supabase_mcp"), "supabase");
        assert_eq!(catalog.canonical_key("supabase-mcp-server"), "supabase");
    }

    #[test]
    fn detects_duplicates_within_same_client_only() {
        let catalog = Catalog::load_embedded();
        let mut findings = vec![
            sample_finding("Antigravity", "supabase", 2000, &["a", "b"], &catalog),
            sample_finding("Antigravity", "supabase_mcp", 2000, &["a", "b"], &catalog),
            sample_finding("Cursor", "supabase", 650, &["a", "b"], &catalog),
        ];

        annotate_duplicates_and_suggestions(&mut findings, &catalog);

        let dup = findings
            .iter()
            .find(|f| f.client == "Antigravity" && f.name == "supabase_mcp")
            .unwrap();
        assert_eq!(dup.duplicate_of.as_deref(), Some("supabase"));
        assert_eq!(dup.duplicate_overlap, Some((2, 2)));
        assert_eq!(dup.suggestion.as_ref().unwrap().kind, "duplicate");
        assert_eq!(dup.suggestion.as_ref().unwrap().estimated_savings_tokens, 0);

        let cursor = findings.iter().find(|f| f.client == "Cursor").unwrap();
        assert!(cursor.duplicate_of.is_none());
    }

    #[test]
    fn detects_duplicates_by_tool_overlap_with_different_names() {
        let catalog = Catalog::load_embedded();
        let mut findings = vec![
            sample_finding(
                "Antigravity",
                "alpha_tools",
                3000,
                &["click", "fill", "hover", "navigate"],
                &catalog,
            ),
            sample_finding(
                "Antigravity",
                "beta_browser",
                2500,
                &["click", "fill", "hover", "screenshot"],
                &catalog,
            ),
        ];

        annotate_duplicates_and_suggestions(&mut findings, &catalog);

        let dup = findings.iter().find(|f| f.name == "beta_browser").unwrap();
        assert!(dup.duplicate_of.is_none());
        let advice = dup.suggestion.as_ref().unwrap();
        assert_eq!(advice.kind, "partial_overlap");
        assert_eq!(advice.estimated_savings_tokens, 0);
    }

    #[test]
    fn large_server_sharing_generic_tools_does_not_false_positive() {
        let catalog = Catalog::load_embedded();
        let big_tools: Vec<String> = (0..50)
            .map(|i| format!("tool_{i}"))
            .chain(["search".into(), "list".into()])
            .collect();
        let big_refs: Vec<&str> = big_tools.iter().map(String::as_str).collect();
        let mut findings = vec![
            sample_finding("Antigravity", "huge_platform", 15000, &big_refs, &catalog),
            sample_finding(
                "Antigravity",
                "tiny_lookup",
                800,
                &["search", "list", "get"],
                &catalog,
            ),
        ];

        annotate_duplicates_and_suggestions(&mut findings, &catalog);

        let tiny = findings.iter().find(|f| f.name == "tiny_lookup").unwrap();
        assert!(tiny.duplicate_of.is_none());
    }

    #[test]
    fn exact_match_beats_earlier_overlap_and_ignores_case() {
        let c = Catalog::load_embedded();
        let mut rows = vec![
            sample_finding("Custom", "first", 300, &["a", "b", "c", "x"], &c),
            sample_finding("Custom", "second", 200, &["a", "b", "c", "execute_sql"], &c),
            sample_finding(
                "Custom",
                "second_mcp",
                100,
                &["a", "b", "c", "Execute_SQL"],
                &c,
            ),
            sample_finding("Custom", "third", 90, &["a", "b", "c", "execute_sql"], &c),
        ];
        annotate_duplicates_and_suggestions(&mut rows, &c);
        assert_eq!(rows[2].duplicate_of.as_deref(), Some("second"));
        assert!(rows[2]
            .suggestion
            .as_ref()
            .unwrap()
            .alternative
            .contains("\u{2014} review"));
        assert_eq!(
            rows[3].suggestion.as_ref().unwrap().kind,
            "possible_duplicate"
        );
    }

    #[test]
    fn catalog_assumptions_are_bounded_and_aliases_unambiguous() {
        let catalog = Catalog::load_embedded();
        let mut names = BTreeSet::new();
        for entry in &catalog.entries {
            assert!(entry.estimated_savings_pct <= 100);
            for name in &entry.match_names {
                assert!(
                    names.insert(name.to_ascii_lowercase()),
                    "ambiguous alias {name}"
                );
                assert_eq!(catalog.canonical_key(name), entry.id);
            }
        }
    }
}
