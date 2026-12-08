#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

use std::env;
use std::io::Cursor;
use std::path::PathBuf;
use std::process::ExitCode;

use rust_dev_mcp::bloat_diff::{self, BloatDiffRequest};
use rust_dev_mcp::diagnostics::{self, DiagnoseRequest};
use rust_dev_mcp::feature_matrix::{self, FeatureMatrixRequest};
use rust_dev_mcp::hygiene::{self, HygieneRequest};
use rust_dev_mcp::json::{self, JsonValue};
use rust_dev_mcp::macro_expand::{self, ExpandMacroRequest};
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
        Some("hygiene") => run_hygiene_cli(&args[1..]),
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
        Some("expand") => run_expand_cli(&args[1..]),
        Some("matrix") => run_matrix_cli(&args[1..]),
        Some("bloat") => run_bloat_cli(&args[1..]),
        Some("selftest") => run_selftest(),
        Some(other) => {
            eprintln!("unknown subcommand: {other}");
            print_help();
            ExitCode::FAILURE
        }
    }
}

fn run_hygiene_cli(rest: &[String]) -> ExitCode {
    let mut req = HygieneRequest::default();
    let mut i = 0usize;
    while i < rest.len() {
        match rest[i].as_str() {
            "--exclude-dir" => {
                if let Some(val) = rest.get(i + 1) {
                    req.exclude_dirs.push(val.to_string());
                    i += 2;
                } else {
                    eprintln!("rust-dev-mcp hygiene error: --exclude-dir requires a value");
                    return ExitCode::FAILURE;
                }
            }
            "--include-tests" => {
                req.include_tests = true;
                i += 1;
            }
            "--json" => {
                i += 1;
            }
            arg if arg.starts_with("--exclude-dir=") => {
                if let Some(val) = arg.strip_prefix("--exclude-dir=") {
                    req.exclude_dirs.push(val.to_string());
                }
                i += 1;
            }
            arg if !arg.starts_with('-') => {
                req.path = PathBuf::from(arg);
                i += 1;
            }
            other => {
                eprintln!("rust-dev-mcp hygiene error: unknown flag {other}");
                return ExitCode::FAILURE;
            }
        }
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

fn run_expand_cli(rest: &[String]) -> ExitCode {
    let mut req = ExpandMacroRequest::default();
    let mut i = 0usize;
    while i < rest.len() {
        match rest[i].as_str() {
            "--manifest-path" => {
                if let Some(val) = rest.get(i + 1) {
                    req.manifest_path = Some(val.to_string());
                    i += 2;
                } else {
                    eprintln!("rust-dev-mcp expand error: --manifest-path requires a value");
                    return ExitCode::FAILURE;
                }
            }
            "--max-lines" => {
                if let Some(val) = rest.get(i + 1).and_then(|s| s.parse::<usize>().ok()) {
                    req.max_lines = val;
                    i += 2;
                } else {
                    eprintln!("rust-dev-mcp expand error: --max-lines requires an integer");
                    return ExitCode::FAILURE;
                }
            }
            arg if !arg.starts_with('-') => {
                if req.item.is_empty() {
                    req.item = arg.to_string();
                } else if req.manifest_path.is_none() {
                    req.manifest_path = Some(arg.to_string());
                }
                i += 1;
            }
            other => {
                eprintln!("rust-dev-mcp expand error: unknown flag {other}");
                return ExitCode::FAILURE;
            }
        }
    }
    match macro_expand::run_expand_macro_scoped(&req) {
        Ok(report) => {
            println!("{}", report.to_json().to_compact_string());
            if report.status == "command_failed" {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(e) => {
            eprintln!("rust-dev-mcp expand error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run_matrix_cli(rest: &[String]) -> ExitCode {
    let mut req = FeatureMatrixRequest::default();
    let mut i = 0usize;
    while i < rest.len() {
        match rest[i].as_str() {
            "--target" => {
                if let Some(val) = rest.get(i + 1) {
                    req.targets.push(val.to_string());
                    i += 2;
                } else {
                    eprintln!("rust-dev-mcp matrix error: --target requires a value");
                    return ExitCode::FAILURE;
                }
            }
            "--individual" => {
                req.include_individual_features = true;
                i += 1;
            }
            arg if !arg.starts_with('-') => {
                req.manifest_path = Some(arg.to_string());
                i += 1;
            }
            other => {
                eprintln!("rust-dev-mcp matrix error: unknown flag {other}");
                return ExitCode::FAILURE;
            }
        }
    }
    match feature_matrix::run_feature_matrix(&req) {
        Ok(report) => {
            println!("{}", report.to_json().to_compact_string());
            if report.verdict == "FAIL" {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(e) => {
            eprintln!("rust-dev-mcp matrix error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run_bloat_cli(rest: &[String]) -> ExitCode {
    let mut req = BloatDiffRequest::default();
    let mut i = 0usize;
    while i < rest.len() {
        match rest[i].as_str() {
            "--baseline" => {
                if let Some(val) = rest.get(i + 1) {
                    req.baseline_path = Some(val.to_string());
                    i += 2;
                } else {
                    eprintln!("rust-dev-mcp bloat error: --baseline requires a path");
                    return ExitCode::FAILURE;
                }
            }
            "--baseline-bytes" => {
                if let Some(val) = rest.get(i + 1).and_then(|s| s.parse::<u64>().ok()) {
                    req.baseline_bytes = Some(val);
                    i += 2;
                } else {
                    eprintln!("rust-dev-mcp bloat error: --baseline-bytes requires an integer");
                    return ExitCode::FAILURE;
                }
            }
            "--max-bytes" => {
                if let Some(val) = rest.get(i + 1).and_then(|s| s.parse::<u64>().ok()) {
                    req.max_bytes = Some(val);
                    i += 2;
                } else {
                    eprintln!("rust-dev-mcp bloat error: --max-bytes requires an integer");
                    return ExitCode::FAILURE;
                }
            }
            "--max-growth-pct" => {
                if let Some(val) = rest.get(i + 1).and_then(|s| s.parse::<f64>().ok()) {
                    req.max_growth_pct = Some(val);
                    i += 2;
                } else {
                    eprintln!("rust-dev-mcp bloat error: --max-growth-pct requires a number");
                    return ExitCode::FAILURE;
                }
            }
            arg if !arg.starts_with('-') => {
                if req.current_path.is_empty() {
                    req.current_path = arg.to_string();
                } else if req.baseline_path.is_none() {
                    req.baseline_path = Some(arg.to_string());
                }
                i += 1;
            }
            other => {
                eprintln!("rust-dev-mcp bloat error: unknown flag {other}");
                return ExitCode::FAILURE;
            }
        }
    }
    match bloat_diff::run_bloat_diff(&req) {
        Ok(report) => {
            println!("{}", report.to_json().to_compact_string());
            if report.verdict == "FAIL" {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(e) => {
            eprintln!("rust-dev-mcp bloat error: {e}");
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
    if count != 6 {
        eprintln!("selftest expected 6 tools, got {count}");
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
           rust-dev-mcp                                    Run stdio MCP server (default)\n\
           rust-dev-mcp serve                              Run stdio MCP server\n\
           rust-dev-mcp diagnose [path]                    Run borrow/ownership JSON diagnostics\n\
           rust-dev-mcp hygiene [path] [--exclude-dir d]   Run anti-unsafe/unwrap/clone hygiene gate\n\
           rust-dev-mcp overview [path]                    Inspect Cargo.toml and crate layout\n\
           rust-dev-mcp expand <item> [path]               Scoped single-item macro expansion\n\
           rust-dev-mcp matrix [path] [--target triple]    Zero-noise feature & target matrix check\n\
           rust-dev-mcp bloat <bin> [--baseline old]       Binary/WASM size & section diff guard\n\
           rust-dev-mcp selftest                           Verify MCP JSON-RPC protocol round-trip\n\
           rust-dev-mcp --version                          Print version\n"
    );
}
