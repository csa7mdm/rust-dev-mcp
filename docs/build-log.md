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
