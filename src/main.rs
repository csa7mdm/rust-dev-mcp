#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

use std::env;
use std::io::Cursor;
use std::path::PathBuf;
use std::process::ExitCode;

use rust_dev_mcp::diagnostics::{self, DiagnoseRequest};
use rust_dev_mcp::hygiene::{self, HygieneRequest};
use rust_dev_mcp::json::{self, JsonValue};
use rust_dev_mcp::mcp;
use rust_dev_mcp::overview;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("serve") => match mcp::run_stdio() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("rust-dev-mcp error: {e}");
                ExitCode::FAILURE
            }
        },
        Some("--version") | Some("-V") | Some("version") => {
            println!("rust-dev-mcp {VERSION}");
            ExitCode::SUCCESS
        }
        Some("--help") | Some("-h") | Some("help") => {
            print_help();
            ExitCode::SUCCESS
        }
        Some("diagnose") => {
            let mut req = DiagnoseRequest::default();
            if let Some(p) = args.get(1) {
                req.manifest_path = Some(p.clone());
            }
            match diagnostics::run_cargo_diagnostics(&req) {
                Ok(report) => {
                    println!("{}", report.to_json().to_compact_string());
                    if report.error_count == 0 && report.exit_code == 0 {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::FAILURE
                    }
                }
                Err(e) => {
                    eprintln!("rust-dev-mcp diagnose error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("hygiene") => {
            let mut req = HygieneRequest::default();
            if let Some(p) = args.get(1) {
                req.path = PathBuf::from(p);
            }
            match hygiene::run_hygiene_gate(&req) {
                Ok(report) => {
                    println!("{}", report.to_json().to_compact_string());
                    if report.verdict == "FAIL" {
                        ExitCode::FAILURE
                    } else {
                        ExitCode::SUCCESS
                    }
                }
                Err(e) => {
                    eprintln!("rust-dev-mcp hygiene error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("overview") => {
            let path = args
                .get(1)
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            match overview::inspect_crate(&path) {
                Ok(ov) => {
                    println!("{}", ov.to_json().to_compact_string());
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("rust-dev-mcp overview error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("selftest") => run_selftest(),
        Some(other) => {
            eprintln!("unknown subcommand: {other}");
            print_help();
            ExitCode::FAILURE
        }
    }
}

fn run_selftest() -> ExitCode {
    let payload = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":3,"method":"ping"}"#,
        "\n"
    );
    let mut reader = Cursor::new(payload.as_bytes());
    let mut out = Vec::new();
    if let Err(e) = mcp::serve_io(&mut reader, &mut out) {
        eprintln!("selftest failed: {e}");
        return ExitCode::FAILURE;
    }
    let Ok(text) = String::from_utf8(out) else {
        eprintln!("selftest produced non-UTF-8 output");
        return ExitCode::FAILURE;
    };
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() != 3 {
        eprintln!("selftest expected 3 responses, got {}", lines.len());
        return ExitCode::FAILURE;
    }
    let Ok(list_resp) = json::parse(lines[1]) else {
        eprintln!("selftest invalid tools/list JSON");
        return ExitCode::FAILURE;
    };
    let count = list_resp
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(JsonValue::as_array)
        .map(<[JsonValue]>::len)
        .unwrap_or(0);
    if count != 3 {
        eprintln!("selftest expected 3 tools, got {count}");
        return ExitCode::FAILURE;
    }
    println!(
        "{}",
        JsonValue::object(vec![
            ("selftest", JsonValue::str_val("PASS")),
            ("version", JsonValue::str_val(VERSION)),
            ("tools", JsonValue::Int(count as i64)),
        ])
        .to_compact_string()
    );
    ExitCode::SUCCESS
}

fn print_help() {
    println!(
        "rust-dev-mcp {VERSION} - Zero-unsafe, zero-dependency Rust MCP server\n\
         \n\
         USAGE:\n\
           rust-dev-mcp                  Run stdio MCP server (default)\n\
           rust-dev-mcp serve            Run stdio MCP server\n\
           rust-dev-mcp diagnose [path]  Run borrow/ownership JSON diagnostics\n\
           rust-dev-mcp hygiene [path]   Run anti-unsafe/unwrap/clone hygiene gate\n\
           rust-dev-mcp overview [path]  Inspect Cargo.toml and crate layout\n\
           rust-dev-mcp selftest         Verify MCP JSON-RPC protocol round-trip\n\
           rust-dev-mcp --version        Print version\n"
    );
}
