# rust-dev-mcp

[![CI (3-OS Rust)](https://github.com/csa7mdm/rust-dev-mcp/actions/workflows/ci.yml/badge.svg)](https://github.com/csa7mdm/rust-dev-mcp/actions/workflows/ci.yml)
[![Crates.io](https://img.shields.io/crates/v/rust-dev-mcp.svg)](https://crates.io/crates/rust-dev-mcp)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/csa7mdm/rust-dev-mcp/badge)](https://scorecard.dev/viewer/?uri=github.com/csa7mdm/rust-dev-mcp)

**Zero-unsafe, zero-dependency Pure-Rust MCP server (`331.5 KB` release binary, `0` external crates) that turns noisy `cargo check` dumps into compact AI-agent borrow-checker fix-plans and deterministic anti-`unsafe`/`.unwrap()`/`.clone()` hygiene gates.**

Honest engineering trade-off: `rust-dev-mcp` intentionally ships with `0` third-party crates (`std` only) and invokes your local `cargo` toolchain for compiler-accurate diagnostics rather than embedding a multi-hundred-megabyte `rustc` frontend. You get sub-second install, zero transitive CVEs, and exact compiler truth at the cost of requiring `cargo` on `PATH` for `rust_borrow_diagnostics`.

---

## Measured Numbers (v0.1.0, Windows 11 x64, `rustc 1.100.1`)

| Metric | Measured Result |
| --- | --- |
| Release binary size (`opt-level="z"`, LTO, stripped) | `339,456` bytes (`331.5 KB`) |
| External crate dependencies | `0` (`std` only) |
| Unsafe blocks (`#![forbid(unsafe_code)]`) | `0` |
| Production `.unwrap()` / `.expect()` calls | `0` (`deny(clippy::unwrap_used, clippy::expect_used)`) |
| MCP stdio framing | Newline JSON-RPC 2.0 + `Content-Length` auto-detect |
| Dogfood `rust-dev-mcp selftest` | `PASS` (3 tools verified in-process) |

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

---

## MCP Client Configuration

Add `rust-dev-mcp` to Claude Desktop, Cursor, Codex, Antigravity, or any MCP-compatible host:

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

## MCP Tools (v0.1.0)

### 1. `rust_borrow_diagnostics`
Runs `cargo check --message-format=json` with validated arguments and distills verbose compiler NDJSON into compact AI-agent JSON:
- Classifies ownership/borrow errors (`E0382`, `E0502`, `E0499`, `E0597`, `E0515`, `E0716`, `E0505`, `E0507`, `E0596`, `E0106`, `Future is not Send`).
- Extracts primary spans, `ownership_chain` move/borrow origin spans, and compiler machine-applicable suggestions.
- Attaches a deterministic zero-clone-first `fix_plan` plus `raw_bytes`, `compact_bytes`, and `token_savings_pct`.

### 2. `rust_hygiene_gate`
Lexer-accurate deterministic Rust source scanner (skips `//` comments, nested `/* ... */` comments, normal/raw/byte/C strings, and `#[cfg(test)]` blocks by default):
- Flags `unsafe` blocks/items and verifies `#![forbid(unsafe_code)]`.
- Flags `.unwrap()`, `.expect()`, `.unwrap_unchecked()`, excessive `.clone()` calls against a configurable budget, and `panic!`/`todo!`/`unimplemented!`/`dbg!`.
- Returns a deterministic `PASS` / `WARN` / `FAIL` gate verdict.

### 3. `rust_crate_overview`
Zero-subprocess `Cargo.toml` and source tree inspector returning package metadata, edition, MSRV, feature list, dependency counts, `#![forbid(unsafe_code)]` posture, and Rust LOC in under 150 tokens.

---

## CLI Dual Mode

Every MCP tool is also callable directly from your shell or CI pipeline:

```bash
rust-dev-mcp serve            # Run stdio MCP server (default)
rust-dev-mcp diagnose [path]  # Compact borrow/ownership JSON diagnostics
rust-dev-mcp hygiene [path]   # Anti-unsafe / unwrap / clone hygiene gate
rust-dev-mcp overview [path]  # Zero-subprocess Cargo.toml overview
rust-dev-mcp selftest         # Verify MCP JSON-RPC protocol round-trip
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
| [`rust-dev-mcp`](https://github.com/csa7mdm/rust-dev-mcp) | Pure Rust (`0` crates, `331.5 KB`) | Borrow-checker JSON fix-plans + anti-`unsafe`/`unwrap`/`clone` MCP |
| [`DotNetDevMCP`](https://github.com/csa7mdm/DotNetDevMCP) | .NET 10 / Roslyn (`OpenSSF 7.2/10`) | Roslyn semantic diagnostics, refactoring & build MCP for C#/.NET |

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
