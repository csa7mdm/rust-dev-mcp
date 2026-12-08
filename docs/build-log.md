# Build Log

## 2026-12-08: Sprint 1 (`v0.1.0` Foundation)
- **Repository Architecture:** Adopted Hub+Spoke under `Maqam DevMCP` (`csa7mdm/rust-dev-mcp` as standalone pure-Rust repo; `csa7mdm/DotNetDevMCP` untouched to preserve stars, NuGet `v0.4.1`, and OpenSSF `7.2/10`).
- **Zero-Crate Engineering Decision:** Implemented an RFC 8259 depth-bounded JSON parser/serializer, Rust lexical scanner, `Cargo.toml` overview parser, `cargo check --message-format=json` diagnostic distiller, and MCP stdio server (`newline` + `Content-Length` framing) using `std` only (`0` external crates, `#![forbid(unsafe_code)]`).
- **Measured Baseline (`rustc 1.100.1`, Windows x64):**
  - Release binary size: `339,456` bytes (`331.5 KB`).
  - Unit tests: `10/10` passing in `0.03s`.
  - Dogfood `rust-dev-mcp selftest`: `PASS` (`3` tools).
  - Dogfood `rust-dev-mcp hygiene .`: `PASS` (`0` unsafe, `0` unwrap/expect, `3` clones <= `10` budget).
- **Day-0 Supply-Chain Hardening:** Added 3-OS CI (`ubuntu-latest`, `windows-latest`, `macos-latest`), OpenSSF Scorecard, CodeQL (Rust), Dependabot, `LICENSE` (`Apache-2.0`), and link-rich `SECURITY.md` with `permissions: read-all` and 40-char SHA pins.


## 2026-12-08: Sprint 2 (`v0.2.0` Expansion + SLSA L3 Release)
- **New MCP + CLI Tools (6 total):**
  - `rust_expand_macro_scoped` (`expand`): Single-item `cargo expand <item>` with prelude/boilerplate stripping (~80% token reduction) and zero-subprocess static macro fallback when `cargo-expand` is absent.
  - `rust_feature_matrix` (`matrix`): Zero-noise feature & cross-target matrix (`--no-default-features`, default, `--all-features`, individual/custom sets, `wasm32-unknown-unknown`) plus static `#[cfg(...)]` scan (`83.2%` token savings on self).
  - `rust_bloat_diff` (`bloat`): Pure-Rust binary/WASM size regression guard with native zero-crate WASM & PE section breakdown and diff thresholds.
- **Closed Good First Issues:**
  - `#1`: Added zero-clone-first `E0503`, `E0508`, and `E0373` classifications and unit tests in `src/diagnostics.rs`.
  - `#2`: Added custom `exclude_dirs` (`--exclude-dir`, `--json`) to `rust_hygiene_gate` with unit + CLI + MCP integration tests.
- **Supply Chain & Measured Numbers (`rustc 1.100.1`, Windows x64):**
  - Release binary size: `419,840` bytes (`410.0 KB`, `< 1 MB` gate), `0` external crates, `#![forbid(unsafe_code)]`, `0` prod unwraps, `3` clones (`<= 10`).
  - Tests: `28/28` passing (`20` unit + `8` integration). `gitleaks`: `0` leaks. `cargo publish --dry-run`: `46.7 KiB` tarball PASS.
  - Added `.github/workflows/release.yml` (3-OS build + `SHA256SUMS.txt` + `actions/attest-build-provenance` SLSA Level 3, `permissions: read-all`, 40-char SHA pins).
