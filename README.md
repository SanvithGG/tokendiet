# tokendiet

**Find out how many tokens your AI coding agent burns *before* you type a message — and what to swap out.**

`tokendiet` is a fast, read-only, zero-telemetry Rust CLI that scans your local **Claude Code**, **Claude Desktop**, **Cursor**, **Codex**, and **Antigravity** setups to:

1. Estimate the context cost of each discovered MCP server schema and installed skill description.
2. Flag matching tool sets and possible overlap (e.g. `supabase` + `supabase_mcp`).
3. Recommend **lower-token swap-in alternatives** (e.g. `github-mcp` → `gh` CLI, lazy-loading browser MCPs) with estimated savings.

**Privacy.** The audit runs locally without network requests or configuration changes. The TOML parser temporarily loads the full config, including any credentials, into memory. JSON parsing retains server names and activation flags only. Client filtering happens before discovery. Reports include names and paths, so review them before sharing. Server credentials, arguments and headers are omitted.

## Reading an audit

- By default, cached schemas use a character-based estimate of compact JSON. In JSON output, `measured: true` indicates schema availability. Check the accuracy field for the counting method.
- Servers without schemas show as unknown and contribute nothing to totals. Both `tool_count` and `tokens_per_turn` are null for these servers. Shares use the known token total for each client, including skills. Review substitutes against your permissions and workflows before switching. Actual loading depends on the client.
- A DUP tag means matching integration names and identical nonempty tool-name sets. Even identical names can point to different accounts. Partial overlaps and possible duplicates need review too. Matching alone contributes zero savings.
- Scan warnings go to stderr so JSON stays parseable. Check warnings before relying on an incomplete report.
- Codex discovery checks `$CODEX_HOME` (default `~/.codex`) for `config.toml` and `skills/`. Servers with `enabled = false` are skipped.

With `--path`, schemas, TOML and JSON servers belong to one Custom client. Explicitly disabled names (enabled=false or disabled=true) override matching cached schemas and other config entries. Active servers use cached schemas when available. Each tool file must have a nonempty string name. In a syntactically valid config, invalid server entries produce warnings without discarding valid siblings.

Within a server, identical definitions with the same tool name count once, even if JSON formatting or key order differs. Conflicting definitions use the first file in filename order and emit a warning. Review those warnings before relying on totals.

## Check an improvement

The default audit ranks recommendations by configured size. JSON uses `savings_basis: "not_projected"` and zero savings fields when projections are off. Unknown servers serialize as null in the tokens_per_turn field and are excluded from totals. An unmatched --client filter exits with status 2.

### JSON totals

The report and each entry in `client_totals` include `unknown_schema_count`, `totals_complete` and `totals_basis`. If any reported server lacks a cost, the basis is `known_sources_only` and completeness is false. A zero MCP subtotal can then mean no schemas were available. Known skill costs still contribute to the total.

With no missing costs the basis is `all_reported_sources` and completeness is true. This describes coverage of reported rows only. It cannot establish runtime loading, billing, or whether a scan skipped unreadable files.

Use `tokendiet --scenario` for a low-confidence projection. It assumes every available schema loads eagerly and applies fixed catalog percentages. Projected rows show the assumed percentage (assumed_savings_pct in JSON). These percentages have not been validated against session usage. A deferred server could already cost very little.

To compare supplied input counts, repeat the same prompts in fresh sessions with the same model and client, changing only one server setting. Record input tokens from the client for each paired run. Example with illustrative counts:

```sh
tokendiet compare --before 1200,1300,1100 --after 900,950,1000
```

The percentage compares total input across paired runs. Negative means lower. This command uses supplied counts only and cannot isolate the effect of a server from other prompt changes.

### Compare Codex session logs locally

```sh
tokendiet sessions --before old1.jsonl --after new1.jsonl --before old2.jsonl --after new2.jsonl
```

Supply one complete Codex rollout per file. Unrelated event types are ignored. Invalid JSON or malformed token counts produce an error. Files pair by argument order. TokenDiet reads only named files and uses the last cumulative token_count total in each. Cached input is part of input, and its median is unknown if any run on that side omits it. Cumulative input and cached input must never decrease. The median paired change uses each after minus its matching before. Compare equivalent workloads. Whole-session counts cannot establish MCP savings or which tools loaded.

## Example

```text
browser_a   4 tools   click, fill, hover, navigate
browser_b   4 tools   click, fill, hover, screenshot
```

These servers share three tools. Removing the second could lose screenshot support, so TokenDiet flags partial overlap without claiming savings.

## Install

```sh
cargo install --path .
```

Or build from source:

```sh
git clone https://github.com/SanvithGG/tokendiet.git
cd tokendiet
cargo build --release
```

## Offline model counting (v0.2.0)

The default build uses a lightweight heuristic. To include the tokenizer and its offline vocabularies, build from this checkout with the optional feature.

```sh
cargo install --path . --features tokenizer
tokendiet --model gpt-5
tokendiet --model gpt-4o --format json
tokendiet skills --model gpt-4 --top 5
```

GPT-5 and GPT-4o use `o200k_base`. GPT-4 uses `cl100k_base`. The model selects an encoding for all scanned clients. No model is contacted. Use `--model heuristic` for the default behavior in either build.

| Accuracy | Input |
| --- | --- |
| Tokenized | Compact JSON per schema or the skill text `name: description`, counted separately with the selected encoding |
| Estimated | Character-based approximation of the same text |
| Unknown | No schema available. Excluded from totals. |

The audit cannot observe client wrappers, lazy loading or billed usage. Savings remain estimates. JSON includes the selected model and per-server or per-skill-group accuracy.

### Local verification

```sh
cargo test --locked
cargo test --locked --features tokenizer
cargo test --release --features tokenizer benchmark_counts -- --ignored --nocapture
```

Reference tests use examples from the [OpenAI token counting cookbook](https://cookbook.openai.com/examples/how_to_count_tokens_with_tiktoken). The manual benchmark times 1,000 repetitions of the short reference set after initializing each encoder. It excludes scanning and startup.

## Usage

```sh
# Scan your local agent setups (default colored table output)
tokendiet

# Show all rows including small servers with no action needed
tokendiet --all

# Filter to a single client (Antigravity, Claude Code, Claude Desktop, Cursor, Codex)
tokendiet --client Antigravity

# Rank the heaviest installed skills by frontmatter token cost
tokendiet skills --top 15
tokendiet skills --format markdown

# Shareable Markdown card or machine-readable JSON
tokendiet --format markdown
tokendiet --format json

# Disable ANSI colors (also respects NO_COLOR and non-TTY stdout)
tokendiet --no-color

# Audit a specific directory (expects mcp/, skills/, config.toml, or mcp.json)
tokendiet --path ./my-agent-setup
```

## Contributing a New Alternative Rule

Alternatives live in [`data/alternatives.json`](data/alternatives.json). PRs adding new MCP-to-CLI swaps or lazy-loading suggestions are very welcome!

```json
{
  "id": "example",
  "match_names": ["example", "example-mcp"],
  "alternative": "Native `example` CLI",
  "example": "example list",
  "estimated_savings_pct": 90,
  "kind": "cli-swap",
  "reason": "Why the CLI/lazy-load option saves per-turn tokens."
}
```

## License

[MIT](LICENSE)
