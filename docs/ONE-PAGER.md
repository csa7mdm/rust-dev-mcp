# One-Pager: `rust-dev-mcp`

## Problem
AI coding agents burn massive context windows and retry loops fighting the Rust borrow checker (`E0382`, `E0502`, `E0597`, `Future is not Send`). Raw `cargo check` dumps verbose multi-line ASCII output, leading agents to hallucinate blind `.clone()`, `.unwrap()`, or `unsafe` workarounds that degrade production Rust codebases.

## Solution
`rust-dev-mcp` is an open-source (`Apache-2.0`), pure-Rust (`0` external crates, `#![forbid(unsafe_code)]`, `410.0 KB` static binary) Model Context Protocol (MCP) server that gives AI agents:
1. **`rust_borrow_diagnostics`:** Compact JSON diagnostics distilled from `cargo check --message-format=json`, separating primary spans, ownership move/borrow chains, compiler suggestions, and zero-clone-first fix plans (including `E0503`, `E0508`, `E0373`).
2. **`rust_hygiene_gate`:** Lexer-accurate deterministic gate flagging `unsafe`, `.unwrap()`, `.expect()`, panic macros, and excessive `.clone()` calls while ignoring comments, string literals, test modules, and custom `exclude_dirs`.
3. **`rust_crate_overview`:** Zero-subprocess `Cargo.toml` and crate security posture summary.
4. **`rust_expand_macro_scoped`:** Single-item macro expansion (`cargo expand <item>`) with boilerplate stripping and zero-subprocess static fallback.
5. **`rust_feature_matrix`:** Zero-noise feature and cross-target matrix gate (`--no-default-features`, `--all-features`, `wasm32`) with static `#[cfg(...)]` scan.
6. **`rust_bloat_diff`:** Pure-Rust binary and WASM size regression guard with native WASM/PE section diffing.

## Architecture & Ecosystem Fit
`rust-dev-mcp` operates as a standalone, zero-bloat Rust spoke under the **Maqam DevMCP** umbrella alongside [`DotNetDevMCP`](https://github.com/csa7mdm/DotNetDevMCP) (C#/.NET 10 Roslyn MCP). Keeping each language runtime in its own native repository preserves package-manager ergonomics (`crates.io` vs NuGet), sub-megabyte binaries, and clean OpenSSF supply-chain scoring.

## Bottom-Up PLG Path
1. **Free Individual Utility (`v0.1.0`):** `cargo install rust-dev-mcp` gives solo Rust developers and agent operators instant borrow-checker token savings and hygiene gating.
2. **Team Adoption (`v0.2.0`+):** Scoped macro expansion, cross-OS/WASM feature matrix checks, and binary/WASM bloat diff guards integrated into CI.
3. **Enterprise & AI Labs:** Hardened evaluation harnesses and private Rust RL training tasksets (maintained separately in private repositories to prevent benchmark contamination).
