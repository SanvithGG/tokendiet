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
  ◆ tokendiet v0.2.0  static AI agent token audit
  ────────────────────────────────────────────────────────────────────────────────────────────────────────────────

  Antigravity  (49,810 tok/turn · if all loaded eagerly)
  ────────────────────────────────────────────────────────────────────────────────────────────────────────────────
  SOURCE                          COUNT   TOK/TURN  SHARE          SUGGESTION
  github-mcp-server                  46     13,907  ━━──────  28%  gh CLI (zero schema overhead on idle turns) (-13,211)
  Installed skills (frontmatter)     94     10,500  ━━──────  21%  Run `tokendiet skills` to see heaviest
  supabase                           36      8,448  ━───────  17%  `supabase` CLI + `psql` (-6,758)
  supabase_mcp DUP                   36      8,448  ━───────  17%  Remove duplicate of `supabase` (36/36 tools match) (-8,448)
  sequential-thinking                 1        605  ━───────   1%  Remove on reasoning models (-605)
  Subtotal MCP savings: -29,022 of 39,310 MCP tokens (74%)

  ╭──────────────────────────────────────────────────────────────────────────────────────────╮
  │  TOP ACTIONS                                                                             │
  │  1. github-mcp-server (Antigravity) → gh CLI (zero schema overhead on idle turns) -13,211│
  │  2. supabase_mcp (Antigravity) → Remove duplicate of `supabase` (36/36 tools mat…  -8,448│
  │  3. supabase (Antigravity) → `supabase` CLI + `psql`                               -6,758│
  │  Total savings: -29,022 of 39,310 MCP (74%)  ━━━━━━━━━━━━────  1 dup(s)                  │
  ╰──────────────────────────────────────────────────────────────────────────────────────────╯
  Read-only audit · Zero network · ? / ~650 = config-only fallback (no schema on disk) · IgnoredAny skips secrets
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
# Scan your local agent setups (default colored table output)
tokendiet

# Show all rows including small servers with no action needed
tokendiet --all

# Filter to a single client (Antigravity, Claude Code, Claude Desktop, Cursor)
tokendiet --client Antigravity

# Rank the heaviest installed skills by frontmatter token cost
tokendiet skills --top 15
tokendiet skills --format markdown

# Shareable Markdown card or machine-readable JSON
tokendiet --format markdown
tokendiet --format json

# Disable ANSI colors (also respects NO_COLOR and non-TTY stdout)
tokendiet --no-color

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
