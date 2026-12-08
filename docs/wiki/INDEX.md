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

## MCP Tool Contracts (v0.1.0)
1. `rust_borrow_diagnostics`: Distills `cargo check --message-format=json` into compact ownership/borrow fix plans.
2. `rust_hygiene_gate`: Lexer-accurate deterministic scan for `unsafe`, `.unwrap()`, `.expect()`, `.clone()`, and panic macros.
3. `rust_crate_overview`: Zero-subprocess `Cargo.toml` metadata and crate posture summary.
