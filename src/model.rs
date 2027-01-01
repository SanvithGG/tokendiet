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
    /// True if token count was measured from actual tool JSON schemas; false if estimated.
    pub measured: bool,
    pub tokens_per_turn: usize,
    pub duplicate_of: Option<String>,
    pub suggestion: Option<Suggestion>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillSummary {
    pub client: String,
    pub directory: PathBuf,
    pub skill_count: usize,
    pub tokens_per_turn: usize,
    pub top_skills: Vec<(String, usize)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditReport {
    pub mcp_servers: Vec<McpServerFinding>,
    pub skills: Vec<SkillSummary>,
    pub total_mcp_tokens: usize,
    pub total_skill_tokens: usize,
    pub total_tokens_per_turn: usize,
    pub total_estimated_savings: usize,
    pub duplicate_count: usize,
    pub scanned_paths: Vec<PathBuf>,
}
