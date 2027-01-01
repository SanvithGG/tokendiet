use crate::model::{McpServerFinding, Suggestion};
use serde::Deserialize;
use std::collections::{BTreeSet, HashMap};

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
            alternative: entry.alternative.clone(),
            example: entry.example.clone(),
            reason: entry.reason.clone(),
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

/// Marks duplicate servers sharing the same `(client, canonical_key)` OR >= 60% overlapping
/// tool names within the same client so the second occurrence suggests removal for 100% savings.
pub fn annotate_duplicates_and_suggestions(findings: &mut [McpServerFinding], catalog: &Catalog) {
    findings.sort_by(|a, b| {
        a.client
            .cmp(&b.client)
            .then_with(|| b.tokens_per_turn.cmp(&a.tokens_per_turn))
            .then_with(|| a.name.cmp(&b.name))
    });

    let mut seen_keys: HashMap<(String, String), (String, BTreeSet<String>)> = HashMap::new();
    let mut seen_tools: HashMap<String, Vec<(String, BTreeSet<String>)>> = HashMap::new();

    for finding in findings.iter_mut() {
        let tool_set: BTreeSet<String> = finding
            .tool_names
            .iter()
            .map(|t| t.to_ascii_lowercase())
            .collect();
        let key = (finding.client.clone(), finding.canonical_key.clone());

        if let Some((original_name, orig_tools)) = seen_keys.get(&key) {
            let overlap = tool_overlap(orig_tools, &tool_set);
            let reason = match overlap {
                Some((m, total)) => format!("{m} of {total} tools match `{original_name}`."),
                None => format!(
                    "Appears to expose the same `{}` integration as `{original_name}` in {}.",
                    finding.canonical_key, finding.client
                ),
            };
            let alt = match overlap {
                Some((m, total)) => {
                    format!("Remove duplicate of `{original_name}` ({m}/{total} tools match)")
                }
                None => format!("Remove duplicate of `{original_name}`"),
            };
            finding.duplicate_of = Some(original_name.clone());
            finding.duplicate_overlap = overlap;
            finding.suggestion = Some(Suggestion {
                kind: "duplicate".to_string(),
                alternative: alt,
                example: format!("Keep only `{original_name}` enabled"),
                reason,
                estimated_savings_tokens: finding.tokens_per_turn,
            });
            continue;
        }

        // Check tool-name overlap even when server names differ completely.
        let mut matched_by_tools: Option<(String, (usize, usize))> = None;
        if let Some(prev_list) = seen_tools.get(&finding.client) {
            for (orig_name, orig_tools) in prev_list {
                if let Some(ov) = tool_overlap(orig_tools, &tool_set) {
                    matched_by_tools = Some((orig_name.clone(), ov));
                    break;
                }
            }
        }

        if let Some((orig_name, (m, total))) = matched_by_tools {
            finding.duplicate_of = Some(orig_name.clone());
            finding.duplicate_overlap = Some((m, total));
            finding.suggestion = Some(Suggestion {
                kind: "duplicate".to_string(),
                alternative: format!("Remove duplicate of `{orig_name}` ({m}/{total} tools match)"),
                example: format!("Keep only `{orig_name}` enabled"),
                reason: format!(
                    "{m} of {total} tool names overlap with `{orig_name}` despite different server names."
                ),
                estimated_savings_tokens: finding.tokens_per_turn,
            });
        } else {
            seen_keys.insert(key, (finding.name.clone(), tool_set.clone()));
            if tool_set.len() >= 2 {
                seen_tools
                    .entry(finding.client.clone())
                    .or_default()
                    .push((finding.name.clone(), tool_set));
            }
            finding.suggestion = catalog.suggest(&finding.canonical_key, finding.tokens_per_turn);
        }
    }

    findings.sort_by(|a, b| {
        a.client
            .cmp(&b.client)
            .then_with(|| b.tokens_per_turn.cmp(&a.tokens_per_turn))
            .then_with(|| a.name.cmp(&b.name))
    });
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
            tool_count: tools.len(),
            tool_names: tools.iter().map(|s| s.to_string()).collect(),
            measured: true,
            tokens_per_turn: tokens,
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
        assert_eq!(
            dup.suggestion.as_ref().unwrap().estimated_savings_tokens,
            2000
        );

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
        assert_eq!(dup.duplicate_of.as_deref(), Some("alpha_tools"));
        assert_eq!(dup.duplicate_overlap, Some((3, 4)));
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
}
