//! Standards-compliant MCP stdio JSON-RPC 2.0 server (`rust-dev-mcp`).
//!
//! Supports both newline-delimited JSON-RPC (official MCP stdio transport) and `Content-Length`
//! framing, replying in the matching framing with bounded message sizes.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use crate::bloat_diff::{self, BloatDiffRequest};
use crate::diagnostics::{self, DiagnoseRequest};
use crate::feature_matrix::{self, FeatureMatrixRequest};
use crate::hygiene::{self, HygieneRequest};
use crate::json::{self, JsonValue};
use crate::macro_expand::{self, ExpandMacroRequest};
use crate::overview;

const SERVER_NAME: &str = "rust-dev-mcp";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");
const DEFAULT_PROTOCOL_VERSION: &str = "2024-11-05";
const MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Framing {
    Newline,
    ContentLength,
}

pub fn run_stdio() -> Result<(), String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    serve_io(&mut reader, &mut writer)
}

pub fn serve_io<R: BufRead, W: Write>(reader: &mut R, writer: &mut W) -> Result<(), String> {
    while let Some((payload, framing)) = read_frame(reader)? {
        if let Some(response) = handle_raw_message(&payload) {
            write_frame(writer, &response.to_compact_string(), framing)?;
        }
    }
    Ok(())
}

fn read_frame<R: BufRead>(reader: &mut R) -> Result<Option<(String, Framing)>, String> {
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader
            .read_line(&mut line)
            .map_err(|e| format!("stdin read error: {e}"))?;
        if n == 0 {
            return Ok(None);
        }
        if line.len() > MAX_MESSAGE_BYTES {
            return Err("incoming frame exceeds 4 MiB safety limit".to_string());
        }

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        // Check for LSP-style `Content-Length:` header framing
        if let Some(rest) = strip_prefix_ascii_ci(trimmed, "content-length:") {
            let content_len: usize = rest
                .trim()
                .parse()
                .map_err(|_| "invalid Content-Length header".to_string())?;
            if content_len > MAX_MESSAGE_BYTES {
                return Err("Content-Length exceeds 4 MiB safety limit".to_string());
            }

            // Consume remaining header lines until blank line
            loop {
                line.clear();
                let hn = reader
                    .read_line(&mut line)
                    .map_err(|e| format!("stdin header read error: {e}"))?;
                if hn == 0 {
                    return Ok(None);
                }
                if line.trim().is_empty() {
                    break;
                }
            }

            let mut buf = vec![0u8; content_len];
            reader
                .read_exact(&mut buf)
                .map_err(|e| format!("stdin body read error: {e}"))?;
            let body =
                String::from_utf8(buf).map_err(|_| "invalid UTF-8 in framed body".to_string())?;
            return Ok(Some((body, Framing::ContentLength)));
        }

        return Ok(Some((trimmed.to_string(), Framing::Newline)));
    }
}

fn write_frame<W: Write>(writer: &mut W, payload: &str, framing: Framing) -> Result<(), String> {
    match framing {
        Framing::Newline => writer
            .write_all(payload.as_bytes())
            .and_then(|_| writer.write_all(b"\n"))
            .and_then(|_| writer.flush())
            .map_err(|e| format!("stdout write error: {e}")),
        Framing::ContentLength => {
            let header = format!("Content-Length: {}\r\n\r\n", payload.len());
            writer
                .write_all(header.as_bytes())
                .and_then(|_| writer.write_all(payload.as_bytes()))
                .and_then(|_| writer.flush())
                .map_err(|e| format!("stdout write error: {e}"))
        }
    }
}

fn strip_prefix_ascii_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() < prefix.len() {
        return None;
    }
    let head = s.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        s.get(prefix.len()..)
    } else {
        None
    }
}

pub fn handle_raw_message(raw: &str) -> Option<JsonValue> {
    let req = match json::parse(raw) {
        Ok(val) => val,
        Err(err) => {
            return Some(jsonrpc_error(
                JsonValue::Null,
                -32700,
                &format!("Parse error: {err}"),
            ));
        }
    };

    if !matches!(req, JsonValue::Object(_)) {
        return Some(jsonrpc_error(
            JsonValue::Null,
            -32600,
            "Invalid Request: expected JSON object",
        ));
    }

    let id = req.get("id").cloned();
    let Some(method) = req.get("method").and_then(JsonValue::as_str) else {
        return Some(jsonrpc_error(
            id.unwrap_or(JsonValue::Null),
            -32600,
            "Invalid Request: missing method",
        ));
    };

    // JSON-RPC 2.0 notifications carry no `id` and must receive no response.
    if id.is_none() || method.starts_with("notifications/") {
        return None;
    }

    let req_id = id.unwrap_or(JsonValue::Null);
    let params = req.get("params");

    let response = match method {
        "initialize" => handle_initialize(req_id, params),
        "ping" => jsonrpc_ok(req_id, JsonValue::object(vec![])),
        "tools/list" => jsonrpc_ok(req_id, tool_definitions()),
        "tools/call" => handle_tool_call(req_id, params),
        _ => jsonrpc_error(req_id, -32601, &format!("Method not found: {method}")),
    };

    Some(response)
}

fn handle_initialize(id: JsonValue, params: Option<&JsonValue>) -> JsonValue {
    let client_version = params
        .and_then(|p| p.get("protocolVersion"))
        .and_then(JsonValue::as_str)
        .unwrap_or(DEFAULT_PROTOCOL_VERSION);

    let negotiated = match client_version {
        "2025-03-26" | "2024-11-05" => client_version,
        _ => DEFAULT_PROTOCOL_VERSION,
    };

    jsonrpc_ok(
        id,
        JsonValue::object(vec![
            ("protocolVersion", JsonValue::str_val(negotiated)),
            (
                "capabilities",
                JsonValue::object(vec![("tools", JsonValue::object(vec![]))]),
            ),
            (
                "serverInfo",
                JsonValue::object(vec![
                    ("name", JsonValue::str_val(SERVER_NAME)),
                    ("version", JsonValue::str_val(SERVER_VERSION)),
                ]),
            ),
        ]),
    )
}

pub fn tool_definitions() -> JsonValue {
    JsonValue::object(vec![(
        "tools",
        JsonValue::array(vec![
            JsonValue::object(vec![
                ("name", JsonValue::str_val("rust_borrow_diagnostics")),
                (
                    "description",
                    JsonValue::str_val(
                        "Run `cargo check --message-format=json` and return compact AI-agent JSON diagnostics with ownership move/borrow chains (E0382/E0502/E0597/Future is not Send) and actionable zero-clone fix-plans.",
                    ),
                ),
                (
                    "inputSchema",
                    JsonValue::object(vec![
                        ("type", JsonValue::str_val("object")),
                        (
                            "properties",
                            JsonValue::object(vec![
                                (
                                    "manifest_path",
                                    schema_prop("string", "Path to Cargo.toml or crate directory (default: current directory)."),
                                ),
                                (
                                    "package",
                                    schema_prop("string", "Optional workspace package name (`--package`)."),
                                ),
                                (
                                    "all_targets",
                                    schema_prop("boolean", "Check all targets including tests and benches (`--all-targets`)."),
                                ),
                                (
                                    "all_features",
                                    schema_prop("boolean", "Enable all Cargo features (`--all-features`)."),
                                ),
                                (
                                    "no_default_features",
                                    schema_prop("boolean", "Disable default Cargo features (`--no-default-features`)."),
                                ),
                                (
                                    "features",
                                    JsonValue::object(vec![
                                        ("type", JsonValue::str_val("array")),
                                        ("items", JsonValue::object(vec![("type", JsonValue::str_val("string"))])),
                                        ("description", JsonValue::str_val("Optional explicit Cargo feature list.")),
                                    ]),
                                ),
                                (
                                    "target",
                                    schema_prop("string", "Optional cross-compilation target triple (e.g. wasm32-unknown-unknown)."),
                                ),
                                (
                                    "include_warnings",
                                    schema_prop("boolean", "Include compiler warnings alongside errors (default: false)."),
                                ),
                                (
                                    "max_diagnostics",
                                    schema_prop("integer", "Maximum diagnostics returned (default: 50, max: 200)."),
                                ),
                            ]),
                        ),
                    ]),
                ),
            ]),
            JsonValue::object(vec![
                ("name", JsonValue::str_val("rust_hygiene_gate")),
                (
                    "description",
                    JsonValue::str_val(
                        "Lexer-accurate deterministic Rust hygiene scanner for `unsafe`, `.unwrap()`, `.expect()`, excessive `.clone()`, and panic macros (ignores comments, strings, and `#[cfg(test)]` by default).",
                    ),
                ),
                (
                    "inputSchema",
                    JsonValue::object(vec![
                        ("type", JsonValue::str_val("object")),
                        (
                            "properties",
                            JsonValue::object(vec![
                                (
                                    "path",
                                    schema_prop("string", "Crate directory or single .rs file to scan (default: current directory)."),
                                ),
                                (
                                    "include_tests",
                                    schema_prop("boolean", "Include `#[cfg(test)]` blocks in scan (default: false)."),
                                ),
                                (
                                    "max_clones",
                                    schema_prop("integer", "Allowed `.clone()` budget before gate fails (default: 10)."),
                                ),
                                (
                                    "strict",
                                    schema_prop("boolean", "Fail gate on `.unwrap()`/`.expect()` or clone budget overflow (default: true)."),
                                ),
                                (
                                    "max_findings",
                                    schema_prop("integer", "Maximum findings returned (default: 100, max: 500)."),
                                ),
                                (
                                    "exclude_dirs",
                                    JsonValue::object(vec![
                                        ("type", JsonValue::str_val("array")),
                                        ("items", JsonValue::object(vec![("type", JsonValue::str_val("string"))])),
                                        ("description", JsonValue::str_val("Optional custom directory names or relative paths to skip (e.g. `gen`, `vendor/proto`).")),
                                    ]),
                                ),
                            ]),
                        ),
                    ]),
                ),
            ]),
            JsonValue::object(vec![
                ("name", JsonValue::str_val("rust_crate_overview")),
                (
                    "description",
                    JsonValue::str_val(
                        "Zero-subprocess inspector for Cargo.toml metadata, feature flags, dependency counts, `#![forbid(unsafe_code)]` status, and Rust source LOC.",
                    ),
                ),
                (
                    "inputSchema",
                    JsonValue::object(vec![
                        ("type", JsonValue::str_val("object")),
                        (
                            "properties",
                            JsonValue::object(vec![(
                                "path",
                                schema_prop("string", "Crate directory or Cargo.toml path (default: current directory)."),
                            )]),
                        ),
                    ]),
                ),
            ]),
            JsonValue::object(vec![
                ("name", JsonValue::str_val("rust_expand_macro_scoped")),
                (
                    "description",
                    JsonValue::str_val(
                        "Expand a single Rust item via `cargo expand <item>` with boilerplate stripping (~80% token savings vs full crate expand) and safe static macro fallback if `cargo-expand` is not installed.",
                    ),
                ),
                (
                    "inputSchema",
                    JsonValue::object(vec![
                        ("type", JsonValue::str_val("object")),
                        ("required", JsonValue::array(vec![JsonValue::str_val("item")])),
                        (
                            "properties",
                            JsonValue::object(vec![
                                (
                                    "item",
                                    schema_prop("string", "Rust item path to expand (e.g. `my_mod::MyStruct` or `main`)."),
                                ),
                                (
                                    "manifest_path",
                                    schema_prop("string", "Path to Cargo.toml or crate directory (default: current directory)."),
                                ),
                                (
                                    "package",
                                    schema_prop("string", "Optional workspace package name (`--package`)."),
                                ),
                                (
                                    "lib",
                                    schema_prop("boolean", "Expand library target (`--lib`)."),
                                ),
                                (
                                    "bin",
                                    schema_prop("string", "Expand named binary target (`--bin`)."),
                                ),
                                (
                                    "all_features",
                                    schema_prop("boolean", "Enable all Cargo features (`--all-features`)."),
                                ),
                                (
                                    "no_default_features",
                                    schema_prop("boolean", "Disable default Cargo features (`--no-default-features`)."),
                                ),
                                (
                                    "features",
                                    JsonValue::object(vec![
                                        ("type", JsonValue::str_val("array")),
                                        ("items", JsonValue::object(vec![("type", JsonValue::str_val("string"))])),
                                        ("description", JsonValue::str_val("Optional explicit Cargo feature list.")),
                                    ]),
                                ),
                                (
                                    "max_lines",
                                    schema_prop("integer", "Maximum expanded lines returned (default: 120, range: 10-500)."),
                                ),
                                (
                                    "include_comments",
                                    schema_prop("boolean", "Keep generated comments/doc attrs (default: false)."),
                                ),
                            ]),
                        ),
                    ]),
                ),
            ]),
            JsonValue::object(vec![
                ("name", JsonValue::str_val("rust_feature_matrix")),
                (
                    "description",
                    JsonValue::str_val(
                        "Zero-noise Cargo feature and target matrix checker (`--no-default-features`, default, `--all-features`, individual/custom features, and cross targets like `wasm32-unknown-unknown`) with static `#[cfg(...)]` scan.",
                    ),
                ),
                (
                    "inputSchema",
                    JsonValue::object(vec![
                        ("type", JsonValue::str_val("object")),
                        (
                            "properties",
                            JsonValue::object(vec![
                                (
                                    "manifest_path",
                                    schema_prop("string", "Path to Cargo.toml or crate directory (default: current directory)."),
                                ),
                                (
                                    "package",
                                    schema_prop("string", "Optional workspace package name (`--package`)."),
                                ),
                                (
                                    "include_no_default",
                                    schema_prop("boolean", "Check `--no-default-features` cell (default: true)."),
                                ),
                                (
                                    "include_default",
                                    schema_prop("boolean", "Check default features cell (default: true)."),
                                ),
                                (
                                    "include_all_features",
                                    schema_prop("boolean", "Check `--all-features` cell when features exist (default: true)."),
                                ),
                                (
                                    "include_individual_features",
                                    schema_prop("boolean", "Check each declared feature individually with `--no-default-features` (default: false)."),
                                ),
                                (
                                    "extra_feature_sets",
                                    JsonValue::object(vec![
                                        ("type", JsonValue::str_val("array")),
                                        (
                                            "items",
                                            JsonValue::object(vec![
                                                ("type", JsonValue::str_val("array")),
                                                ("items", JsonValue::object(vec![("type", JsonValue::str_val("string"))])),
                                            ]),
                                        ),
                                        ("description", JsonValue::str_val("Optional custom feature combination arrays.")),
                                    ]),
                                ),
                                (
                                    "targets",
                                    JsonValue::object(vec![
                                        ("type", JsonValue::str_val("array")),
                                        ("items", JsonValue::object(vec![("type", JsonValue::str_val("string"))])),
                                        ("description", JsonValue::str_val("Optional target triples (e.g. `wasm32-unknown-unknown`).")),
                                    ]),
                                ),
                                (
                                    "max_errors_per_cell",
                                    schema_prop("integer", "Maximum errors kept per matrix cell (default: 5, max: 20)."),
                                ),
                            ]),
                        ),
                    ]),
                ),
            ]),
            JsonValue::object(vec![
                ("name", JsonValue::str_val("rust_bloat_diff")),
                (
                    "description",
                    JsonValue::str_val(
                        "Pure-Rust binary and WASM size regression guard with native WASM/PE section diffing, byte budget enforcement, and shrink hints.",
                    ),
                ),
                (
                    "inputSchema",
                    JsonValue::object(vec![
                        ("type", JsonValue::str_val("object")),
                        (
                            "required",
                            JsonValue::array(vec![JsonValue::str_val("current_path")]),
                        ),
                        (
                            "properties",
                            JsonValue::object(vec![
                                (
                                    "current_path",
                                    schema_prop("string", "Path to current release binary or `.wasm` artifact."),
                                ),
                                (
                                    "baseline_path",
                                    schema_prop("string", "Optional path to baseline binary or `.wasm` artifact for diffing."),
                                ),
                                (
                                    "baseline_bytes",
                                    schema_prop("integer", "Optional numeric baseline byte size when baseline file is not on disk."),
                                ),
                                (
                                    "max_bytes",
                                    schema_prop("integer", "Optional hard size ceiling in bytes (e.g. 1048576 for 1 MB)."),
                                ),
                                (
                                    "max_growth_bytes",
                                    schema_prop("integer", "Optional maximum allowed positive growth in bytes."),
                                ),
                                (
                                    "max_growth_pct",
                                    schema_prop("number", "Optional maximum allowed positive growth percentage (default: 5.0 when comparing baseline)."),
                                ),
                            ]),
                        ),
                    ]),
                ),
            ]),
        ]),
    )])
}

fn schema_prop(kind: &str, desc: &str) -> JsonValue {
    JsonValue::object(vec![
        ("type", JsonValue::str_val(kind)),
        ("description", JsonValue::str_val(desc)),
    ])
}

fn handle_tool_call(id: JsonValue, params: Option<&JsonValue>) -> JsonValue {
    let Some(p) = params else {
        return jsonrpc_error(id, -32602, "Invalid params: expected object");
    };
    let Some(name) = p.get("name").and_then(JsonValue::as_str) else {
        return jsonrpc_error(id, -32602, "Invalid params: missing tool name");
    };
    let args = p.get("arguments");

    let result = match name {
        "rust_borrow_diagnostics" => call_borrow_diagnostics(args),
        "rust_hygiene_gate" => call_hygiene_gate(args),
        "rust_crate_overview" => call_crate_overview(args),
        "rust_expand_macro_scoped" => call_expand_macro_scoped(args),
        "rust_feature_matrix" => call_feature_matrix(args),
        "rust_bloat_diff" => call_bloat_diff(args),
        _ => return jsonrpc_error(id, -32602, &format!("Unknown tool: {name}")),
    };

    match result {
        Ok(payload) => jsonrpc_ok(
            id,
            JsonValue::object(vec![
                (
                    "content",
                    JsonValue::array(vec![JsonValue::object(vec![
                        ("type", JsonValue::str_val("text")),
                        ("text", JsonValue::str_val(payload.to_compact_string())),
                    ])]),
                ),
                ("isError", JsonValue::Bool(false)),
            ]),
        ),
        Err(msg) => jsonrpc_ok(
            id,
            JsonValue::object(vec![
                (
                    "content",
                    JsonValue::array(vec![JsonValue::object(vec![
                        ("type", JsonValue::str_val("text")),
                        ("text", JsonValue::str_val(msg)),
                    ])]),
                ),
                ("isError", JsonValue::Bool(true)),
            ]),
        ),
    }
}

fn call_borrow_diagnostics(args: Option<&JsonValue>) -> Result<JsonValue, String> {
    let mut req = DiagnoseRequest::default();
    if let Some(a) = args {
        req.manifest_path = a
            .get("manifest_path")
            .and_then(JsonValue::as_str)
            .map(ToString::to_string);
        req.package = a
            .get("package")
            .and_then(JsonValue::as_str)
            .map(ToString::to_string);
        if let Some(v) = a.get("all_targets").and_then(JsonValue::as_bool) {
            req.all_targets = v;
        }
        if let Some(v) = a.get("all_features").and_then(JsonValue::as_bool) {
            req.all_features = v;
        }
        if let Some(v) = a.get("no_default_features").and_then(JsonValue::as_bool) {
            req.no_default_features = v;
        }
        if let Some(arr) = a.get("features").and_then(JsonValue::as_array) {
            for item in arr {
                if let Some(s) = item.as_str() {
                    req.features.push(s.to_string());
                }
            }
        }
        req.target = a
            .get("target")
            .and_then(JsonValue::as_str)
            .map(ToString::to_string);
        if let Some(v) = a.get("include_warnings").and_then(JsonValue::as_bool) {
            req.include_warnings = v;
        }
        if let Some(v) = a.get("max_diagnostics").and_then(JsonValue::as_u64) {
            req.max_diagnostics = v as usize;
        }
    }
    let report = diagnostics::run_cargo_diagnostics(&req)?;
    Ok(report.to_json())
}

fn call_hygiene_gate(args: Option<&JsonValue>) -> Result<JsonValue, String> {
    let mut req = HygieneRequest::default();
    if let Some(a) = args {
        if let Some(p) = a.get("path").and_then(JsonValue::as_str) {
            req.path = PathBuf::from(p);
        }
        if let Some(v) = a.get("include_tests").and_then(JsonValue::as_bool) {
            req.include_tests = v;
        }
        if let Some(v) = a.get("max_clones").and_then(JsonValue::as_u64) {
            req.max_clones = v as usize;
        }
        if let Some(v) = a.get("strict").and_then(JsonValue::as_bool) {
            req.strict = v;
        }
        if let Some(v) = a.get("max_findings").and_then(JsonValue::as_u64) {
            req.max_findings = v as usize;
        }
        if let Some(arr) = a.get("exclude_dirs").and_then(JsonValue::as_array) {
            for item in arr {
                if let Some(s) = item.as_str() {
                    req.exclude_dirs.push(s.to_string());
                }
            }
        }
    }
    let report = hygiene::run_hygiene_gate(&req)?;
    Ok(report.to_json())
}

fn call_crate_overview(args: Option<&JsonValue>) -> Result<JsonValue, String> {
    let path = args
        .and_then(|a| a.get("path"))
        .and_then(JsonValue::as_str)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let ov = overview::inspect_crate(&path)?;
    Ok(ov.to_json())
}

fn call_expand_macro_scoped(args: Option<&JsonValue>) -> Result<JsonValue, String> {
    let mut req = ExpandMacroRequest::default();
    if let Some(a) = args {
        if let Some(item) = a.get("item").and_then(JsonValue::as_str) {
            req.item = item.to_string();
        }
        req.manifest_path = a
            .get("manifest_path")
            .and_then(JsonValue::as_str)
            .map(ToString::to_string);
        req.package = a
            .get("package")
            .and_then(JsonValue::as_str)
            .map(ToString::to_string);
        if let Some(v) = a.get("lib").and_then(JsonValue::as_bool) {
            req.lib = v;
        }
        req.bin = a
            .get("bin")
            .and_then(JsonValue::as_str)
            .map(ToString::to_string);
        if let Some(v) = a.get("all_features").and_then(JsonValue::as_bool) {
            req.all_features = v;
        }
        if let Some(v) = a.get("no_default_features").and_then(JsonValue::as_bool) {
            req.no_default_features = v;
        }
        if let Some(arr) = a.get("features").and_then(JsonValue::as_array) {
            for item in arr {
                if let Some(s) = item.as_str() {
                    req.features.push(s.to_string());
                }
            }
        }
        if let Some(v) = a.get("max_lines").and_then(JsonValue::as_u64) {
            req.max_lines = v as usize;
        }
        if let Some(v) = a.get("include_comments").and_then(JsonValue::as_bool) {
            req.include_comments = v;
        }
    }
    let report = macro_expand::run_expand_macro_scoped(&req)?;
    Ok(report.to_json())
}

fn call_feature_matrix(args: Option<&JsonValue>) -> Result<JsonValue, String> {
    let mut req = FeatureMatrixRequest::default();
    if let Some(a) = args {
        req.manifest_path = a
            .get("manifest_path")
            .and_then(JsonValue::as_str)
            .map(ToString::to_string);
        req.package = a
            .get("package")
            .and_then(JsonValue::as_str)
            .map(ToString::to_string);
        if let Some(v) = a.get("include_no_default").and_then(JsonValue::as_bool) {
            req.include_no_default = v;
        }
        if let Some(v) = a.get("include_default").and_then(JsonValue::as_bool) {
            req.include_default = v;
        }
        if let Some(v) = a.get("include_all_features").and_then(JsonValue::as_bool) {
            req.include_all_features = v;
        }
        if let Some(v) = a
            .get("include_individual_features")
            .and_then(JsonValue::as_bool)
        {
            req.include_individual_features = v;
        }
        if let Some(sets) = a.get("extra_feature_sets").and_then(JsonValue::as_array) {
            for set in sets {
                if let Some(inner) = set.as_array() {
                    let parsed: Vec<String> = inner
                        .iter()
                        .filter_map(JsonValue::as_str)
                        .map(ToString::to_string)
                        .collect();
                    if !parsed.is_empty() {
                        req.extra_feature_sets.push(parsed);
                    }
                }
            }
        }
        if let Some(targets) = a.get("targets").and_then(JsonValue::as_array) {
            for t in targets {
                if let Some(s) = t.as_str() {
                    req.targets.push(s.to_string());
                }
            }
        }
        if let Some(v) = a.get("max_errors_per_cell").and_then(JsonValue::as_u64) {
            req.max_errors_per_cell = v as usize;
        }
    }
    let report = feature_matrix::run_feature_matrix(&req)?;
    Ok(report.to_json())
}

fn call_bloat_diff(args: Option<&JsonValue>) -> Result<JsonValue, String> {
    let mut req = BloatDiffRequest::default();
    if let Some(a) = args {
        if let Some(p) = a.get("current_path").and_then(JsonValue::as_str) {
            req.current_path = p.to_string();
        }
        req.baseline_path = a
            .get("baseline_path")
            .and_then(JsonValue::as_str)
            .map(ToString::to_string);
        req.baseline_bytes = a.get("baseline_bytes").and_then(JsonValue::as_u64);
        req.max_bytes = a.get("max_bytes").and_then(JsonValue::as_u64);
        req.max_growth_bytes = a.get("max_growth_bytes").and_then(JsonValue::as_i64);
        req.max_growth_pct = a.get("max_growth_pct").and_then(|v| match v {
            JsonValue::Float(f) => Some(*f),
            JsonValue::Int(i) => Some(*i as f64),
            _ => None,
        });
    }
    let report = bloat_diff::run_bloat_diff(&req)?;
    Ok(report.to_json())
}

fn jsonrpc_ok(id: JsonValue, result: JsonValue) -> JsonValue {
    JsonValue::object(vec![
        ("jsonrpc", JsonValue::str_val("2.0")),
        ("id", id),
        ("result", result),
    ])
}

fn jsonrpc_error(id: JsonValue, code: i64, message: &str) -> JsonValue {
    JsonValue::object(vec![
        ("jsonrpc", JsonValue::str_val("2.0")),
        ("id", id),
        (
            "error",
            JsonValue::object(vec![
                ("code", JsonValue::Int(code)),
                ("message", JsonValue::str_val(message)),
            ]),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn handles_initialize_and_tools_list_roundtrip() {
        let input = concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":3,"method":"ping"}"#,
            "\n"
        );
        let mut reader = Cursor::new(input.as_bytes());
        let mut output = Vec::new();
        serve_io(&mut reader, &mut output).expect("serve_io succeeds");

        let out_str = String::from_utf8(output).expect("valid utf8");
        let lines: Vec<&str> = out_str.lines().collect();
        assert_eq!(lines.len(), 3, "notifications must not emit responses");

        let init = json::parse(lines[0]).expect("init json");
        assert_eq!(
            init.get("result")
                .and_then(|r| r.get("protocolVersion"))
                .and_then(JsonValue::as_str),
            Some("2025-03-26")
        );

        let list = json::parse(lines[1]).expect("list json");
        let tools = list
            .get("result")
            .and_then(|r| r.get("tools"))
            .and_then(JsonValue::as_array)
            .expect("tools array");
        assert_eq!(tools.len(), 6);
    }

    #[test]
    fn supports_content_length_framing() {
        let body = r#"{"jsonrpc":"2.0","id":"abc","method":"ping"}"#;
        let framed = format!("Content-Length: {}\r\n\r\n{}", body.len(), body);
        let mut reader = Cursor::new(framed.as_bytes());
        let mut output = Vec::new();
        serve_io(&mut reader, &mut output).expect("framed serve");
        let out_str = String::from_utf8(output).expect("utf8");
        assert!(out_str.starts_with("Content-Length: "));
        assert!(out_str.contains(r#""id":"abc""#));
    }
}
