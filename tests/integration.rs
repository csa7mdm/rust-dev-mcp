#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use rust_dev_mcp::hygiene::{self, HygieneRequest};
use rust_dev_mcp::json::{self, JsonValue};

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_rust-dev-mcp")
}

fn unique_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let dir = env::temp_dir().join(format!("rust_dev_mcp_{label}_{pid}_{nanos}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn cli_version_selftest_overview_and_hygiene_pass_on_self() {
    let ver = Command::new(bin_path())
        .arg("--version")
        .output()
        .expect("run --version");
    assert!(ver.status.success());
    let ver_str = String::from_utf8_lossy(&ver.stdout);
    assert!(ver_str.contains("rust-dev-mcp 0.1.0"));

    let st = Command::new(bin_path())
        .arg("selftest")
        .output()
        .expect("run selftest");
    assert!(st.status.success());
    let st_json = json::parse(String::from_utf8_lossy(&st.stdout).trim()).expect("selftest json");
    assert_eq!(
        st_json.get("selftest").and_then(JsonValue::as_str),
        Some("PASS")
    );
    assert_eq!(st_json.get("tools").and_then(JsonValue::as_i64), Some(3));

    let ov = Command::new(bin_path())
        .args(["overview", "."])
        .output()
        .expect("run overview");
    assert!(ov.status.success());
    let ov_json = json::parse(String::from_utf8_lossy(&ov.stdout).trim()).expect("overview json");
    assert_eq!(
        ov_json.get("package_name").and_then(JsonValue::as_str),
        Some("rust-dev-mcp")
    );
    assert_eq!(
        ov_json
            .get("dependencies_count")
            .and_then(JsonValue::as_i64),
        Some(0)
    );
    assert_eq!(
        ov_json
            .get("forbids_unsafe_code")
            .and_then(JsonValue::as_bool),
        Some(true)
    );

    let hyg = Command::new(bin_path())
        .args(["hygiene", "src"])
        .output()
        .expect("run hygiene");
    assert!(hyg.status.success());
    let hyg_json = json::parse(String::from_utf8_lossy(&hyg.stdout).trim()).expect("hygiene json");
    assert_eq!(
        hyg_json.get("verdict").and_then(JsonValue::as_str),
        Some("PASS")
    );
    assert_eq!(
        hyg_json.get("unsafe_count").and_then(JsonValue::as_i64),
        Some(0)
    );
    assert_eq!(
        hyg_json
            .get("unwrap_expect_count")
            .and_then(JsonValue::as_i64),
        Some(0)
    );
}

#[test]
fn cli_diagnose_captures_real_e0382_ownership_chain_and_savings() {
    let dir = unique_temp_dir("e0382");
    let src_dir = dir.join("src");
    fs::create_dir_all(&src_dir).expect("create src");

    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"e0382-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("write Cargo.toml");

    fs::write(
        src_dir.join("lib.rs"),
        "pub fn broken() -> usize {\n    let s = String::from(\"hello\");\n    let _moved = s;\n    s.len()\n}\n",
    )
    .expect("write lib.rs");

    let output = Command::new(bin_path())
        .args(["diagnose", &dir.display().to_string()])
        .output()
        .expect("run diagnose");

    let _ = fs::remove_dir_all(&dir);

    assert!(
        !output.status.success(),
        "broken fixture must exit non-zero"
    );
    let report =
        json::parse(String::from_utf8_lossy(&output.stdout).trim()).expect("valid diagnose json");
    assert_eq!(
        report.get("status").and_then(JsonValue::as_str),
        Some("errors")
    );
    assert!(
        report
            .get("borrow_error_count")
            .and_then(JsonValue::as_i64)
            .unwrap_or(0)
            >= 1
    );

    let raw_bytes = report
        .get("raw_bytes")
        .and_then(JsonValue::as_i64)
        .unwrap_or(0);
    let compact_bytes = report
        .get("compact_bytes")
        .and_then(JsonValue::as_i64)
        .unwrap_or(0);
    assert!(
        raw_bytes > compact_bytes,
        "expected compact_bytes ({compact_bytes}) < raw_bytes ({raw_bytes})"
    );

    let diags = report
        .get("diagnostics")
        .and_then(JsonValue::as_array)
        .expect("diagnostics array");
    let first = &diags[0];
    assert_eq!(first.get("code").and_then(JsonValue::as_str), Some("E0382"));
    assert_eq!(
        first.get("category").and_then(JsonValue::as_str),
        Some("move_after_use")
    );
    assert!(!first
        .get("ownership_chain")
        .and_then(JsonValue::as_array)
        .expect("ownership_chain")
        .is_empty());
    assert!(first
        .get("fix_plan")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .contains("&T"));
}

#[test]
fn mcp_stdio_subprocess_handles_newline_and_errors() {
    let mut child = Command::new(bin_path())
        .arg("serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn rust-dev-mcp serve");

    let payload = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"rust_crate_overview","arguments":{"path":"."}}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"rust_hygiene_gate","arguments":{"path":"src"}}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":5,"method":"nonexistent/method"}"#,
        "\n",
        "not-valid-json\n",
        "123\n"
    );

    {
        let stdin = child.stdin.as_mut().expect("child stdin");
        stdin.write_all(payload.as_bytes()).expect("write stdin");
    }

    let output = child.wait_with_output().expect("wait child");
    assert!(output.status.success());

    let stdout = String::from_utf8(output.stdout).expect("utf8 stdout");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        7,
        "expected 7 responses (notification suppressed): {lines:?}"
    );

    // 1: initialize
    let r1 = json::parse(lines[0]).expect("r1");
    assert_eq!(
        r1.get("result")
            .and_then(|r| r.get("serverInfo"))
            .and_then(|s| s.get("name"))
            .and_then(JsonValue::as_str),
        Some("rust-dev-mcp")
    );

    // 2: tools/list
    let r2 = json::parse(lines[1]).expect("r2");
    assert_eq!(
        r2.get("result")
            .and_then(|r| r.get("tools"))
            .and_then(JsonValue::as_array)
            .map(<[JsonValue]>::len),
        Some(3)
    );

    // 3: rust_crate_overview
    let r3 = json::parse(lines[2]).expect("r3");
    assert_eq!(
        r3.get("result")
            .and_then(|r| r.get("isError"))
            .and_then(JsonValue::as_bool),
        Some(false)
    );
    let r3_text = r3
        .get("result")
        .and_then(|r| r.get("content"))
        .and_then(JsonValue::as_array)
        .and_then(|arr| arr.first())
        .and_then(|item| item.get("text"))
        .and_then(JsonValue::as_str)
        .expect("r3 text");
    let ov = json::parse(r3_text).expect("r3 inner json");
    assert_eq!(
        ov.get("package_name").and_then(JsonValue::as_str),
        Some("rust-dev-mcp")
    );

    // 4: rust_hygiene_gate
    let r4 = json::parse(lines[3]).expect("r4");
    assert_eq!(
        r4.get("result")
            .and_then(|r| r.get("isError"))
            .and_then(JsonValue::as_bool),
        Some(false)
    );

    // 5: unknown method -> -32601
    let r5 = json::parse(lines[4]).expect("r5");
    assert_eq!(
        r5.get("error")
            .and_then(|e| e.get("code"))
            .and_then(JsonValue::as_i64),
        Some(-32601)
    );

    // 6: invalid JSON -> -32700
    let r6 = json::parse(lines[5]).expect("r6");
    assert_eq!(
        r6.get("error")
            .and_then(|e| e.get("code"))
            .and_then(JsonValue::as_i64),
        Some(-32700)
    );

    // 7: non-object JSON-RPC -> -32600
    let r7 = json::parse(lines[6]).expect("r7");
    assert_eq!(
        r7.get("error")
            .and_then(|e| e.get("code"))
            .and_then(JsonValue::as_i64),
        Some(-32600)
    );
}

#[test]
fn mcp_stdio_subprocess_handles_content_length_framing() {
    let mut child = Command::new(bin_path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn default stdio serve");

    let body = r#"{"jsonrpc":"2.0","id":"cl-1","method":"ping"}"#;
    let frame = format!("Content-Length: {}\r\n\r\n{}", body.len(), body);

    {
        let stdin = child.stdin.as_mut().expect("stdin");
        stdin.write_all(frame.as_bytes()).expect("write frame");
    }

    let output = child.wait_with_output().expect("wait child");
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("utf8");
    assert!(stdout.starts_with("Content-Length: "));
    assert!(stdout.contains(r#""id":"cl-1""#));
}

#[test]
fn hygiene_edge_cases_raw_strings_nested_comments_clone_budget_and_unsafe_extern() {
    let dir = unique_temp_dir("hygiene_edge");
    let rs_file = dir.join("edge.rs");
    let src = r###"
/* outer /* nested unsafe extern "C" { fn f(); } x.unwrap(); */ still comment */
pub fn ok_strings() -> &'static str {
    let _a = r##"unsafe { y.expect("nope"); }"##;
    let _b = b'"';
    "clean"
}

pub fn over_clone(s: &String) -> (String, String, String) {
    (s.clone(), s.clone(), s.clone())
}

unsafe extern "C" {
    fn hidden();
}

#[test]
fn standalone_test_ignored_when_include_tests_false() {
    let v: Option<i32> = Some(7);
    assert_eq!(v.unwrap(), 7);
}
"###;
    fs::write(&rs_file, src).expect("write edge.rs");

    let report = hygiene::run_hygiene_gate(&HygieneRequest {
        path: rs_file.clone(),
        include_tests: false,
        max_clones: 2,
        strict: true,
        max_findings: 50,
    })
    .expect("run hygiene");

    let _ = fs::remove_dir_all(&dir);

    assert_eq!(report.verdict, "FAIL");
    assert_eq!(report.unsafe_count, 1);
    assert_eq!(report.clone_count, 3);
    assert_eq!(
        report.unwrap_expect_count, 0,
        "standalone #[test] unwrap must be skipped when include_tests=false"
    );
}

#[test]
fn json_parser_edge_cases_unicode_numbers_and_errors() {
    let val = json::parse(r#"{"neg":-0,"sci":1.25e-2,"u":"\u0041\uD83D\uDE00"}"#)
        .expect("parse edge json");
    assert_eq!(val.get("neg").and_then(JsonValue::as_i64), Some(0));
    assert_eq!(val.get("u").and_then(JsonValue::as_str), Some("A😀"));

    // Rejects leading zero, unpaired surrogate, unescaped newline, deep nesting
    assert!(json::parse("01").is_err());
    assert!(json::parse(r#""\uD800abc""#).is_err());
    assert!(json::parse("\"\n\"").is_err());
    let deep = "{\"a\":".repeat(70) + "1" + &"}".repeat(70);
    assert!(json::parse(&deep).is_err());
}
