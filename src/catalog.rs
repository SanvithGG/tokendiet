use crate::model::{McpServerFinding, Suggestion};
use serde::Deserialize;

const EMBEDDED_CATALOG: &str = include_str!("../data/alternatives.json");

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
        // Fallback normalization for suffix/prefix noise like foo-mcp / foo_mcp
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

/// Marks duplicate servers sharing the same `(client, canonical_key)` so the second
/// and subsequent occurrences suggest removal for 100% savings.
pub fn annotate_duplicates_and_suggestions(findings: &mut [McpServerFinding], catalog: &Catalog) {
    // Sort deterministically: client, then largest token count first so the primary
    // (or biggest) entry keeps the real alternative suggestion and duplicates get flagged.
    findings.sort_by(|a, b| {
        a.client
            .cmp(&b.client)
            .then_with(|| b.tokens_per_turn.cmp(&a.tokens_per_turn))
            .then_with(|| a.name.cmp(&b.name))
    });

    let mut seen: std::collections::HashMap<(String, String), String> =
        std::collections::HashMap::new();

    for finding in findings.iter_mut() {
        let key = (finding.client.clone(), finding.canonical_key.clone());
        if let Some(original_name) = seen.get(&key) {
            finding.duplicate_of = Some(original_name.clone());
            finding.suggestion = Some(Suggestion {
                kind: "duplicate".to_string(),
                alternative: format!("Remove duplicate of `{original_name}`"),
                example: format!("Keep only `{original_name}` enabled"),
                reason: format!(
                    "Appears to expose the same `{}` integration as `{original_name}` in {}.",
                    finding.canonical_key, finding.client
                ),
                estimated_savings_tokens: finding.tokens_per_turn,
            });
        } else {
            seen.insert(key, finding.name.clone());
            finding.suggestion = catalog.suggest(&finding.canonical_key, finding.tokens_per_turn);
        }
    }

    // Re-sort by tokens descending for display.
    findings.sort_by(|a, b| {
        b.tokens_per_turn
            .cmp(&a.tokens_per_turn)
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
        catalog: &Catalog,
    ) -> McpServerFinding {
        McpServerFinding {
            name: name.to_string(),
            canonical_key: catalog.canonical_key(name),
            client: client.to_string(),
            config_path: PathBuf::from("test"),
            tool_count: 10,
            measured: true,
            tokens_per_turn: tokens,
            duplicate_of: None,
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
            sample_finding("Antigravity", "supabase", 2000, &catalog),
            sample_finding("Antigravity", "supabase_mcp", 2000, &catalog),
            sample_finding("Cursor", "supabase", 650, &catalog),
        ];

        annotate_duplicates_and_suggestions(&mut findings, &catalog);

        let dup = findings
            .iter()
            .find(|f| f.client == "Antigravity" && f.name == "supabase_mcp")
            .unwrap();
        assert_eq!(dup.duplicate_of.as_deref(), Some("supabase"));
        assert_eq!(dup.suggestion.as_ref().unwrap().kind, "duplicate");
        assert_eq!(
            dup.suggestion.as_ref().unwrap().estimated_savings_tokens,
            2000
        );

        let cursor = findings.iter().find(|f| f.client == "Cursor").unwrap();
        assert!(cursor.duplicate_of.is_none());
    }
}
