# Changelog

Notable changes in each release of rust-dev-mcp. Versions follow [Semantic Versioning](https://semver.org/).

No known vulnerabilities in rust-dev-mcp itself were fixed in the releases below.

## Unreleased

- Tests now cover valid Unicode escapes in JSON (#19).
- The docs explain MCP setup for VS Code and Zed (#20).

## [0.2.0] - 2026-12-09

### Added

- `rust_expand_macro_scoped` expands one macro item. Without `cargo-expand`, it falls back to a static scan of macro sites.
- `rust_feature_matrix` checks combinations of Cargo features and targets, and scans `#[cfg(...)]` predicates.
- `rust_bloat_diff` compares binary and WASM sizes, section by section, against limits you set.
- `rust_hygiene_gate` accepts `exclude_dirs`, to skip folders such as generated code.
- `rust_borrow_diagnostics` classifies three more ownership errors: `E0503`, `E0508` and `E0373`.
- Release files come with SHA-256 checksums and a signed build provenance attestation.

## [0.1.0] - 2026-12-08

First public release.

- `rust_borrow_diagnostics` turns `cargo check` output into compact JSON with ownership details and a fix plan.
- `rust_hygiene_gate` finds `unsafe`, `.unwrap()`, `.expect()`, panic macros and too many `.clone()` calls.
- `rust_crate_overview` summarizes `Cargo.toml` and the source tree.
- The tools work over MCP (stdio) and from the command line.

[0.2.0]: https://github.com/csa7mdm/rust-dev-mcp/releases/tag/v0.2.0
[0.1.0]: https://github.com/csa7mdm/rust-dev-mcp/releases/tag/v0.1.0
