use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Suggestion {
    pub kind: String,
    pub alternative: String,
    pub example: String,
    pub reason: String,
    pub estimated_savings_tokens: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerFinding {
    pub name: String,
    pub canonical_key: String,
    pub client: String,
    pub config_path: PathBuf,
    pub tool_count: usize,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub tool_names: Vec<String>,
    /// True if token count was measured from actual tool JSON schemas; false if estimated.
    pub measured: bool,
    pub tokens_per_turn: usize,
    pub duplicate_of: Option<String>,
    /// `(matching_tools, total_tools)` when duplicate was confirmed by tool-name overlap.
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
    pub client: String,
    pub directory: PathBuf,
    pub skill_count: usize,
    pub tokens_per_turn: usize,
    pub top_skills: Vec<SkillEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientTotal {
    pub client: String,
    pub mcp_tokens: usize,
    pub skill_tokens: usize,
    pub total_tokens: usize,
    pub mcp_savings: usize,
    pub duplicate_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditReport {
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
