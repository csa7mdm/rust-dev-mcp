# AGENTS.md

Repository instructions for AI coding agents working on `rust-dev-mcp`.

## Architecture Invariants

- Pure Rust (`std` only, `0` external crate dependencies) with `#![forbid(unsafe_code)]`.
- Production code must have zero `.unwrap()` and zero `.expect()` (`#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]`).
- Dual interface: MCP stdio JSON-RPC 2.0 server (newline + `Content-Length` framing) and CLI (`diagnose`, `hygiene`, `overview`, `selftest`).
- Keep `csa7mdm/DotNetDevMCP` completely separate; `rust-dev-mcp` is an independent pure-Rust spoke under the `Maqam DevMCP` umbrella.

## Verification Before Commit / PR

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo build --release
./target/release/rust-dev-mcp selftest
./target/release/rust-dev-mcp hygiene .
```

## Security & Day-0 CI Rules

- Every workflow under `.github/workflows/` MUST keep top-level `permissions: read-all` and 40-char SHA action pins.
- Never commit secrets, tokens, or `_scratch/` artifacts.
- Merge changes via green-CI pull requests into `main`.
