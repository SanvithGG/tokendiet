# tokendiet

**Find out how many tokens your AI coding agent burns *before* you type a message — and what to swap out.**

`tokendiet` is a fast, read-only, zero-telemetry Rust CLI that scans your local **Claude Code**, **Claude Desktop**, **Cursor**, and **Antigravity** setups to:

1. Measure the **per-turn prompt token tax** of every MCP server schema and installed skill description.
2. Catch **duplicate MCP servers** exposing the same integration twice (e.g. `supabase` + `supabase_mcp`).
3. Recommend **lower-token swap-in alternatives** (e.g. `github-mcp` → `gh` CLI, lazy-loading browser MCPs) with estimated savings.

> **100% read-only & private:** `tokendiet` never modifies files, makes zero network calls, and never reads or prints `env`, `headers`, API keys, or tokens.

---

## Example Output

```text
tokendiet v0.1.0 — static agent token audit
Total configured schema surface (if eagerly loaded): ~35,420 tokens/turn

  MCP SERVER                 CLIENT        TOOLS   TOK/TURN  SUGGESTION
  ----------------------------------------------------------------------------------------------
  github-mcp-server          Antigravity      46     13,907  gh CLI (zero schema overhead on idle turns) (-13,211)
  supabase                   Antigravity      36      8,448  `supabase` CLI + `psql` (-6,758)
  supabase_mcp (dup!)        Antigravity      36      8,448  Remove duplicate of `supabase` (-8,448)
  sequential-thinking        Antigravity       1        605  Remove on reasoning models (-605)

Potential MCP savings: -29,022 tokens/turn (82% reduction) | 1 duplicate server(s) detected
Note: Read-only audit — no files were modified and no secrets were read.
```

> *Note:* Some clients lazy-load MCP schemas on disk rather than sending every tool definition on every prompt. `tokendiet` reports your **configured schema surface** so you can spot duplicates, oversized servers, and easy CLI swaps.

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

## Usage

```sh
# Scan your local agent setups (default table output)
tokendiet

# Shareable Markdown card for GitHub / Reddit / X
tokendiet --format markdown

# Machine-readable JSON for CI or scripts
tokendiet --format json

# Audit a specific directory (expects mcp/, skills/, or mcp.json)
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
