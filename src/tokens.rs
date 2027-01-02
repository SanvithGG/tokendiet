use clap::ValueEnum;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, ValueEnum, Serialize, Deserialize, PartialEq, Eq)]
pub enum Model {
    #[serde(rename = "heuristic")]
    Heuristic,
    #[value(name = "gpt-5")]
    #[serde(rename = "gpt-5")]
    Gpt5,
    #[value(name = "gpt-4o")]
    #[serde(rename = "gpt-4o")]
    Gpt4o,
    #[value(name = "gpt-4")]
    #[serde(rename = "gpt-4")]
    Gpt4,
}

impl Model {
    pub fn method(self) -> &'static str {
        match self {
            Self::Heuristic => "estimated",
            Self::Gpt5 | Self::Gpt4o => "tokenized (o200k_base)",
            Self::Gpt4 => "tokenized (cl100k_base)",
        }
    }

    pub fn count(self, text: &str) -> usize {
        if self == Self::Heuristic {
            return estimate_tokens(text);
        }
        #[cfg(feature = "tokenizer")]
        {
            let encoder = match self {
                Self::Gpt4 => tiktoken_rs::cl100k_base_singleton(),
                _ => tiktoken_rs::o200k_base_singleton(),
            };
            encoder.encode_ordinary(text).len()
        }
        #[cfg(not(feature = "tokenizer"))]
        unreachable!("model validated before scanning")
    }
}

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

#[cfg(all(test, feature = "tokenizer"))]
mod reference_tests {
    use super::*;
    // OpenAI Cookbook, "How to count tokens with tiktoken", comparing encodings.
    const CASES: &[(&str, usize, usize)] = &[
        ("", 0, 0),
        ("antidisestablishmentarianism", 6, 6),
        ("2 + 2 = 4", 7, 7),
        (
            "\u{304a}\u{8a95}\u{751f}\u{65e5}\u{304a}\u{3081}\u{3067}\u{3068}\u{3046}",
            9,
            8,
        ),
    ];
    #[test]
    fn reference_counts() {
        for &(text, cl, o) in CASES {
            for (model, expected) in [(Model::Gpt4, cl), (Model::Gpt4o, o), (Model::Gpt5, o)] {
                assert_eq!(model.count(text), expected, "{model:?}: {text}");
            }
        }
    }

    #[test]
    #[ignore = "manual timing benchmark"]
    fn benchmark_counts() {
        for model in [Model::Heuristic, Model::Gpt4, Model::Gpt4o, Model::Gpt5] {
            let expected: usize = CASES.iter().map(|(text, _, _)| model.count(text)).sum();
            let start = std::time::Instant::now();
            let mut total = 0;
            for _ in 0..1000 {
                for &(text, _, _) in CASES {
                    total += model.count(std::hint::black_box(text));
                }
            }
            assert_eq!(total, expected * 1000);
            println!(
                "{model:?}: {expected} tokens per set, 1000 sets in {:?}",
                start.elapsed()
            );
        }
    }
}
