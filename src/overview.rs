//! Zero-subprocess `Cargo.toml` and crate layout overview (`rust_crate_overview`).

use std::fs;
use std::path::{Path, PathBuf};

use crate::json::JsonValue;

#[derive(Debug, Clone)]
pub struct CrateOverview {
    pub manifest_path: String,
    pub package_name: Option<String>,
    pub version: Option<String>,
    pub edition: Option<String>,
    pub rust_version: Option<String>,
    pub license: Option<String>,
    pub is_workspace: bool,
    pub features: Vec<String>,
    pub dependencies_count: usize,
    pub dev_dependencies_count: usize,
    pub forbids_unsafe_code: bool,
    pub rust_file_count: usize,
    pub total_rust_lines: usize,
}

impl CrateOverview {
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object(vec![
            ("manifest_path", JsonValue::str_val(&self.manifest_path)),
            (
                "package_name",
                self.package_name
                    .as_deref()
                    .map(JsonValue::str_val)
                    .unwrap_or(JsonValue::Null),
            ),
            (
                "version",
                self.version
                    .as_deref()
                    .map(JsonValue::str_val)
                    .unwrap_or(JsonValue::Null),
            ),
            (
                "edition",
                self.edition
                    .as_deref()
                    .map(JsonValue::str_val)
                    .unwrap_or(JsonValue::Null),
            ),
            (
                "rust_version",
                self.rust_version
                    .as_deref()
                    .map(JsonValue::str_val)
                    .unwrap_or(JsonValue::Null),
            ),
            (
                "license",
                self.license
                    .as_deref()
                    .map(JsonValue::str_val)
                    .unwrap_or(JsonValue::Null),
            ),
            ("is_workspace", JsonValue::Bool(self.is_workspace)),
            (
                "features",
                JsonValue::array(self.features.iter().map(JsonValue::str_val).collect()),
            ),
            (
                "dependencies_count",
                JsonValue::Int(self.dependencies_count as i64),
            ),
            (
                "dev_dependencies_count",
                JsonValue::Int(self.dev_dependencies_count as i64),
            ),
            (
                "forbids_unsafe_code",
                JsonValue::Bool(self.forbids_unsafe_code),
            ),
            (
                "rust_file_count",
                JsonValue::Int(self.rust_file_count as i64),
            ),
            (
                "total_rust_lines",
                JsonValue::Int(self.total_rust_lines as i64),
            ),
        ])
    }
}

pub fn inspect_crate(path: &Path) -> Result<CrateOverview, String> {
    let manifest = if path.is_file() {
        path.to_path_buf()
    } else {
        path.join("Cargo.toml")
    };

    if !manifest.is_file() {
        return Err(format!("Cargo.toml not found at {}", manifest.display()));
    }

    let content = fs::read_to_string(&manifest)
        .map_err(|e| format!("failed to read {}: {e}", manifest.display()))?;

    let root_dir = manifest
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));

    let mut overview = parse_cargo_toml(&content, &manifest.display().to_string());
    let (file_count, total_lines, forbids_unsafe) = scan_rust_tree(&root_dir);
    overview.rust_file_count = file_count;
    overview.total_rust_lines = total_lines;
    overview.forbids_unsafe_code = forbids_unsafe;
    Ok(overview)
}

pub fn parse_cargo_toml(content: &str, manifest_path: &str) -> CrateOverview {
    let mut section = String::new();
    let mut package_name = None;
    let mut version = None;
    let mut edition = None;
    let mut rust_version = None;
    let mut license = None;
    let mut is_workspace = false;
    let mut features = Vec::new();
    let mut dependencies_count = 0usize;
    let mut dev_dependencies_count = 0usize;

    for raw_line in content.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_string();
            if section == "workspace" || section.starts_with("workspace.") {
                is_workspace = true;
            }
            continue;
        }

        if let Some((raw_k, raw_v)) = line.split_once('=') {
            let key = raw_k.trim();
            let val = unquote_toml_string(raw_v.trim());
            match section.as_str() {
                "package" => match key {
                    "name" => package_name = val,
                    "version" => version = val,
                    "edition" => edition = val,
                    "rust-version" => rust_version = val,
                    "license" => license = val,
                    _ => {}
                },
                "features" if !key.is_empty() => {
                    features.push(key.to_string());
                }
                "dependencies" if !key.is_empty() => {
                    dependencies_count += 1;
                }
                "dev-dependencies" if !key.is_empty() => {
                    dev_dependencies_count += 1;
                }
                _ => {}
            }
        }
    }

    CrateOverview {
        manifest_path: manifest_path.to_string(),
        package_name,
        version,
        edition,
        rust_version,
        license,
        is_workspace,
        features,
        dependencies_count,
        dev_dependencies_count,
        forbids_unsafe_code: false,
        rust_file_count: 0,
        total_rust_lines: 0,
    }
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_double => escaped = true,
            '"' if !in_single => in_double = !in_double,
            '\'' if !in_double => in_single = !in_single,
            '#' if !in_double && !in_single => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn unquote_toml_string(raw: &str) -> Option<String> {
    if raw.len() >= 2
        && ((raw.starts_with('"') && raw.ends_with('"'))
            || (raw.starts_with('\'') && raw.ends_with('\'')))
    {
        Some(raw[1..raw.len() - 1].to_string())
    } else {
        None
    }
}

fn scan_rust_tree(root: &Path) -> (usize, usize, bool) {
    let mut files = 0usize;
    let mut lines = 0usize;
    let mut forbids_unsafe = false;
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
                files += 1;
                if let Ok(text) = fs::read_to_string(&path) {
                    lines += text.lines().count();
                    if matches!(name_str.as_ref(), "lib.rs" | "main.rs")
                        && (text.contains("#![forbid(unsafe_code)]")
                            || text.contains("#![deny(unsafe_code)]"))
                    {
                        forbids_unsafe = true;
                    }
                }
            }
        }
    }

    (files, lines, forbids_unsafe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_manifest_fields_and_counts_deps() {
        let toml = r#"
[package]
name = "demo-crate"
version = "0.2.0"
edition = "2021"
rust-version = "1.75"
license = "Apache-2.0"

[features]
default = []
simd = []

[dependencies]
foo = "1.0"
bar = { version = "2.0" } # inline comment

[dev-dependencies]
baz = "0.1"
"#;
        let ov = parse_cargo_toml(toml, "Cargo.toml");
        assert_eq!(ov.package_name.as_deref(), Some("demo-crate"));
        assert_eq!(ov.version.as_deref(), Some("0.2.0"));
        assert_eq!(ov.edition.as_deref(), Some("2021"));
        assert_eq!(ov.rust_version.as_deref(), Some("1.75"));
        assert_eq!(ov.license.as_deref(), Some("Apache-2.0"));
        assert_eq!(ov.features, vec!["default", "simd"]);
        assert_eq!(ov.dependencies_count, 2);
        assert_eq!(ov.dev_dependencies_count, 1);
    }
}
