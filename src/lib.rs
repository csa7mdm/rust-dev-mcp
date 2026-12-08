#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

//! `rust-dev-mcp`: Zero-unsafe, zero-dependency Rust MCP server for AI coding agents.
//!
//! Provides deterministic, token-efficient tools over MCP stdio (JSON-RPC 2.0) and CLI:
//! - `rust_borrow_diagnostics`: Parses `cargo check --message-format=json` into compact
//!   ownership/borrow chains and actionable fix-plans.
//! - `rust_hygiene_gate`: Lexer-accurate scanner for `unsafe`, `.unwrap()`, `.expect()`,
//!   excessive `.clone()`, and panic macros.
//! - `rust_crate_overview`: Zero-subprocess `Cargo.toml` and crate layout summary.

pub mod diagnostics;
pub mod hygiene;
pub mod json;
pub mod mcp;
pub mod overview;
