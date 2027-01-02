use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Suggestion {
    pub kind: String,
    pub alternative: String,
    pub example: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assumed_savings_pct: Option<usize>,
    pub estimated_savings_tokens: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerFinding {
    pub name: String,
    pub canonical_key: String,
    pub client: String,
    pub config_path: PathBuf,
    pub tool_count: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub tool_names: Vec<String>,
    /// True when the estimate uses cached schemas. Both modes are estimates.
    pub measured: bool,
    pub accuracy: String,
    pub tokens_per_turn: Option<usize>,
    pub duplicate_of: Option<String>,
    /// `(matching_tools, total_tools)` for matching tool sets.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub duplicate_overlap: Option<(usize, usize)>,
    pub suggestion: Option<Suggestion>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillEntry {
    pub name: String,
    pub tokens: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillSummary {
    pub model: crate::tokens::Model,
    pub accuracy: String,
    pub client: String,
    pub directory: PathBuf,
    pub skill_count: usize,
    pub tokens_per_turn: usize,
    pub top_skills: Vec<SkillEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TotalsCoverage {
    pub totals_complete: bool,
    pub totals_basis: String,
    pub unknown_schema_count: usize,
}

impl TotalsCoverage {
    pub fn new(unknown_schema_count: usize) -> Self {
        let totals_complete = unknown_schema_count == 0;
        Self {
            totals_complete,
            totals_basis: if totals_complete {
                "all_reported_sources"
            } else {
                "known_sources_only"
            }
            .into(),
            unknown_schema_count,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientTotal {
    #[serde(flatten)]
    pub coverage: TotalsCoverage,
    pub client: String,
    pub mcp_tokens: usize,
    pub skill_tokens: usize,
    pub total_tokens: usize,
    pub mcp_savings: usize,
    pub duplicate_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditReport {
    pub savings_basis: String,
    #[serde(flatten)]
    pub coverage: TotalsCoverage,
    pub model: crate::tokens::Model,
    pub mcp_servers: Vec<McpServerFinding>,
    pub skills: Vec<SkillSummary>,
    pub client_totals: Vec<ClientTotal>,
    pub total_mcp_tokens: usize,
    pub total_skill_tokens: usize,
    pub total_tokens_per_turn: usize,
    pub total_estimated_savings: usize,
    pub duplicate_count: usize,
    pub scanned_paths: Vec<PathBuf>,
}
