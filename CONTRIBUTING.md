# Contributing to `rust-dev-mcp`

Thank you for helping make Rust coding agents faster, safer, and lower-token.

## Engineering Invariants

1. **Zero Unsafe Code:** `#![forbid(unsafe_code)]` is non-negotiable across the crate.
2. **Zero External Dependencies (`std` only):** New runtime dependencies are rejected unless there is an overwhelming technical justification. This keeps builds instant, binaries `< 1 MB`, and transitive CVEs at zero.
3. **No `.unwrap()` or `.expect()` in Production Code:** `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]` is enforced in CI.
4. **Deterministic Token Efficiency:** Tool responses must stay compact, structured JSON with no redundant prose or raw compiler log dumps.

## Pull Request Workflow

1. Fork the repository and create a feature branch off `main`.
2. Run all verification gates locally before opening a PR:
   ```bash
   cargo fmt --all -- --check
   cargo clippy --all-targets -- -D warnings
   cargo test --all-targets
   cargo build --release
   ./target/release/rust-dev-mcp selftest
   ./target/release/rust-dev-mcp hygiene .
   ```
3. Open a pull request against `main` and ensure all 3-OS CI (`ubuntu-latest`, `windows-latest`, `macos-latest`) and CodeQL checks pass green.
