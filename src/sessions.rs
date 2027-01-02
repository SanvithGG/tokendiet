use serde::Deserialize;
use serde_json::json;
use std::{
    fs::File,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(tag = "type")]
enum Event {
    #[serde(rename = "event_msg")]
    Message { payload: Option<Payload> },
    #[serde(other)]
    Other,
}
#[derive(Deserialize)]
#[serde(tag = "type")]
enum Payload {
    #[serde(rename = "token_count")]
    TokenCount { info: Option<Info> },
    #[serde(other)]
    Other,
}
#[derive(Deserialize)]
struct Info {
    total_token_usage: Option<Usage>,
}
#[derive(Deserialize)]
struct Usage {
    input_tokens: u32,
    cached_input_tokens: Option<u32>,
}

fn read(path: &Path) -> Result<Usage, String> {
    let file = File::open(path).map_err(|_| format!("Cannot read {}", path.display()))?;
    let mut last_cached = None;
    let mut last: Option<Usage> = None;
    for (i, line) in BufReader::new(file).lines().enumerate() {
        let line = line.map_err(|_| format!("Unreadable line {}", i + 1))?;
        if line.trim().is_empty() {
            continue;
        }
        let event: Event = serde_json::from_str(&line).map_err(|_| {
            format!(
                "Invalid session record in {} at line {}",
                path.display(),
                i + 1
            )
        })?;
        let Event::Message {
            payload: Some(Payload::TokenCount { info }),
        } = event
        else {
            continue;
        };
        if let Some(u) = info.and_then(|v| v.total_token_usage) {
            if u.cached_input_tokens
                .is_some_and(|c| c > u.input_tokens || last_cached.is_some_and(|prev| prev > c))
                || last
                    .as_ref()
                    .is_some_and(|prev| prev.input_tokens > u.input_tokens)
            {
                return Err("Inconsistent cumulative usage".into());
            }
            last_cached = u.cached_input_tokens.or(last_cached);
            last = Some(u);
        }
    }
    last.ok_or_else(|| format!("No cumulative Codex usage in {}", path.display()))
}
fn median(mut xs: Vec<i64>) -> f64 {
    xs.sort_unstable();
    (xs[(xs.len() - 1) / 2] + xs[xs.len() / 2]) as f64 / 2.0
}
pub fn compare(before: &[PathBuf], after: &[PathBuf], as_json: bool) -> Result<String, String> {
    if before.is_empty() || before.len() != after.len() {
        return Err("Provide equal numbers of before and after files".into());
    }
    let load = |paths: &[PathBuf]| paths.iter().map(|p| read(p)).collect::<Result<Vec<_>, _>>();
    let a = load(before)?;
    let b = load(after)?;
    let inputs = |runs: &[Usage]| {
        runs.iter()
            .map(|u| i64::from(u.input_tokens))
            .collect::<Vec<_>>()
    };
    let cached = |runs: &[Usage]| {
        runs.iter()
            .map(|u| u.cached_input_tokens.map(i64::from))
            .collect::<Option<Vec<_>>>()
            .map(median)
    };
    let changes = a
        .iter()
        .zip(&b)
        .map(|(x, y)| i64::from(y.input_tokens) - i64::from(x.input_tokens))
        .collect();
    let (x, y, d) = (median(inputs(&a)), median(inputs(&b)), median(changes));
    let (ca, cb) = (cached(&a), cached(&b));
    let n = a.len();
    if as_json {
        return Ok(json!({"basis":"codex_cumulative_usage","pairs":n,"median_input_before":x,"median_input_after":y,"median_paired_change":d,"median_cached_before":ca,"median_cached_after":cb}).to_string());
    }
    let show = |v: Option<f64>| v.map_or_else(|| "unknown".into(), |v| v.to_string());
    Ok(format!("{n} paired sessions\nMedian input tokens: {x} -> {y}\nMedian paired change: {d:+}\nMedian cached input (included): {} -> {}\nWhole-session usage. Other prompt changes can affect these counts.",show(ca),show(cb)))
}
