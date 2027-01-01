/// Fast, deterministic, offline token estimator tuned for English prose and JSON schemas.
///
/// JSON punctuation, braces, and short keys tend to tokenize slightly more densely than
/// plain English (~3.5 chars/token vs ~4.0 chars/token).
pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }

    let mut alnum_chars = 0usize;
    let mut punct_chars = 0usize;
    let mut whitespace_runs = 0usize;
    let mut in_ws = false;

    for ch in text.chars() {
        if ch.is_whitespace() {
            if !in_ws {
                whitespace_runs += 1;
                in_ws = true;
            }
        } else {
            in_ws = false;
            if ch.is_ascii_alphanumeric() || ch == '_' {
                alnum_chars += 1;
            } else {
                punct_chars += 1;
            }
        }
    }

    // Rough BPE heuristic:
    // - ~4.0 alnum chars per token
    // - ~2.0 punctuation/symbol chars per token (JSON quotes, colons, braces)
    // - minimal weight for whitespace
    let score =
        (alnum_chars as f64 / 4.0) + (punct_chars as f64 / 2.2) + (whitespace_runs as f64 * 0.15);

    score.ceil().max(1.0) as usize
}

/// Conservative baseline when a server is configured in an MCP JSON file
/// without cached tool schemas available on disk.
pub const ESTIMATED_DEFAULT_SERVER_TOKENS: usize = 650;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_text_is_zero_tokens() {
        assert_eq!(estimate_tokens(""), 0);
    }

    #[test]
    fn prose_estimates_near_four_chars_per_token() {
        let sample = "Search issues and pull requests across repositories using filters.";
        let tokens = estimate_tokens(sample);
        assert!((12..=22).contains(&tokens), "got {tokens}");
    }

    #[test]
    fn json_schema_costs_more_than_equal_length_prose() {
        let prose = "a".repeat(200);
        let schema = r#"{"type":"object","properties":{"owner":{"type":"string"},"repo":{"type":"string"},"state":{"type":"string","enum":["open","closed","all"]},"per_page":{"type":"integer"}},"required":["owner","repo"]}"#;
        assert!(estimate_tokens(schema) > estimate_tokens(&prose));
    }
}
