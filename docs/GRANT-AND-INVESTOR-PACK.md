# Grant & Enterprise Pack: `rust-dev-mcp`

## Executive Summary
`rust-dev-mcp` is critical developer-tooling infrastructure for safe AI-assisted Rust engineering. Built in pure `std`-only Rust with `#![forbid(unsafe_code)]` and `0` third-party dependencies, it closes the reliability and token-efficiency gap between `rustc` and autonomous coding agents.

## Technical Moat
- **Zero-Dependency Supply-Chain Security:** `0` external crates means `0` transitive CVEs, `< 350 KB` release binary (`331.5 KB` measured on Windows x64), and sub-5-second cold builds.
- **Compiler-Grounded Ownership Chains:** Distills `cargo check --message-format=json` into structured move/borrow graphs and zero-clone-first remediation plans rather than brittle regex scraping.
- **Lexer-Accurate Hygiene Gate:** Handles nested block comments, raw/byte/C strings, lifetimes vs char literals, and `#[cfg(test)]` scoping deterministically without false positives.
- **Day-0 OpenSSF Posture:** Top-level `permissions: read-all`, 40-char SHA-pinned GitHub Actions, 3-OS CI matrix (`ubuntu`, `windows`, `macos`), CodeQL Rust SAST, OpenSSF Scorecard, and Dependabot from initial release.

## Roadmap
- **`v0.1.0` (Current):** MCP stdio JSON-RPC 2.0 server (`newline` + `Content-Length`), CLI dual mode, `rust_borrow_diagnostics`, `rust_hygiene_gate`, `rust_crate_overview`, crates.io release.
- **`v0.2.0`:** Scoped single-item macro expander (`tokio`, `serde`, `axum`, `sqlx`) and zero-noise feature/target matrix checks (`--no-default-features`, `--all-features`, `wasm32`).
- **`v0.3.0`:** Binary and WASM bloat diff guard + fuzzing harness for JSON/lexer parsers + `bestpractices.dev` badge.

## Contact
- Maintainer: Ahmed Mustafa (Maqam)
- Email: `ahmed@maqam.dev`
- Homepage: `https://maqam.dev`
