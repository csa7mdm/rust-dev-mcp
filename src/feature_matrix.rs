//! Zero-Noise Feature & Target Matrix Gate (`rust_feature_matrix`).
//!
//! Runs compact `cargo check --message-format=json` across `--no-default-features`,
//! default features, `--all-features`, optional individual/custom feature combinations,
//! and cross-compilation targets (e.g. `wasm32-unknown-unknown`), paired with a static
//! `#[cfg(...)]` directive inventory.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::diagnostics::{self, DiagnoseRequest};
use crate::json::JsonValue;
use crate::overview;

#[derive(Debug, Clone)]
pub struct FeatureMatrixRequest {
    pub manifest_path: Option<String>,
    pub package: Option<String>,
    pub include_no_default: bool,
    pub include_default: bool,
    pub include_all_features: bool,
    pub include_individual_features: bool,
    pub extra_feature_sets: Vec<Vec<String>>,
    pub targets: Vec<String>,
    pub max_errors_per_cell: usize,
}

impl Default for FeatureMatrixRequest {
    fn default() -> Self {
        Self {
            manifest_path: None,
            package: None,
            include_no_default: true,
            include_default: true,
            include_all_features: true,
            include_individual_features: false,
            extra_feature_sets: Vec::new(),
            targets: Vec::new(),
            max_errors_per_cell: 5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatrixCellSpec {
    pub label: String,
    pub no_default_features: bool,
    pub all_features: bool,
    pub features: Vec<String>,
    pub target: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CellErrorBrief {
    pub code: Option<String>,
    pub file: String,
    pub line: u64,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct MatrixCellResult {
    pub label: String,
    pub target: Option<String>,
    pub status: String,
    pub exit_code: i32,
    pub error_count: usize,
    pub borrow_error_count: usize,
    pub duration_ms: u64,
    pub top_errors: Vec<CellErrorBrief>,
    pub hint: Option<String>,
}

#[derive(Debug, Clone)]
pub struct FeatureMatrixReport {
    pub verdict: String,
    pub total_cells: usize,
    pub passed_cells: usize,
    pub failed_cells: usize,
    pub skipped_cells: usize,
    pub declared_features: Vec<String>,
    pub cfg_gates_found: Vec<String>,
    pub total_raw_bytes: usize,
    pub compact_bytes: usize,
    pub token_savings_pct: f64,
    pub cells: Vec<MatrixCellResult>,
}

impl FeatureMatrixReport {
    pub fn to_json(&self) -> JsonValue {
        let cell_values: Vec<JsonValue> = self
            .cells
            .iter()
            .map(|c| {
                let errs: Vec<JsonValue> = c
                    .top_errors
                    .iter()
                    .map(|e| {
                        JsonValue::object(vec![
                            (
                                "code",
                                e.code
                                    .as_deref()
                                    .map(JsonValue::str_val)
                                    .unwrap_or(JsonValue::Null),
                            ),
                            ("file", JsonValue::str_val(&e.file)),
                            ("line", JsonValue::Int(e.line as i64)),
                            ("message", JsonValue::str_val(&e.message)),
                        ])
                    })
                    .collect();

                let mut entries = vec![
                    ("label".to_string(), JsonValue::str_val(&c.label)),
                    (
                        "target".to_string(),
                        c.target
                            .as_deref()
                            .map(JsonValue::str_val)
                            .unwrap_or(JsonValue::Null),
                    ),
                    ("status".to_string(), JsonValue::str_val(&c.status)),
                    (
                        "exit_code".to_string(),
                        JsonValue::Int(i64::from(c.exit_code)),
                    ),
                    (
                        "error_count".to_string(),
                        JsonValue::Int(c.error_count as i64),
                    ),
                    (
                        "borrow_error_count".to_string(),
                        JsonValue::Int(c.borrow_error_count as i64),
                    ),
                    (
                        "duration_ms".to_string(),
                        JsonValue::Int(c.duration_ms as i64),
                    ),
                    ("top_errors".to_string(), JsonValue::array(errs)),
                ];
                if let Some(hint) = &c.hint {
                    entries.push(("hint".to_string(), JsonValue::str_val(hint)));
                }
                JsonValue::Object(entries)
            })
            .collect();

        JsonValue::object(vec![
            ("verdict", JsonValue::str_val(&self.verdict)),
            ("total_cells", JsonValue::Int(self.total_cells as i64)),
            ("passed_cells", JsonValue::Int(self.passed_cells as i64)),
            ("failed_cells", JsonValue::Int(self.failed_cells as i64)),
            ("skipped_cells", JsonValue::Int(self.skipped_cells as i64)),
            (
                "declared_features",
                JsonValue::array(
                    self.declared_features
                        .iter()
                        .map(JsonValue::str_val)
                        .collect(),
                ),
            ),
            (
                "cfg_gates_found",
                JsonValue::array(
                    self.cfg_gates_found
                        .iter()
                        .map(JsonValue::str_val)
                        .collect(),
                ),
            ),
            (
                "total_raw_bytes",
                JsonValue::Int(self.total_raw_bytes as i64),
            ),
            ("compact_bytes", JsonValue::Int(self.compact_bytes as i64)),
            (
                "token_savings_pct",
                JsonValue::Float((self.token_savings_pct * 10.0).round() / 10.0),
            ),
            ("cells", JsonValue::array(cell_values)),
        ])
    }
}

pub fn run_feature_matrix(req: &FeatureMatrixRequest) -> Result<FeatureMatrixReport, String> {
    let manifest_dir = match &req.manifest_path {
        Some(raw) => {
            if raw.bytes().any(|b| b == 0 || b == b'\n' || b == b'\r') {
                return Err("manifest_path contains invalid control characters".to_string());
            }
            let p = Path::new(raw);
            if p.is_file() {
                p.parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| PathBuf::from("."))
            } else {
                p.to_path_buf()
            }
        }
        None => PathBuf::from("."),
    };

    let ov = overview::inspect_crate(&manifest_dir)?;
    let declared_features = ov.features;
    let cfg_gates_found = collect_cfg_gates(&manifest_dir);
    let specs = build_matrix_cells(req, &declared_features);
    let max_errs = req.max_errors_per_cell.clamp(1, 20);

    let mut cells = Vec::new();
    let mut passed_cells = 0usize;
    let mut failed_cells = 0usize;
    let mut skipped_cells = 0usize;
    let mut total_raw_bytes = 0usize;

    for spec in specs {
        let diag_req = DiagnoseRequest {
            manifest_path: req.manifest_path.as_deref().map(str::to_owned),
            package: req.package.as_deref().map(str::to_owned),
            all_targets: false,
            all_features: spec.all_features,
            no_default_features: spec.no_default_features,
            features: spec.features,
            target: spec.target.as_deref().map(str::to_owned),
            include_warnings: false,
            max_diagnostics: max_errs,
        };

        let started = Instant::now();
        let diag = diagnostics::run_cargo_diagnostics(&diag_req)?;
        let duration_ms = started.elapsed().as_millis() as u64;
        total_raw_bytes += diag.raw_bytes;

        let missing_target = spec
            .target
            .as_deref()
            .filter(|_| diag.exit_code != 0)
            .and_then(|t| {
                let tail = diag.stderr_tail.as_deref().unwrap_or("");
                let any_missing_std = diag.diagnostics.iter().any(|d| {
                    d.code.as_deref() == Some("E0463")
                        && (d.message.contains("can't find crate for `core`")
                            || d.message.contains("can't find crate for `std`"))
                });
                if any_missing_std || detect_missing_target(tail) {
                    Some(t)
                } else {
                    None
                }
            });

        if let Some(target_triple) = missing_target {
            let hint = format!(
                "Install target with `rustup target add {target_triple}` to enable cross-target verification."
            );
            skipped_cells += 1;
            cells.push(MatrixCellResult {
                label: spec.label,
                target: spec.target,
                status: "target_missing".to_string(),
                exit_code: diag.exit_code,
                error_count: 0,
                borrow_error_count: 0,
                duration_ms,
                top_errors: Vec::new(),
                hint: Some(hint),
            });
            continue;
        }

        let top_errors: Vec<CellErrorBrief> = diag
            .diagnostics
            .into_iter()
            .take(max_errs)
            .map(|d| {
                let (file, line) = d.primary.map(|p| (p.file, p.line)).unwrap_or_default();
                CellErrorBrief {
                    code: d.code,
                    file,
                    line,
                    message: d.message,
                }
            })
            .collect();

        if diag.exit_code == 0 && diag.error_count == 0 {
            passed_cells += 1;
            cells.push(MatrixCellResult {
                label: spec.label,
                target: spec.target,
                status: "pass".to_string(),
                exit_code: 0,
                error_count: 0,
                borrow_error_count: 0,
                duration_ms,
                top_errors,
                hint: None,
            });
        } else {
            failed_cells += 1;
            cells.push(MatrixCellResult {
                label: spec.label,
                target: spec.target,
                status: "fail".to_string(),
                exit_code: diag.exit_code,
                error_count: diag.error_count,
                borrow_error_count: diag.borrow_error_count,
                duration_ms,
                top_errors,
                hint: diag.stderr_tail,
            });
        }
    }

    let verdict = if failed_cells > 0 {
        "FAIL".to_string()
    } else if skipped_cells > 0 {
        "PARTIAL".to_string()
    } else {
        "PASS".to_string()
    };

    let mut report = FeatureMatrixReport {
        verdict,
        total_cells: cells.len(),
        passed_cells,
        failed_cells,
        skipped_cells,
        declared_features,
        cfg_gates_found,
        total_raw_bytes,
        compact_bytes: 0,
        token_savings_pct: 0.0,
        cells,
    };

    let serialized = report.to_json().to_compact_string();
    report.compact_bytes = serialized.len();
    if total_raw_bytes > 0 && total_raw_bytes > report.compact_bytes {
        report.token_savings_pct =
            ((total_raw_bytes - report.compact_bytes) as f64 / total_raw_bytes as f64) * 100.0;
    }

    Ok(report)
}

pub fn build_matrix_cells(
    req: &FeatureMatrixRequest,
    declared_features: &[String],
) -> Vec<MatrixCellSpec> {
    let mut base_cells = Vec::new();
    let has_declared_features = !declared_features.is_empty();

    if req.include_no_default {
        base_cells.push(MatrixCellSpec {
            label: "no-default-features".to_string(),
            no_default_features: true,
            all_features: false,
            features: Vec::new(),
            target: None,
        });
    }
    if req.include_default {
        base_cells.push(MatrixCellSpec {
            label: "default".to_string(),
            no_default_features: false,
            all_features: false,
            features: Vec::new(),
            target: None,
        });
    }
    if req.include_all_features && (has_declared_features || base_cells.is_empty()) {
        base_cells.push(MatrixCellSpec {
            label: "all-features".to_string(),
            no_default_features: false,
            all_features: true,
            features: Vec::new(),
            target: None,
        });
    }
    if req.include_individual_features {
        for feat in declared_features {
            if feat == "default" {
                continue;
            }
            base_cells.push(MatrixCellSpec {
                label: format!("feature:{feat}"),
                no_default_features: true,
                all_features: false,
                features: vec![feat.to_owned()],
                target: None,
            });
        }
    }
    for set in &req.extra_feature_sets {
        if set.is_empty() {
            continue;
        }
        base_cells.push(MatrixCellSpec {
            label: format!("features:{}", set.join("+")),
            no_default_features: true,
            all_features: false,
            features: set.iter().map(|s| s.to_owned()).collect(),
            target: None,
        });
    }

    if base_cells.is_empty() {
        base_cells.push(MatrixCellSpec {
            label: "default".to_string(),
            no_default_features: false,
            all_features: false,
            features: Vec::new(),
            target: None,
        });
    }

    let mut out = base_cells;
    for target in &req.targets {
        let trimmed = target.trim();
        if trimmed.is_empty() {
            continue;
        }
        out.push(MatrixCellSpec {
            label: format!("target:{trimmed}"),
            no_default_features: false,
            all_features: false,
            features: Vec::new(),
            target: Some(trimmed.to_string()),
        });
    }

    out
}

pub fn detect_missing_target(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("may not be installed")
        || lower.contains("can't find crate for `core`")
        || lower.contains("can't find crate for `std`")
        || lower.contains("rustup target add")
}

fn collect_cfg_gates(root: &Path) -> Vec<String> {
    let mut gates = BTreeSet::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if path.is_dir() {
                if matches!(
                    name_str.as_ref(),
                    "target" | ".git" | "node_modules" | "_scratch" | "_archive" | "tests"
                ) {
                    continue;
                }
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(src) = fs::read_to_string(&path) {
                    for g in scan_cfg_predicates(&src) {
                        if gates.len() < 40 {
                            gates.insert(g);
                        }
                    }
                }
            }
        }
    }
    gates.into_iter().collect()
}

pub fn scan_cfg_predicates(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_block_comment = false;
    let mut cfg_test_pending = false;
    let mut cfg_test_depth: usize = 0;

    for raw_line in src.lines() {
        let trimmed = raw_line.trim();
        if in_block_comment {
            if trimmed.contains("*/") {
                in_block_comment = false;
            }
            continue;
        }
        if trimmed.starts_with("/*") {
            if !trimmed.contains("*/") {
                in_block_comment = true;
            }
            continue;
        }
        if trimmed.starts_with("//") {
            continue;
        }

        if cfg_test_depth > 0 {
            for ch in trimmed.chars() {
                if ch == '{' {
                    cfg_test_depth += 1;
                } else if ch == '}' {
                    cfg_test_depth = cfg_test_depth.saturating_sub(1);
                }
            }
            continue;
        }

        if cfg_test_pending {
            let opens = trimmed.chars().filter(|&c| c == '{').count();
            let closes = trimmed.chars().filter(|&c| c == '}').count();
            if opens > 0 {
                cfg_test_depth = opens.saturating_sub(closes);
                cfg_test_pending = false;
                continue;
            }
            if trimmed.ends_with(';') {
                cfg_test_pending = false;
                continue;
            }
        }

        if trimmed == "#[cfg(test)]" {
            cfg_test_pending = true;
            continue;
        }
        if !trimmed.starts_with("#[cfg(") && !trimmed.starts_with("#![cfg(") {
            continue;
        }
        let Some(cfg_start) = trimmed.find("cfg(") else {
            continue;
        };
        let after_cfg = &trimmed[cfg_start + 4..];
        if let Some(pred) = extract_balanced_parens(after_cfg) {
            let clean = pred.trim();
            if !clean.is_empty()
                && clean != "test"
                && clean != "..."
                && !out.iter().any(|x| x == clean)
            {
                out.push(clean.to_string());
            }
        }
    }
    out
}

fn extract_balanced_parens(s: &str) -> Option<&str> {
    let mut depth = 1usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&s[..idx]);
                }
            }
            '\n' if idx > 120 => return None,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_deduplicated_matrix_cells_with_features_and_targets() {
        let req = FeatureMatrixRequest {
            include_no_default: true,
            include_default: true,
            include_all_features: true,
            include_individual_features: true,
            extra_feature_sets: vec![vec!["serde".to_string(), "wasm".to_string()]],
            targets: vec!["wasm32-unknown-unknown".to_string()],
            ..FeatureMatrixRequest::default()
        };
        let declared = vec![
            "default".to_string(),
            "serde".to_string(),
            "wasm".to_string(),
        ];
        let cells = build_matrix_cells(&req, &declared);
        let labels: Vec<&str> = cells.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(
            labels,
            vec![
                "no-default-features",
                "default",
                "all-features",
                "feature:serde",
                "feature:wasm",
                "features:serde+wasm",
                "target:wasm32-unknown-unknown",
            ]
        );
    }

    #[test]
    fn scans_cfg_predicates_and_ignores_cfg_test() {
        let src = r#"
#[cfg(test)]
mod tests {}
#[cfg(target_arch = "wasm32")]
pub fn wasm_only() {}
#[cfg(all(unix, feature = "simd"))]
pub fn unix_simd() {}
"#;
        let gates = scan_cfg_predicates(src);
        assert_eq!(
            gates,
            vec![
                r#"target_arch = "wasm32""#,
                r#"all(unix, feature = "simd")"#,
            ]
        );
    }

    #[test]
    fn detects_missing_rustup_target_messages() {
        assert!(detect_missing_target(
            "error[E0463]: can't find crate for `core`\nhelp: the `wasm32-unknown-unknown` target may not be installed"
        ));
        assert!(!detect_missing_target(
            "error[E0382]: borrow of moved value"
        ));
    }
}
