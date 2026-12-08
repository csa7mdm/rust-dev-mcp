# `rust-dev-mcp` Wiki Index

## Core Documentation
- [README](../README.md): Quickstart, measured metrics, MCP client config, and CLI reference.
- [Executive One-Pager](ONE-PAGER.md): Problem statement, solution overview, and PLG path.
- [Grant & Enterprise Pack](GRANT-AND-INVESTOR-PACK.md): Security posture, technical moat, and roadmap.
- [Build Log](build-log.md): Chronological engineering decisions and measured milestones.

## Governance & Security
- [Security Policy](../SECURITY.md): Reporting channels, response SLA, and hardening guarantees.
- [Contributing Guide](../CONTRIBUTING.md): Invariants, local verification commands, and PR-first workflow.
- [Agent Instructions](../AGENTS.md): Repository conventions for AI coding agents.

## MCP Tool Contracts (v0.2.0)
1. `rust_borrow_diagnostics`: Distills `cargo check --message-format=json` into compact ownership/borrow fix plans (including `E0503`, `E0508`, `E0373`).
2. `rust_hygiene_gate`: Lexer-accurate deterministic scan for `unsafe`, `.unwrap()`, `.expect()`, `.clone()`, and panic macros (with custom `exclude_dirs`).
3. `rust_crate_overview`: Zero-subprocess `Cargo.toml` metadata and crate posture summary.
4. `rust_expand_macro_scoped`: Scoped single-item macro expansion with boilerplate stripping and safe static fallback.
5. `rust_feature_matrix`: Zero-noise Cargo feature and target matrix gate with static `#[cfg(...)]` scan.
6. `rust_bloat_diff`: Pure-Rust binary and WASM size regression guard with native WASM/PE section diffing.
