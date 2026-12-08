//! Structured Borrow-Checker & Ownership JSON Diagnostics (`rust_borrow_diagnostics`).
//!
//! Runs `cargo check --message-format=json` and distills raw compiler NDJSON into a compact,
//! AI-agent-native diagnostic payload with ownership move/borrow chains and deterministic fix-plans.

use std::path::Path;
use std::process::Command;

use crate::json::{self, JsonValue};

#[derive(Debug, Clone)]
pub struct DiagnoseRequest {
    pub manifest_path: Option<String>,
    pub package: Option<String>,
    pub all_targets: bool,
    pub all_features: bool,
    pub no_default_features: bool,
    pub features: Vec<String>,
    pub target: Option<String>,
    pub include_warnings: bool,
    pub max_diagnostics: usize,
}

impl Default for DiagnoseRequest {
    fn default() -> Self {
        Self {
            manifest_path: None,
            package: None,
            all_targets: false,
            all_features: false,
            no_default_features: false,
            features: Vec::new(),
            target: None,
            include_warnings: false,
            max_diagnostics: 50,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpanRef {
    pub file: String,
    pub line: u64,
    pub col: u64,
    pub end_line: u64,
    pub end_col: u64,
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionRef {
    pub file: String,
    pub line: u64,
    pub replacement: String,
    pub applicability: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactDiagnostic {
    pub code: Option<String>,
    pub level: String,
    pub category: String,
    pub is_borrow_or_ownership: bool,
    pub message: String,
    pub primary: Option<SpanRef>,
    pub ownership_chain: Vec<SpanRef>,
    pub suggestions: Vec<SuggestionRef>,
    pub fix_plan: String,
}

#[derive(Debug, Clone)]
pub struct DiagnoseReport {
    pub status: String,
    pub exit_code: i32,
    pub error_count: usize,
    pub warning_count: usize,
    pub borrow_error_count: usize,
    pub truncated: bool,
    pub raw_bytes: usize,
    pub compact_bytes: usize,
    pub token_savings_pct: f64,
    pub diagnostics: Vec<CompactDiagnostic>,
    pub stderr_tail: Option<String>,
}

impl DiagnoseReport {
    pub fn to_json(&self) -> JsonValue {
        let diag_values: Vec<JsonValue> = self.diagnostics.iter().map(diagnostic_to_json).collect();

        let mut base = JsonValue::object(vec![
            ("status", JsonValue::str_val(&self.status)),
            ("exit_code", JsonValue::Int(i64::from(self.exit_code))),
            ("error_count", JsonValue::Int(self.error_count as i64)),
            ("warning_count", JsonValue::Int(self.warning_count as i64)),
            (
                "borrow_error_count",
                JsonValue::Int(self.borrow_error_count as i64),
            ),
            ("truncated", JsonValue::Bool(self.truncated)),
            ("raw_bytes", JsonValue::Int(self.raw_bytes as i64)),
            ("compact_bytes", JsonValue::Int(self.compact_bytes as i64)),
            (
                "token_savings_pct",
                JsonValue::Float((self.token_savings_pct * 10.0).round() / 10.0),
            ),
            ("diagnostics", JsonValue::array(diag_values)),
        ]);

        if let Some(tail) = &self.stderr_tail {
            if let JsonValue::Object(ref mut entries) = base {
                entries.push(("stderr_tail".to_string(), JsonValue::str_val(tail)));
            }
        }
        base
    }
}

fn span_to_json(s: &SpanRef) -> JsonValue {
    let mut entries = vec![
        ("file".to_string(), JsonValue::str_val(&s.file)),
        ("line".to_string(), JsonValue::Int(s.line as i64)),
        ("col".to_string(), JsonValue::Int(s.col as i64)),
        ("end_line".to_string(), JsonValue::Int(s.end_line as i64)),
        ("end_col".to_string(), JsonValue::Int(s.end_col as i64)),
    ];
    if let Some(label) = &s.label {
        entries.push(("label".to_string(), JsonValue::str_val(label)));
    }
    JsonValue::Object(entries)
}

fn diagnostic_to_json(d: &CompactDiagnostic) -> JsonValue {
    let suggestions: Vec<JsonValue> = d
        .suggestions
        .iter()
        .map(|s| {
            JsonValue::object(vec![
                ("file", JsonValue::str_val(&s.file)),
                ("line", JsonValue::Int(s.line as i64)),
                ("replacement", JsonValue::str_val(&s.replacement)),
                ("applicability", JsonValue::str_val(&s.applicability)),
            ])
        })
        .collect();

    JsonValue::object(vec![
        (
            "code",
            d.code
                .as_deref()
                .map(JsonValue::str_val)
                .unwrap_or(JsonValue::Null),
        ),
        ("level", JsonValue::str_val(&d.level)),
        ("category", JsonValue::str_val(&d.category)),
        (
            "is_borrow_or_ownership",
            JsonValue::Bool(d.is_borrow_or_ownership),
        ),
        ("message", JsonValue::str_val(&d.message)),
        (
            "primary",
            d.primary
                .as_ref()
                .map(span_to_json)
                .unwrap_or(JsonValue::Null),
        ),
        (
            "ownership_chain",
            JsonValue::array(d.ownership_chain.iter().map(span_to_json).collect()),
        ),
        ("suggestions", JsonValue::array(suggestions)),
        ("fix_plan", JsonValue::str_val(&d.fix_plan)),
    ])
}

fn validate_safe_arg(label: &str, value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Err(format!("{label} must not be empty"));
    }
    if value.starts_with('-') {
        return Err(format!("{label} must not start with '-'"));
    }
    if value.bytes().any(|b| b == 0 || b == b'\n' || b == b'\r') {
        return Err(format!("{label} contains invalid control characters"));
    }
    Ok(())
}

pub fn run_cargo_diagnostics(req: &DiagnoseRequest) -> Result<DiagnoseReport, String> {
    let mut cmd = Command::new("cargo");
    cmd.arg("check").arg("--message-format=json");

    if let Some(raw_path) = &req.manifest_path {
        if raw_path.bytes().any(|b| b == 0 || b == b'\n' || b == b'\r') {
            return Err("manifest_path contains invalid control characters".to_string());
        }
        let p = Path::new(raw_path);
        let manifest = if p.is_dir() {
            p.join("Cargo.toml")
        } else {
            p.to_path_buf()
        };
        if !manifest.is_file() {
            return Err(format!(
                "manifest_path does not exist: {}",
                manifest.display()
            ));
        }
        cmd.arg("--manifest-path").arg(manifest);
    }

    if let Some(pkg) = &req.package {
        validate_safe_arg("package", pkg)?;
        cmd.arg("--package").arg(pkg);
    }

    if req.all_targets {
        cmd.arg("--all-targets");
    }

    if req.all_features && req.no_default_features {
        return Err("cannot combine all_features and no_default_features".to_string());
    }
    if req.all_features {
        cmd.arg("--all-features");
    }
    if req.no_default_features {
        cmd.arg("--no-default-features");
    }
    if !req.features.is_empty() {
        for feat in &req.features {
            validate_safe_arg("feature", feat)?;
        }
        cmd.arg("--features").arg(req.features.join(","));
    }
    if let Some(target) = &req.target {
        validate_safe_arg("target", target)?;
        cmd.arg("--target").arg(target);
    }

    let output = cmd
        .output()
        .map_err(|e| format!("failed to execute cargo check: {e}"))?;

    let exit_code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    let mut report = parse_cargo_json_output(
        &stdout,
        req.include_warnings,
        req.max_diagnostics.clamp(1, 200),
    );
    report.exit_code = exit_code;

    if exit_code != 0 && report.error_count == 0 {
        report.status = "command_failed".to_string();
        let tail: Vec<&str> = stderr
            .lines()
            .rev()
            .take(8)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if !tail.is_empty() {
            report.stderr_tail = Some(tail.join("\n"));
        }
    }

    Ok(report)
}

pub fn parse_cargo_json_output(
    raw_ndjson: &str,
    include_warnings: bool,
    max_diagnostics: usize,
) -> DiagnoseReport {
    let raw_bytes = raw_ndjson.len();
    let mut diagnostics = Vec::new();
    let mut error_count = 0usize;
    let mut warning_count = 0usize;
    let mut borrow_error_count = 0usize;
    let mut truncated = false;

    for line in raw_ndjson.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.starts_with('{') {
            continue;
        }
        let Ok(obj) = json::parse(trimmed) else {
            continue;
        };
        if obj.get("reason").and_then(JsonValue::as_str) != Some("compiler-message") {
            continue;
        }
        let Some(msg_obj) = obj.get("message") else {
            continue;
        };
        let level = msg_obj
            .get("level")
            .and_then(JsonValue::as_str)
            .unwrap_or("note");

        if level == "error" {
            error_count += 1;
        } else if level == "warning" {
            warning_count += 1;
            if !include_warnings {
                continue;
            }
        } else {
            continue;
        }

        let message = msg_obj
            .get("message")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();

        // Skip cargo's trailing summary error ("aborting due to N previous errors")
        if message.starts_with("aborting due to ")
            || message.starts_with("could not compile ")
            || message.contains("warnings emitted")
        {
            if level == "error" && error_count > 0 {
                error_count -= 1;
            } else if level == "warning" && warning_count > 0 {
                warning_count -= 1;
            }
            continue;
        }

        let code = msg_obj
            .get("code")
            .and_then(|c| c.get("code"))
            .and_then(JsonValue::as_str)
            .map(ToString::to_string);

        let (category, is_borrow, fix_plan) = classify_diagnostic(code.as_deref(), &message);
        if level == "error" && is_borrow {
            borrow_error_count += 1;
        }

        let (primary, ownership_chain, mut suggestions) = extract_spans(msg_obj);
        collect_child_suggestions(msg_obj, &mut suggestions);

        if diagnostics.len() < max_diagnostics {
            diagnostics.push(CompactDiagnostic {
                code,
                level: level.to_string(),
                category: category.to_string(),
                is_borrow_or_ownership: is_borrow,
                message,
                primary,
                ownership_chain,
                suggestions,
                fix_plan,
            });
        } else {
            truncated = true;
        }
    }

    let status = if error_count == 0 {
        "ok".to_string()
    } else {
        "errors".to_string()
    };

    let mut report = DiagnoseReport {
        status,
        exit_code: if error_count == 0 { 0 } else { 101 },
        error_count,
        warning_count,
        borrow_error_count,
        truncated,
        raw_bytes,
        compact_bytes: 0,
        token_savings_pct: 0.0,
        diagnostics,
        stderr_tail: None,
    };

    let serialized = report.to_json().to_compact_string();
    report.compact_bytes = serialized.len();
    if raw_bytes > 0 && raw_bytes > report.compact_bytes {
        report.token_savings_pct =
            ((raw_bytes - report.compact_bytes) as f64 / raw_bytes as f64) * 100.0;
    }

    report
}

fn extract_spans(msg_obj: &JsonValue) -> (Option<SpanRef>, Vec<SpanRef>, Vec<SuggestionRef>) {
    let mut primary = None;
    let mut chain = Vec::new();
    let mut suggestions = Vec::new();

    if let Some(spans) = msg_obj.get("spans").and_then(JsonValue::as_array) {
        for span in spans {
            let file = span
                .get("file_name")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string();
            let line = span
                .get("line_start")
                .and_then(JsonValue::as_u64)
                .unwrap_or(0);
            let col = span
                .get("column_start")
                .and_then(JsonValue::as_u64)
                .unwrap_or(0);
            let end_line = span
                .get("line_end")
                .and_then(JsonValue::as_u64)
                .unwrap_or(line);
            let end_col = span
                .get("column_end")
                .and_then(JsonValue::as_u64)
                .unwrap_or(col);
            let label = span
                .get("label")
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            let is_primary = span
                .get("is_primary")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);

            if let Some(rep) = span
                .get("suggested_replacement")
                .and_then(JsonValue::as_str)
            {
                let app = span
                    .get("suggestion_applicability")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("Unspecified")
                    .to_string();
                suggestions.push(SuggestionRef {
                    file: file.clone(),
                    line,
                    replacement: rep.to_string(),
                    applicability: app,
                });
            }

            let sref = SpanRef {
                file,
                line,
                col,
                end_line,
                end_col,
                label,
            };

            if is_primary && primary.is_none() {
                primary = Some(sref);
            } else if chain.len() < 6 {
                chain.push(sref);
            }
        }
    }

    (primary, chain, suggestions)
}

fn collect_child_suggestions(msg_obj: &JsonValue, out: &mut Vec<SuggestionRef>) {
    let Some(children) = msg_obj.get("children").and_then(JsonValue::as_array) else {
        return;
    };
    for child in children {
        let Some(spans) = child.get("spans").and_then(JsonValue::as_array) else {
            continue;
        };
        for span in spans {
            if let Some(rep) = span
                .get("suggested_replacement")
                .and_then(JsonValue::as_str)
            {
                if out.len() >= 6 {
                    return;
                }
                let file = span
                    .get("file_name")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .to_string();
                let line = span
                    .get("line_start")
                    .and_then(JsonValue::as_u64)
                    .unwrap_or(0);
                let app = span
                    .get("suggestion_applicability")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("Unspecified")
                    .to_string();
                out.push(SuggestionRef {
                    file,
                    line,
                    replacement: rep.to_string(),
                    applicability: app,
                });
            }
        }
    }
}

pub fn classify_diagnostic(code: Option<&str>, message: &str) -> (&'static str, bool, String) {
    let lower = message.to_ascii_lowercase();

    if lower.contains("future cannot be sent between threads safely")
        || (lower.contains("cannot be sent between threads safely") && lower.contains("send"))
    {
        return (
            "async_not_send",
            true,
            "Drop non-Send values (MutexGuard, Rc, RefCell) in an inner scope before `.await`, or switch to `Arc` / `tokio::sync::Mutex`.".to_string(),
        );
    }

    match code {
        Some("E0382") => (
            "move_after_use",
            true,
            "Prefer borrowing `&T` or `&mut T` at the first use site, or return ownership from the callee; avoid blind `.clone()` unless shared ownership (`Arc<T>`/`Cow<T>`) is required.".to_string(),
        ),
        Some("E0502") | Some("E0499") => (
            "borrow_conflict",
            true,
            "Narrow the immutable/mutable borrow scope with a block `{ ... }`, copy small `Copy` fields before mutating, or split struct borrows across disjoint fields.".to_string(),
        ),
        Some("E0597") | Some("E0515") | Some("E0716") => (
            "lifetime_dangling",
            true,
            "Bind temporary values to a `let` in an outer scope, or return an owned type (`String`, `Vec<T>`, `Cow<'static, str>`) instead of a reference to a local.".to_string(),
        ),
        Some("E0106") | Some("E0621") | Some("E0495") => (
            "lifetime_annotation",
            true,
            "Tie the output reference lifetime explicitly to the input parameter lifetime (`fn f<'a>(x: &'a T) -> &'a U`) or return an owned value.".to_string(),
        ),
        Some("E0505") | Some("E0506") | Some("E0507") => (
            "move_while_borrowed",
            true,
            "Finish using the active borrow before moving, or use `std::mem::take` / `Option::take` / borrow `&field` instead of moving out of a borrowed container.".to_string(),
        ),
        Some("E0503") => (
            "use_while_borrowed",
            true,
            "Finish using the active mutable borrow in a narrower block `{ ... }` before reading the owner, or copy small `Copy` values before borrowing; avoid `.clone()` unless independent ownership is required.".to_string(),
        ),
        Some("E0508") => (
            "move_out_of_index",
            true,
            "Borrow the indexed element (`&arr[i]` / `&mut arr[i]`), use `std::mem::take` / `std::mem::replace` / `Option::take`, or consume via `.into_iter()` instead of moving out by index.".to_string(),
        ),
        Some("E0373") => (
            "closure_lifetime_capture",
            true,
            "Prefer `std::thread::scope` or narrower borrow scopes so the closure can borrow without `'static`; otherwise transfer ownership with `move |...|` or share via `Arc` instead of cloning whole structs.".to_string(),
        ),
        Some("E0596") | Some("E0594") => (
            "mutability_missing",
            true,
            "Mark the binding or reference as mutable (`let mut` / `&mut T`) at the narrowest scope needed.".to_string(),
        ),
        Some("E0277") => {
            if lower.contains("send") || lower.contains("sync") {
                (
                    "async_not_send",
                    true,
                    "Replace non-Send/Sync types (`Rc`, `RefCell`, raw pointers) with `Arc` or thread-safe synchronization primitives across thread/async boundaries.".to_string(),
                )
            } else {
                (
                    "trait_bound",
                    false,
                    "Satisfy the missing trait bound by implementing/deriving the trait or tightening generic constraints.".to_string(),
                )
            }
        }
        Some("E0308") => (
            "type_mismatch",
            false,
            "Align the expression type with the expected signature using an explicit conversion (`as`, `From`/`Into`, `.as_deref()`, or `?`).".to_string(),
        ),
        _ => (
            "other",
            false,
            "Inspect the primary span and compiler suggestions to resolve this diagnostic.".to_string(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_e0382_ownership_chain_and_computes_savings() {
        let sample = concat!(
            r#"{"reason":"compiler-message","package_id":"demo 0.1.0","message":{"rendered":"very long rendered text with lots of ascii arrows and repeated source context that bloats llm context windows significantly across many lines of compiler output","children":[{"message":"consider borrowing here","level":"help","spans":[{"file_name":"src/main.rs","line_start":4,"line_end":4,"column_start":10,"column_end":11,"is_primary":true,"suggested_replacement":"&s","suggestion_applicability":"MaybeIncorrect"}]}],"code":{"code":"E0382","explanation":null},"level":"error","message":"borrow of moved value: `s`","spans":[{"file_name":"src/main.rs","line_start":3,"line_end":3,"column_start":9,"column_end":10,"is_primary":false,"label":"move occurs because `s` has type `String`"},{"file_name":"src/main.rs","line_start":4,"line_end":4,"column_start":10,"column_end":11,"is_primary":false,"label":"value moved here"},{"file_name":"src/main.rs","line_start":5,"line_end":5,"column_start":18,"column_end":19,"is_primary":true,"label":"value borrowed here after move"}]}}"#,
            "\n"
        );

        let report = parse_cargo_json_output(sample, false, 20);
        assert_eq!(report.status, "errors");
        assert_eq!(report.error_count, 1);
        assert_eq!(report.borrow_error_count, 1);
        assert_eq!(report.diagnostics.len(), 1);
        let d = &report.diagnostics[0];
        assert_eq!(d.code.as_deref(), Some("E0382"));
        assert_eq!(d.category, "move_after_use");
        assert!(d.is_borrow_or_ownership);
        assert_eq!(d.ownership_chain.len(), 2);
        assert_eq!(d.suggestions.len(), 1);
        assert_eq!(d.suggestions[0].replacement, "&s");
        assert!(report.compact_bytes < report.raw_bytes);
    }

    #[test]
    fn classifies_async_future_not_send() {
        let (cat, is_borrow, plan) =
            classify_diagnostic(None, "future cannot be sent between threads safely");
        assert_eq!(cat, "async_not_send");
        assert!(is_borrow);
        assert!(plan.contains(".await"));
    }

    #[test]
    fn rejects_flag_injection_in_args() {
        assert!(validate_safe_arg("package", "--evil").is_err());
        assert!(validate_safe_arg("feature", "ok_feat").is_ok());
    }

    #[test]
    fn classifies_e0503_e0508_e0373_zero_clone_first() {
        let (c1, b1, p1) = classify_diagnostic(
            Some("E0503"),
            "cannot use `x` because it was mutably borrowed",
        );
        assert_eq!(c1, "use_while_borrowed");
        assert!(b1);
        assert!(p1.contains("narrower block"));

        let (c2, b2, p2) = classify_diagnostic(
            Some("E0508"),
            "cannot move out of type `[String; 2]`, a non-copy array",
        );
        assert_eq!(c2, "move_out_of_index");
        assert!(b2);
        assert!(p2.contains("std::mem::take"));

        let (c3, b3, p3) = classify_diagnostic(
            Some("E0373"),
            "closure may outlive the current function, but it borrows `x`",
        );
        assert_eq!(c3, "closure_lifetime_capture");
        assert!(b3);
        assert!(p3.contains("std::thread::scope"));
    }
}
