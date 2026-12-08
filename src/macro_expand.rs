//! Scoped Single-Item Macro Expansion (`rust_expand_macro_scoped`).
//!
//! Expands a single Rust item via `cargo expand <item>` and strips boilerplate headers/noise
//! to save ~80% tokens compared to full-crate `cargo expand`. Provides a deterministic,
//! zero-subprocess static macro fallback when `cargo-expand` is not installed.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::json::JsonValue;

#[derive(Debug, Clone)]
pub struct ExpandMacroRequest {
    pub manifest_path: Option<String>,
    pub package: Option<String>,
    pub item: String,
    pub lib: bool,
    pub bin: Option<String>,
    pub all_features: bool,
    pub no_default_features: bool,
    pub features: Vec<String>,
    pub max_lines: usize,
    pub include_comments: bool,
}

impl Default for ExpandMacroRequest {
    fn default() -> Self {
        Self {
            manifest_path: None,
            package: None,
            item: String::new(),
            lib: false,
            bin: None,
            all_features: false,
            no_default_features: false,
            features: Vec::new(),
            max_lines: 120,
            include_comments: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaticMacroSite {
    pub file: String,
    pub line: usize,
    pub kind: String,
    pub snippet: String,
}

#[derive(Debug, Clone)]
pub struct ExpandMacroReport {
    pub status: String,
    pub item: String,
    pub cargo_expand_available: bool,
    pub expanded_code: Option<String>,
    pub line_count: usize,
    pub truncated: bool,
    pub raw_bytes: usize,
    pub compact_bytes: usize,
    pub token_savings_pct: f64,
    pub static_macro_sites: Vec<StaticMacroSite>,
    pub install_hint: Option<String>,
    pub stderr_tail: Option<String>,
}

impl ExpandMacroReport {
    pub fn to_json(&self) -> JsonValue {
        let sites: Vec<JsonValue> = self
            .static_macro_sites
            .iter()
            .map(|s| {
                JsonValue::object(vec![
                    ("file", JsonValue::str_val(&s.file)),
                    ("line", JsonValue::Int(s.line as i64)),
                    ("kind", JsonValue::str_val(&s.kind)),
                    ("snippet", JsonValue::str_val(&s.snippet)),
                ])
            })
            .collect();

        let mut entries = vec![
            ("status".to_string(), JsonValue::str_val(&self.status)),
            ("item".to_string(), JsonValue::str_val(&self.item)),
            (
                "cargo_expand_available".to_string(),
                JsonValue::Bool(self.cargo_expand_available),
            ),
            (
                "expanded_code".to_string(),
                self.expanded_code
                    .as_deref()
                    .map(JsonValue::str_val)
                    .unwrap_or(JsonValue::Null),
            ),
            (
                "line_count".to_string(),
                JsonValue::Int(self.line_count as i64),
            ),
            ("truncated".to_string(), JsonValue::Bool(self.truncated)),
            (
                "raw_bytes".to_string(),
                JsonValue::Int(self.raw_bytes as i64),
            ),
            (
                "compact_bytes".to_string(),
                JsonValue::Int(self.compact_bytes as i64),
            ),
            (
                "token_savings_pct".to_string(),
                JsonValue::Float((self.token_savings_pct * 10.0).round() / 10.0),
            ),
            ("static_macro_sites".to_string(), JsonValue::array(sites)),
        ];

        if let Some(hint) = &self.install_hint {
            entries.push(("install_hint".to_string(), JsonValue::str_val(hint)));
        }
        if let Some(tail) = &self.stderr_tail {
            entries.push(("stderr_tail".to_string(), JsonValue::str_val(tail)));
        }
        JsonValue::Object(entries)
    }
}

pub fn validate_item_path(item: &str) -> Result<(), String> {
    let trimmed = item.trim();
    if trimmed.is_empty() {
        return Err("item path must not be empty (e.g. `my_mod::MyStruct` or `main`)".to_string());
    }
    if trimmed.starts_with('-') || trimmed.starts_with(':') || trimmed.ends_with(':') {
        return Err(format!("invalid Rust item path: {trimmed}"));
    }
    if trimmed.contains(":::") {
        return Err(format!("invalid Rust item path separator: {trimmed}"));
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b':')
    {
        return Err(format!(
            "item path contains disallowed characters: {trimmed}"
        ));
    }
    for segment in trimmed.split("::") {
        if segment.is_empty() {
            return Err(format!("empty segment in Rust item path: {trimmed}"));
        }
        if let Some(first) = segment.bytes().next() {
            if !(first.is_ascii_alphabetic() || first == b'_') {
                return Err(format!(
                    "item segment must start with ASCII letter or `_`: {segment}"
                ));
            }
        }
    }
    Ok(())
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

fn resolve_manifest_and_root(
    manifest_path: Option<&str>,
) -> Result<(Option<PathBuf>, PathBuf), String> {
    match manifest_path {
        Some(raw) => {
            if raw.bytes().any(|b| b == 0 || b == b'\n' || b == b'\r') {
                return Err("manifest_path contains invalid control characters".to_string());
            }
            let p = Path::new(raw);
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
            let root = manifest
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            Ok((Some(manifest), root))
        }
        None => Ok((None, PathBuf::from("."))),
    }
}

fn is_cargo_expand_installed() -> bool {
    Command::new("cargo")
        .args(["expand", "--version"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn run_expand_macro_scoped(req: &ExpandMacroRequest) -> Result<ExpandMacroReport, String> {
    let item = req.item.trim();
    validate_item_path(item)?;

    if req.all_features && req.no_default_features {
        return Err("cannot combine all_features and no_default_features".to_string());
    }
    if req.lib && req.bin.is_some() {
        return Err("cannot combine lib and bin".to_string());
    }
    if let Some(pkg) = &req.package {
        validate_safe_arg("package", pkg)?;
    }
    if let Some(bin) = &req.bin {
        validate_safe_arg("bin", bin)?;
    }
    for feat in &req.features {
        validate_safe_arg("feature", feat)?;
    }

    let (manifest_opt, root_dir) = resolve_manifest_and_root(req.manifest_path.as_deref())?;
    let max_lines = req.max_lines.clamp(10, 500);

    if !is_cargo_expand_installed() {
        let sites = collect_static_macro_sites(&root_dir, item);
        let mut report = ExpandMacroReport {
            status: "fallback_no_cargo_expand".to_string(),
            item: item.to_string(),
            cargo_expand_available: false,
            expanded_code: None,
            line_count: 0,
            truncated: false,
            raw_bytes: 0,
            compact_bytes: 0,
            token_savings_pct: 0.0,
            static_macro_sites: sites,
            install_hint: Some(
                "Install `cargo-expand` (`cargo install cargo-expand` + `rustup toolchain install nightly`) for live macro expansion; static macro sites returned as safe fallback.".to_string(),
            ),
            stderr_tail: None,
        };
        report.compact_bytes = report.to_json().to_compact_string().len();
        return Ok(report);
    }

    let mut cmd = Command::new("cargo");
    cmd.args(["expand", "--color=never", "--theme=none"]);
    if let Some(manifest) = &manifest_opt {
        cmd.arg("--manifest-path").arg(manifest);
    }
    if let Some(pkg) = &req.package {
        cmd.arg("--package").arg(pkg);
    }
    if req.lib {
        cmd.arg("--lib");
    }
    if let Some(bin) = &req.bin {
        cmd.arg("--bin").arg(bin);
    }
    if req.all_features {
        cmd.arg("--all-features");
    }
    if req.no_default_features {
        cmd.arg("--no-default-features");
    }
    if !req.features.is_empty() {
        cmd.arg("--features").arg(req.features.join(","));
    }
    cmd.arg(item);

    let output = cmd
        .output()
        .map_err(|e| format!("failed to execute cargo expand: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    if !output.status.success() {
        let tail = last_n_lines(&stderr, 8);
        let sites = collect_static_macro_sites(&root_dir, item);
        let hint = if stderr.contains("nightly") || stderr.contains("-Z") {
            Some("`cargo-expand` requires a nightly toolchain: run `rustup toolchain install nightly`.".to_string())
        } else {
            None
        };
        let mut report = ExpandMacroReport {
            status: "command_failed".to_string(),
            item: item.to_string(),
            cargo_expand_available: true,
            expanded_code: None,
            line_count: 0,
            truncated: false,
            raw_bytes: stdout.len() + stderr.len(),
            compact_bytes: 0,
            token_savings_pct: 0.0,
            static_macro_sites: sites,
            install_hint: hint,
            stderr_tail: if tail.is_empty() { None } else { Some(tail) },
        };
        report.compact_bytes = report.to_json().to_compact_string().len();
        return Ok(report);
    }

    let raw_bytes = stdout.len();
    let (compact_code, line_count, truncated) =
        compact_expanded_output(&stdout, max_lines, req.include_comments);
    let compact_bytes = compact_code.len();
    let savings = if raw_bytes > 0 && raw_bytes > compact_bytes {
        ((raw_bytes - compact_bytes) as f64 / raw_bytes as f64) * 100.0
    } else {
        0.0
    };

    Ok(ExpandMacroReport {
        status: "ok".to_string(),
        item: item.to_string(),
        cargo_expand_available: true,
        expanded_code: Some(compact_code),
        line_count,
        truncated,
        raw_bytes,
        compact_bytes,
        token_savings_pct: savings,
        static_macro_sites: Vec::new(),
        install_hint: None,
        stderr_tail: None,
    })
}

pub fn compact_expanded_output(
    raw: &str,
    max_lines: usize,
    include_comments: bool,
) -> (String, usize, bool) {
    let mut kept = Vec::new();
    let mut truncated = false;
    let mut prev_blank = true;

    for line in raw.lines() {
        let trimmed = line.trim();
        if is_expand_boilerplate(trimmed) {
            continue;
        }
        if !include_comments && (trimmed.starts_with("//") || trimmed.starts_with("#[doc =")) {
            continue;
        }
        if trimmed.is_empty() {
            if prev_blank {
                continue;
            }
            prev_blank = true;
        } else {
            prev_blank = false;
        }

        if kept.len() >= max_lines {
            truncated = true;
            break;
        }
        kept.push(line.trim_end());
    }

    while kept.last().is_some_and(|l| l.trim().is_empty()) {
        kept.pop();
    }

    let count = kept.len();
    (kept.join("\n"), count, truncated)
}

fn is_expand_boilerplate(trimmed: &str) -> bool {
    trimmed == "#![feature(prelude_import)]"
        || trimmed == "#[prelude_import]"
        || trimmed == "use std::prelude::rust_2021::*;"
        || trimmed == "use std::prelude::rust_2024::*;"
        || trimmed == "use std::prelude::rust_2018::*;"
        || trimmed == "use core::prelude::rust_2021::*;"
        || trimmed == "#[macro_use]"
        || trimmed == "extern crate std;"
        || trimmed == "extern crate core;"
        || trimmed == "extern crate alloc;"
}

fn last_n_lines(s: &str, n: usize) -> String {
    let mut tail: Vec<&str> = s.lines().rev().take(n).collect();
    tail.reverse();
    tail.join("\n")
}

pub fn collect_static_macro_sites(root: &Path, item: &str) -> Vec<StaticMacroSite> {
    let target_name = item.rsplit("::").next().unwrap_or(item);
    let mut files = Vec::new();
    collect_rs_files(root, &mut files);
    files.sort();

    let mut sites = Vec::new();
    for file in files {
        let Ok(src) = fs::read_to_string(&file) else {
            continue;
        };
        let rel = file
            .strip_prefix(root)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        extract_sites_from_source(&rel, &src, target_name, &mut sites);
        if sites.len() >= 25 {
            break;
        }
    }
    sites
}

fn extract_sites_from_source(
    file_label: &str,
    src: &str,
    target_name: &str,
    out: &mut Vec<StaticMacroSite>,
) {
    let lines: Vec<&str> = src.lines().collect();
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let defines_item = is_item_definition_line(trimmed, target_name);
        if defines_item {
            // Capture immediately preceding #[derive(...)] or attribute macros
            let mut back = idx;
            let mut attrs = Vec::new();
            while back > 0 {
                let prev = lines[back - 1].trim();
                if prev.starts_with("#[") {
                    attrs.push((back, prev));
                    back -= 1;
                } else if prev.is_empty() || prev.starts_with("///") {
                    back -= 1;
                } else {
                    break;
                }
            }
            attrs.reverse();
            for (attr_line, attr_text) in attrs {
                let kind = if attr_text.starts_with("#[derive(") {
                    "derive_macro"
                } else {
                    "attribute_macro"
                };
                push_site(out, file_label, attr_line, kind, attr_text);
            }
            push_site(out, file_label, idx + 1, "item_definition", trimmed);
        } else if trimmed.contains(&format!("{target_name}!")) {
            push_site(out, file_label, idx + 1, "macro_invocation", trimmed);
        } else if trimmed.starts_with("macro_rules!") && trimmed.contains(target_name) {
            push_site(out, file_label, idx + 1, "macro_rules_def", trimmed);
        }
        if out.len() >= 25 {
            break;
        }
    }
}

fn push_site(out: &mut Vec<StaticMacroSite>, file: &str, line: usize, kind: &str, snippet: &str) {
    if out.len() >= 25 {
        return;
    }
    let clean: String = snippet.chars().take(140).collect();
    out.push(StaticMacroSite {
        file: file.to_string(),
        line,
        kind: kind.to_string(),
        snippet: clean,
    });
}

fn is_item_definition_line(trimmed: &str, target_name: &str) -> bool {
    for kw in ["struct ", "enum ", "fn ", "trait ", "mod ", "union "] {
        if let Some(pos) = trimmed.find(kw) {
            let after = trimmed[pos + kw.len()..].trim_start();
            if let Some(rest) = after.strip_prefix(target_name) {
                let next_ok = rest
                    .bytes()
                    .next()
                    .map_or(true, |b| !(b.is_ascii_alphanumeric() || b == b'_'));
                if next_ok {
                    return true;
                }
            }
        }
    }
    false
}

fn collect_rs_files(root: &Path, out: &mut Vec<PathBuf>) {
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
                    "target" | ".git" | "node_modules" | "_scratch" | "_archive"
                ) {
                    continue;
                }
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                out.push(path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_rust_item_paths_and_blocks_flag_injection() {
        assert!(validate_item_path("MyStruct").is_ok());
        assert!(validate_item_path("mod_a::sub_b::Item").is_ok());
        assert!(validate_item_path("").is_err());
        assert!(validate_item_path("--all-features").is_err());
        assert!(validate_item_path("foo;rm").is_err());
        assert!(validate_item_path("foo:::bar").is_err());
        assert!(validate_item_path("::leading").is_err());
        assert!(validate_item_path("123bad").is_err());
    }

    #[test]
    fn compacts_expanded_boilerplate_and_respects_max_lines() {
        let raw = "\
#![feature(prelude_import)]
#[prelude_import]
use std::prelude::rust_2021::*;
#[macro_use]
extern crate std;
// compiler comment
#[doc = \"generated doc\"]

pub struct Demo {
    pub x: u32,
}


impl Demo {
    pub fn a(&self) -> u32 { self.x }
}
";
        let (compact, lines, trunc) = compact_expanded_output(raw, 50, false);
        assert!(!trunc);
        assert!(!compact.contains("prelude_import"));
        assert!(!compact.contains("compiler comment"));
        assert!(compact.contains("pub struct Demo"));
        assert!(lines < raw.lines().count());

        let (_short, short_lines, short_trunc) = compact_expanded_output(raw, 2, false);
        assert!(short_trunc);
        assert_eq!(short_lines, 2);
    }

    #[test]
    fn extracts_static_derive_and_item_sites_for_fallback() {
        let src = r#"
#[derive(Debug, Clone)]
#[my_attr(fast)]
pub struct Widget {
    id: u64,
}
"#;
        let mut sites = Vec::new();
        extract_sites_from_source("src/widget.rs", src, "Widget", &mut sites);
        let kinds: Vec<&str> = sites.iter().map(|s| s.kind.as_str()).collect();
        assert_eq!(
            kinds,
            vec!["derive_macro", "attribute_macro", "item_definition"]
        );
    }
}
