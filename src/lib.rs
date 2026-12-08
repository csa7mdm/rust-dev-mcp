#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

//! `rust-dev-mcp`: Zero-unsafe, zero-dependency Rust MCP server for AI coding agents.
//!
//! Provides deterministic, token-efficient tools over MCP stdio (JSON-RPC 2.0) and CLI:
//! - `rust_borrow_diagnostics`: Parses `cargo check --message-format=json` into compact
//!   ownership/borrow chains and actionable zero-clone fix-plans.
//! - `rust_hygiene_gate`: Lexer-accurate scanner for `unsafe`, `.unwrap()`, `.expect()`,
//!   excessive `.clone()`, and panic macros (with custom `exclude_dirs`).
//! - `rust_crate_overview`: Zero-subprocess `Cargo.toml` and crate layout summary.
//! - `rust_expand_macro_scoped`: Single-item macro expansion (`cargo expand <item>`) with
//!   boilerplate stripping and deterministic static fallback when `cargo-expand` is absent.
//! - `rust_feature_matrix`: Zero-noise feature and target matrix gate with static `#[cfg(...)]` scan.
//! - `rust_bloat_diff`: Pure-Rust binary/WASM size and section diff regression guard.

pub mod bloat_diff;
pub mod diagnostics;
pub mod feature_matrix;
pub mod hygiene;
pub mod json;
pub mod macro_expand;
pub mod mcp;
pub mod overview;
