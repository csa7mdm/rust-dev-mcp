# rust-dev-mcp

[![CI (3-OS Rust)](https://github.com/csa7mdm/rust-dev-mcp/actions/workflows/ci.yml/badge.svg)](https://github.com/csa7mdm/rust-dev-mcp/actions/workflows/ci.yml)
[![Crates.io](https://img.shields.io/crates/v/rust-dev-mcp.svg)](https://crates.io/crates/rust-dev-mcp)
[![Crates.io downloads](https://img.shields.io/crates/d/rust-dev-mcp.svg)](https://crates.io/crates/rust-dev-mcp)
[![GitHub stars](https://img.shields.io/github/stars/csa7mdm/rust-dev-mcp.svg)](https://github.com/csa7mdm/rust-dev-mcp/stargazers)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/csa7mdm/rust-dev-mcp/badge)](https://scorecard.dev/viewer/?uri=github.com/csa7mdm/rust-dev-mcp)
[![OpenSSF Best Practices](https://www.bestpractices.dev/projects/18981/badge)](https://www.bestpractices.dev/projects/18981)

**Zero-unsafe, zero-dependency Pure-Rust MCP server (`410.0 KB` release binary, `0` external crates) that turns noisy `cargo check`, macro expansion, feature matrix, and binary/WASM bloat checks into compact AI-agent JSON fix-plans and deterministic anti-`unsafe`/`.unwrap()`/`.clone()` hygiene gates.**

Honest engineering trade-off: `rust-dev-mcp` intentionally ships with `0` third-party crates (`std` only) and invokes your local `cargo` toolchain for compiler-accurate diagnostics rather than embedding a multi-hundred-megabyte `rustc` frontend. You get sub-second install, zero transitive CVEs, and exact compiler truth at the cost of requiring `cargo` on `PATH` for `rust_borrow_diagnostics`.

---

## Measured Numbers (v0.2.0, Windows 11 x64, `rustc 1.100.1`)

| Metric | Measured Result |
| --- | --- |
| Release binary size (`opt-level="z"`, LTO, stripped) | `419,840` bytes (`410.0 KB`, `< 1 MB` gate) |
| External crate dependencies | `0` (`std` only) |
| Unsafe blocks (`#![forbid(unsafe_code)]`) | `0` |
| Production `.unwrap()` / `.expect()` calls | `0` (`deny(clippy::unwrap_used, clippy::expect_used)`) |
| MCP stdio framing | Newline JSON-RPC 2.0 + `Content-Length` auto-detect |
| Dogfood `rust-dev-mcp selftest` | `PASS` (6 tools verified in-process) |

---

## 1-Command Install

```bash
cargo install rust-dev-mcp
```

Verify immediately:

```bash
rust-dev-mcp --version
rust-dev-mcp selftest
rust-dev-mcp hygiene .
rust-dev-mcp diagnose .
```

> **Using rust-dev-mcp with your AI coding agent?** If compact borrow diagnostics or feature-matrix token savings helped your workflow, a [GitHub star](https://github.com/csa7mdm/rust-dev-mcp/stargazers) helps other Rust devs find it (and [open an issue](https://github.com/csa7mdm/rust-dev-mcp/issues/new) if a workspace layout needs work).

---

## MCP Client Configuration

Install `rust-dev-mcp` first. The editor must be able to find the binary on its
`PATH`; if it cannot, replace `command` with the full path to the executable.

### Clients using `mcpServers`

For clients that expect a top-level `mcpServers` object:

```json
{
  "mcpServers": {
    "rust-dev-mcp": {
      "command": "rust-dev-mcp",
      "args": ["serve"]
    }
  }
}
```

---

### VS Code

For an editor-managed MCP connection, add this to `.vscode/mcp.json` at the
workspace root. Merge the entry into an existing `servers` object if needed.

```json
{
  "servers": {
    "rust-dev-mcp": {
      "type": "stdio",
      "command": "rust-dev-mcp",
      "args": ["serve"]
    }
  }
}
```

For a new Copilot harness configuration, use the workspace-root `.mcp.json`
instead. It uses `mcpServers`, not `servers`:

```json
{
  "mcpServers": {
    "rust-dev-mcp": {
      "type": "stdio",
      "command": "rust-dev-mcp",
      "args": ["serve"],
      "tools": ["*"]
    }
  }
}
```

See the [VS Code MCP configuration reference](https://code.visualstudio.com/docs/agents/reference/mcp-configuration#portable-configuration) for configuration scope and trust settings.

### Zed

Open the settings JSON with `zed: open settings file` and add this entry under
`context_servers`, keeping any existing server entries.

```json
{
  "context_servers": {
    "rust-dev-mcp": {
      "command": "rust-dev-mcp",
      "args": ["serve"]
    }
  }
}
```

See [Zed's custom MCP server documentation](https://zed.dev/docs/ai/mcp#as-custom-servers).

## MCP Tools (v0.2.0)

### 1. `rust_borrow_diagnostics`
Runs `cargo check --message-format=json` with validated arguments and distills verbose compiler NDJSON into compact AI-agent JSON:
- Classifies ownership/borrow errors (`E0382`, `E0502`, `E0499`, `E0503`, `E0508`, `E0373`, `E0597`, `E0515`, `E0716`, `E0505`, `E0507`, `E0596`, `E0106`, `Future is not Send`).
- Extracts primary spans, `ownership_chain` move/borrow origin spans, and compiler machine-applicable suggestions.
- Attaches a deterministic zero-clone-first `fix_plan` plus `raw_bytes`, `compact_bytes`, and `token_savings_pct`.

### 2. `rust_hygiene_gate`
Lexer-accurate deterministic Rust source scanner (skips `//` comments, nested `/* ... */` comments, normal/raw/byte/C strings, `#[cfg(test)]` blocks by default, and optional custom `exclude_dirs` like `gen/` or `vendor/proto`):
- Flags `unsafe` blocks/items and verifies `#![forbid(unsafe_code)]`.
- Flags `.unwrap()`, `.expect()`, `.unwrap_unchecked()`, excessive `.clone()` calls against a configurable budget, and `panic!`/`todo!`/`unimplemented!`/`dbg!`.
- Returns a deterministic `PASS` / `WARN` / `FAIL` gate verdict.

### 3. `rust_crate_overview`
Zero-subprocess `Cargo.toml` and source tree inspector returning package metadata, edition, MSRV, feature list, dependency counts, `#![forbid(unsafe_code)]` posture, and Rust LOC in under 150 tokens.

### 4. `rust_expand_macro_scoped`
Scoped single-item macro expansion (`cargo expand <item>`) that strips prelude/boilerplate noise for ~80% token savings over full-crate `cargo expand`. Falls back cleanly to a zero-subprocess static macro site scan (`fallback_no_cargo_expand`) when `cargo-expand` is not installed.

### 5. `rust_feature_matrix`
Zero-noise Cargo feature and target matrix checker (`--no-default-features`, default, `--all-features`, individual/custom feature combinations, and cross-targets like `wasm32-unknown-unknown`) paired with a static `#[cfg(...)]` predicate scan.

### 6. `rust_bloat_diff`
Pure-Rust binary and WASM size regression guard with built-in zero-dependency WASM and PE section breakdown, before/after section diffs, `max_bytes` / `max_growth_pct` enforcement, and actionable shrink hints.

---

## CLI Dual Mode

Every MCP tool is also callable directly from your shell or CI pipeline:

```bash
rust-dev-mcp serve                                    # Run stdio MCP server (default)
rust-dev-mcp diagnose [path]                          # Compact borrow/ownership JSON diagnostics
rust-dev-mcp hygiene [path] [--exclude-dir gen]       # Anti-unsafe / unwrap / clone hygiene gate
rust-dev-mcp overview [path]                          # Zero-subprocess Cargo.toml overview
rust-dev-mcp expand <item> [path]                     # Scoped single-item macro expansion
rust-dev-mcp matrix [path] [--target wasm32-unknown-unknown] # Zero-noise feature & target matrix
rust-dev-mcp bloat <bin> [--baseline old] [--max-bytes 1048576] # Binary/WASM bloat diff guard
rust-dev-mcp selftest                                 # Verify MCP JSON-RPC protocol round-trip
```

---

## Documentation

- [Executive One-Pager](docs/ONE-PAGER.md)
- [Grant & Enterprise Pack](docs/GRANT-AND-INVESTOR-PACK.md)
- [Build Log](docs/build-log.md)
- [Wiki Index](docs/wiki/INDEX.md)
- [Security Policy](SECURITY.md)
- [Contributing Guide](CONTRIBUTING.md)

---

## Maqam DevMCP Ecosystem

`rust-dev-mcp` is an independent pure-Rust spoke under the **Maqam DevMCP** umbrella (`https://maqam.dev`), designed to pair cleanly with language-native MCP servers without bloated polyglot monorepos:

| Project | Stack | Focus |
| --- | --- | --- |
| [`rust-dev-mcp`](https://github.com/csa7mdm/rust-dev-mcp) | Pure Rust (`0` crates, `410.0 KB`, `OpenSSF 6.9/10`) | Borrow-checker fix-plans, hygiene gate, scoped macro expand, feature matrix & WASM/binary bloat diff MCP |
| [`DotNetDevMCP`](https://github.com/csa7mdm/DotNetDevMCP) | .NET 10 / Roslyn (`OpenSSF 7.2/10`) | Roslyn semantic diagnostics, refactoring & build MCP for C#/.NET |

## License

Licensed under the [Apache License, Version 2.0](LICENSE).

<!-- maqam-suite:start -->
---

## Part of the Maqam Local-First Suite

> If **`rust-dev-mcp`** saved you time, tokens, or debugging hours, a **Star** helps other engineers discover it.

| Tool | What It Solves | Quickstart |
| :--- | :--- | :--- |
| [mizan](https://github.com/csa7mdm/mizan) | 94% fewer prefix tokens across 5 AI coding agents (Node 24 + SQLite FTS5 MCP) | `npx mizan-os` |
| [a2a-gateway](https://github.com/csa7mdm/a2a-gateway) | 973.6 RPS in 13.5 MB RAM Rust A2A v1.0 + MCP 2.0 edge gateway | `cargo install a2a-gateway` |
| [DotNetDevMCP](https://github.com/csa7mdm/DotNetDevMCP) | 32 Roslyn compiler-backed .NET 10 tools for AI coding agents | `dotnet tool install -g DotNetDevMCP` |
| [langextract-core](https://github.com/csa7mdm/langextract-core) | 153x faster zero-unsafe Rust source grounding (Arabic + CJK) | `pip install langextract-core` |
| [maqam-proof](https://github.com/csa7mdm/maqam-proof) | Offline zero-knowledge Proof-of-Creation (Rust + WASM + RFC 3161) | [maqam.dev](https://maqam.dev) |
| [maqam-pulse](https://github.com/csa7mdm/maqam-pulse) | 801 KB pure-Rust zero-crate Win11 calm monitor & WASAPI spectrum | [Releases](https://github.com/csa7mdm/maqam-pulse/releases) |
| [rust-dev-mcp](https://github.com/csa7mdm/rust-dev-mcp) *(this repo)* | 331.5 KB pure-Rust zero-dep MCP server for Rust codebases | `cargo install rust-dev-mcp` |

Built in Cairo by [Ahmed Mustafa](https://github.com/csa7mdm) · [maqam.dev](https://maqam.dev)
<!-- maqam-suite:end -->
