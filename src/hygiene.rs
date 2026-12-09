//! Lexer-accurate deterministic Rust Hygiene Gate (`rust_hygiene_gate`).
//!
//! Scans Rust source files while accurately skipping comments (`//`, nested `/* ... */`),
//! string literals (`"..."`, raw strings `r#"..."#`, byte/C strings), and optionally `#[cfg(test)]`
//! blocks. Flags `unsafe`, `.unwrap()`, `.expect()`, `.unwrap_unchecked()`, excessive `.clone()`,
//! and panic macros (`panic!`, `todo!`, `unimplemented!`, `dbg!`).

use std::fs;
use std::path::{Path, PathBuf};

use crate::json::JsonValue;

#[derive(Debug, Clone)]
pub struct HygieneRequest {
    pub path: PathBuf,
    pub include_tests: bool,
    pub max_clones: usize,
    pub strict: bool,
    pub max_findings: usize,
    pub exclude_dirs: Vec<String>,
}

impl Default for HygieneRequest {
    fn default() -> Self {
        Self {
            path: PathBuf::from("."),
            include_tests: false,
            max_clones: 10,
            strict: true,
            max_findings: 100,
            exclude_dirs: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HygieneFinding {
    pub file: String,
    pub line: usize,
    pub col: usize,
    pub kind: String,
    pub severity: String,
    pub snippet: String,
    pub hint: String,
}

#[derive(Debug, Clone)]
pub struct HygieneReport {
    pub verdict: String,
    pub files_scanned: usize,
    pub forbids_unsafe_code: bool,
    pub unsafe_count: usize,
    pub unwrap_expect_count: usize,
    pub clone_count: usize,
    pub panic_macro_count: usize,
    pub max_clones_budget: usize,
    pub excluded_dirs: Vec<String>,
    pub truncated: bool,
    pub findings: Vec<HygieneFinding>,
}

impl HygieneReport {
    pub fn to_json(&self) -> JsonValue {
        let items: Vec<JsonValue> = self
            .findings
            .iter()
            .map(|f| {
                JsonValue::object(vec![
                    ("file", JsonValue::str_val(&f.file)),
                    ("line", JsonValue::Int(f.line as i64)),
                    ("col", JsonValue::Int(f.col as i64)),
                    ("kind", JsonValue::str_val(&f.kind)),
                    ("severity", JsonValue::str_val(&f.severity)),
                    ("snippet", JsonValue::str_val(&f.snippet)),
                    ("hint", JsonValue::str_val(&f.hint)),
                ])
            })
            .collect();
        let excluded: Vec<JsonValue> = self.excluded_dirs.iter().map(JsonValue::str_val).collect();

        JsonValue::object(vec![
            ("verdict", JsonValue::str_val(&self.verdict)),
            ("files_scanned", JsonValue::Int(self.files_scanned as i64)),
            (
                "forbids_unsafe_code",
                JsonValue::Bool(self.forbids_unsafe_code),
            ),
            ("unsafe_count", JsonValue::Int(self.unsafe_count as i64)),
            (
                "unwrap_expect_count",
                JsonValue::Int(self.unwrap_expect_count as i64),
            ),
            ("clone_count", JsonValue::Int(self.clone_count as i64)),
            (
                "panic_macro_count",
                JsonValue::Int(self.panic_macro_count as i64),
            ),
            (
                "max_clones_budget",
                JsonValue::Int(self.max_clones_budget as i64),
            ),
            ("excluded_dirs", JsonValue::array(excluded)),
            ("truncated", JsonValue::Bool(self.truncated)),
            ("findings", JsonValue::array(items)),
        ])
    }
}

pub fn run_hygiene_gate(req: &HygieneRequest) -> Result<HygieneReport, String> {
    if !req.path.exists() {
        return Err(format!("path does not exist: {}", req.path.display()));
    }

    let normalized_excludes = normalize_exclude_dirs(&req.exclude_dirs);

    let mut files = Vec::new();
    if req.path.is_file() {
        if req.path.extension().and_then(|e| e.to_str()) == Some("rs") {
            files.push(req.path.clone());
        }
    } else {
        collect_rs_files(
            &req.path,
            req.include_tests,
            &normalized_excludes,
            &mut files,
        );
    }
    files.sort();

    let mut findings = Vec::new();
    let mut unsafe_count = 0usize;
    let mut unwrap_expect_count = 0usize;
    let mut clone_count = 0usize;
    let mut panic_macro_count = 0usize;
    let mut forbids_unsafe_code = false;
    let mut truncated = false;
    let max_findings = req.max_findings.clamp(1, 500);

    for file in &files {
        let Ok(src) = fs::read_to_string(file) else {
            continue;
        };
        let fname = file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if matches!(fname, "lib.rs" | "main.rs")
            && (src.contains("#![forbid(unsafe_code)]") || src.contains("#![deny(unsafe_code)]"))
        {
            forbids_unsafe_code = true;
        }

        let display_path = file
            .strip_prefix(&req.path)
            .unwrap_or(file)
            .to_string_lossy()
            .replace('\\', "/");
        let file_label = if display_path.is_empty() {
            file.to_string_lossy().replace('\\', "/")
        } else {
            display_path
        };

        let file_findings = scan_rust_source(&file_label, &src, req.include_tests);
        for f in file_findings {
            match f.kind.as_str() {
                "unsafe_code" => unsafe_count += 1,
                "unwrap_or_expect" => unwrap_expect_count += 1,
                "clone_call" => clone_count += 1,
                "panic_macro" => panic_macro_count += 1,
                _ => {}
            }
            if findings.len() < max_findings {
                findings.push(f);
            } else {
                truncated = true;
            }
        }
    }

    let clone_over_budget = clone_count > req.max_clones;
    let verdict =
        if unsafe_count > 0 || (req.strict && (unwrap_expect_count > 0 || clone_over_budget)) {
            "FAIL".to_string()
        } else if unwrap_expect_count > 0 || panic_macro_count > 0 || clone_over_budget {
            "WARN".to_string()
        } else {
            "PASS".to_string()
        };

    Ok(HygieneReport {
        verdict,
        files_scanned: files.len(),
        forbids_unsafe_code,
        unsafe_count,
        unwrap_expect_count,
        clone_count,
        panic_macro_count,
        max_clones_budget: req.max_clones,
        excluded_dirs: normalized_excludes,
        truncated,
        findings,
    })
}

fn normalize_exclude_dirs(raw: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for item in raw {
        let cleaned = item
            .trim()
            .replace('\\', "/")
            .trim_start_matches("./")
            .trim_matches('/')
            .to_string();
        if !cleaned.is_empty() && !out.contains(&cleaned) {
            out.push(cleaned);
        }
    }
    out
}

fn is_custom_excluded(root: &Path, dir_path: &Path, dir_name: &str, excludes: &[String]) -> bool {
    if excludes.is_empty() {
        return false;
    }
    let rel = dir_path
        .strip_prefix(root)
        .unwrap_or(dir_path)
        .to_string_lossy()
        .replace('\\', "/");
    let rel_trimmed = rel.trim_matches('/');
    for pat in excludes {
        if pat.contains('/') {
            if rel_trimmed == pat || rel_trimmed.ends_with(&format!("/{pat}")) {
                return true;
            }
        } else if dir_name == pat || rel_trimmed == pat {
            return true;
        }
    }
    false
}

fn collect_rs_files(
    root: &Path,
    include_tests: bool,
    exclude_dirs: &[String],
    out: &mut Vec<PathBuf>,
) {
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
                ) || (!include_tests && name_str.as_ref() == "tests")
                    || is_custom_excluded(root, &path, name_str.as_ref(), exclude_dirs)
                {
                    continue;
                }
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                out.push(path);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TokenKind {
    Ident(String),
    Punct(char),
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokenKind,
    line: usize,
    col: usize,
}

pub fn scan_rust_source(file_label: &str, src: &str, include_tests: bool) -> Vec<HygieneFinding> {
    let tokens = tokenize_rust(src);
    let mut findings = Vec::new();
    let mut brace_depth: usize = 0;
    let mut cfg_test_pending = false;
    let mut in_cfg_test_depth: Option<usize> = None;

    let mut i = 0usize;
    while i < tokens.len() {
        let tok = &tokens[i];

        // Track #[cfg(test)] blocks when include_tests == false
        if !include_tests {
            if matches!(tok.kind, TokenKind::Punct('#')) && is_cfg_test_attr(&tokens, i) {
                cfg_test_pending = true;
            }

            if matches!(tok.kind, TokenKind::Punct('{')) {
                brace_depth += 1;
                if cfg_test_pending && in_cfg_test_depth.is_none() {
                    in_cfg_test_depth = Some(brace_depth);
                    cfg_test_pending = false;
                }
            } else if matches!(tok.kind, TokenKind::Punct('}')) {
                if in_cfg_test_depth == Some(brace_depth) {
                    in_cfg_test_depth = None;
                }
                brace_depth = brace_depth.saturating_sub(1);
            } else if matches!(tok.kind, TokenKind::Punct(';')) && cfg_test_pending {
                // `#[cfg(test)] mod tests;` external test file declaration
                cfg_test_pending = false;
            }

            if in_cfg_test_depth.is_some() {
                i += 1;
                continue;
            }
        }

        match &tok.kind {
            TokenKind::Ident(ident) if ident == "unsafe" => {
                // Only flag actual `unsafe {`, `unsafe fn`, `unsafe impl`, `unsafe trait`, `unsafe extern`
                let next_is_unsafe_construct = tokens.get(i + 1).is_some_and(|nt| match &nt.kind {
                    TokenKind::Punct('{') => true,
                    TokenKind::Ident(w) => matches!(w.as_str(), "fn" | "impl" | "trait" | "extern"),
                    _ => false,
                });
                if next_is_unsafe_construct {
                    findings.push(HygieneFinding {
                        file: file_label.to_string(),
                        line: tok.line,
                        col: tok.col,
                        kind: "unsafe_code".to_string(),
                        severity: "error".to_string(),
                        snippet: "unsafe".to_string(),
                        hint: "Eliminate unsafe code and add `#![forbid(unsafe_code)]` at the crate root.".to_string(),
                    });
                }
            }
            TokenKind::Punct('.') => {
                if let Some(Token {
                    kind: TokenKind::Ident(method),
                    line,
                    col,
                }) = tokens.get(i + 1)
                {
                    let followed_by_call = tokens
                        .get(i + 2)
                        .is_some_and(|t| matches!(t.kind, TokenKind::Punct('(')));
                    if followed_by_call {
                        match method.as_str() {
                            "unwrap" | "expect" | "unwrap_unchecked" => {
                                findings.push(HygieneFinding {
                                    file: file_label.to_string(),
                                    line: *line,
                                    col: *col,
                                    kind: "unwrap_or_expect".to_string(),
                                    severity: "error".to_string(),
                                    snippet: format!(".{method}()"),
                                    hint: "Propagate errors with `?`, `ok_or_else`, `unwrap_or_default`, or explicit `match`/`if let`.".to_string(),
                                });
                            }
                            "clone" => {
                                findings.push(HygieneFinding {
                                    file: file_label.to_string(),
                                    line: *line,
                                    col: *col,
                                    kind: "clone_call".to_string(),
                                    severity: "warn".to_string(),
                                    snippet: ".clone()".to_string(),
                                    hint: "Verify if `&T`, `Cow<T>`, or borrowing avoids heap allocation here.".to_string(),
                                });
                            }
                            _ => {}
                        }
                    }
                }
            }
            TokenKind::Ident(ident)
                if matches!(ident.as_str(), "panic" | "todo" | "unimplemented" | "dbg")
                    && tokens
                        .get(i + 1)
                        .is_some_and(|t| matches!(t.kind, TokenKind::Punct('!'))) =>
            {
                findings.push(HygieneFinding {
                    file: file_label.to_string(),
                    line: tok.line,
                    col: tok.col,
                    kind: "panic_macro".to_string(),
                    severity: "warn".to_string(),
                    snippet: format!("{ident}!"),
                    hint:
                        "Return a `Result` error or remove debug/placeholder macros before release."
                            .to_string(),
                });
            }
            _ => {}
        }

        i += 1;
    }

    findings
}

fn is_cfg_test_attr(tokens: &[Token], hash_idx: usize) -> bool {
    // Matches `# [ cfg ( test ) ]` or `# [ test ]`
    let is_cfg_test = matches!(
        (
            tokens.get(hash_idx + 1).map(|t| &t.kind),
            tokens.get(hash_idx + 2).map(|t| &t.kind),
            tokens.get(hash_idx + 3).map(|t| &t.kind),
            tokens.get(hash_idx + 4).map(|t| &t.kind),
            tokens.get(hash_idx + 5).map(|t| &t.kind),
            tokens.get(hash_idx + 6).map(|t| &t.kind),
        ),
        (
            Some(TokenKind::Punct('[')),
            Some(TokenKind::Ident(cfg)),
            Some(TokenKind::Punct('(')),
            Some(TokenKind::Ident(test_kw)),
            Some(TokenKind::Punct(')')),
            Some(TokenKind::Punct(']')),
        ) if cfg == "cfg" && test_kw == "test"
    );
    let is_standalone_test = matches!(
        (
            tokens.get(hash_idx + 1).map(|t| &t.kind),
            tokens.get(hash_idx + 2).map(|t| &t.kind),
            tokens.get(hash_idx + 3).map(|t| &t.kind),
        ),
        (
            Some(TokenKind::Punct('[')),
            Some(TokenKind::Ident(test_kw)),
            Some(TokenKind::Punct(']')),
        ) if test_kw == "test"
    );
    is_cfg_test || is_standalone_test
}

fn tokenize_rust(src: &str) -> Vec<Token> {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut pos = 0usize;
    let mut line = 1usize;
    let mut col = 1usize;
    let mut out = Vec::new();

    while pos < len {
        let b = bytes[pos];

        if b == b'\n' {
            pos += 1;
            line += 1;
            col = 1;
            continue;
        }
        if matches!(b, b' ' | b'\t' | b'\r') {
            pos += 1;
            col += 1;
            continue;
        }

        // Line comment `// ...`
        if b == b'/' && pos + 1 < len && bytes[pos + 1] == b'/' {
            pos += 2;
            col += 2;
            while pos < len && bytes[pos] != b'\n' {
                pos += 1;
                col += 1;
            }
            continue;
        }

        // Nested block comment `/* ... */`
        if b == b'/' && pos + 1 < len && bytes[pos + 1] == b'*' {
            pos += 2;
            col += 2;
            let mut depth = 1usize;
            while pos < len && depth > 0 {
                if bytes[pos] == b'\n' {
                    pos += 1;
                    line += 1;
                    col = 1;
                } else if bytes[pos] == b'/' && pos + 1 < len && bytes[pos + 1] == b'*' {
                    depth += 1;
                    pos += 2;
                    col += 2;
                } else if bytes[pos] == b'*' && pos + 1 < len && bytes[pos + 1] == b'/' {
                    depth -= 1;
                    pos += 2;
                    col += 2;
                } else {
                    pos += 1;
                    col += 1;
                }
            }
            continue;
        }

        // Raw strings: `r"..."`, `r#"..."#`, `br#"..."#`, `cr#"..."#`
        if let Some(after_raw) = try_skip_raw_string(bytes, pos, &mut line, &mut col) {
            pos = after_raw;
            continue;
        }

        // Normal string or byte/C string `"..."` / `b"..."` / `c"..."`
        if b == b'"' || (matches!(b, b'b' | b'c') && pos + 1 < len && bytes[pos + 1] == b'"') {
            if b != b'"' {
                pos += 1;
                col += 1;
            }
            pos += 1;
            col += 1;
            while pos < len {
                let c = bytes[pos];
                if c == b'\\' && pos + 1 < len {
                    if bytes[pos + 1] == b'\n' {
                        pos += 2;
                        line += 1;
                        col = 1;
                    } else {
                        pos += 2;
                        col += 2;
                    }
                } else if c == b'"' {
                    pos += 1;
                    col += 1;
                    break;
                } else if c == b'\n' {
                    pos += 1;
                    line += 1;
                    col = 1;
                } else {
                    pos += 1;
                    col += 1;
                }
            }
            continue;
        }

        // Char literal vs lifetime: `'a'`, `'\n'`, `'\x7f'`, `'\u{1234}'` vs `'a`
        if b == b'\'' {
            if let Some(after_char) = try_skip_char_literal(bytes, pos, &mut col) {
                pos = after_char;
                continue;
            }
            // Otherwise it is a lifetime quote; advance 1
            pos += 1;
            col += 1;
            continue;
        }

        // Identifier
        if is_ident_start(b) {
            let start = pos;
            let start_col = col;
            while pos < len && is_ident_continue(bytes[pos]) {
                pos += 1;
                col += 1;
            }
            if let Ok(word) = std::str::from_utf8(&bytes[start..pos]) {
                out.push(Token {
                    kind: TokenKind::Ident(word.to_string()),
                    line,
                    col: start_col,
                });
            }
            continue;
        }

        // Punctuation of interest
        if matches!(
            b,
            b'.' | b'(' | b')' | b'{' | b'}' | b'[' | b']' | b'#' | b'!' | b';'
        ) {
            out.push(Token {
                kind: TokenKind::Punct(b as char),
                line,
                col,
            });
        }
        pos += 1;
        col += 1;
    }

    out
}

fn try_skip_raw_string(
    bytes: &[u8],
    pos: usize,
    line: &mut usize,
    col: &mut usize,
) -> Option<usize> {
    let len = bytes.len();
    let mut p = pos;
    if matches!(bytes[p], b'b' | b'c') && p + 1 < len && bytes[p + 1] == b'r' {
        p += 2;
    } else if bytes[p] == b'r' {
        p += 1;
    } else {
        return None;
    }

    let mut hashes = 0usize;
    while p < len && bytes[p] == b'#' {
        hashes += 1;
        p += 1;
    }
    if p >= len || bytes[p] != b'"' {
        return None;
    }
    p += 1;
    *col += p - pos;

    while p < len {
        let c = bytes[p];
        if c == b'\n' {
            p += 1;
            *line += 1;
            *col = 1;
            continue;
        }
        if c == b'"' {
            let mut h = 0usize;
            while h < hashes && p + 1 + h < len && bytes[p + 1 + h] == b'#' {
                h += 1;
            }
            if h == hashes {
                let end = p + 1 + hashes;
                *col += 1 + hashes;
                return Some(end);
            }
        }
        p += 1;
        *col += 1;
    }

    Some(len)
}

fn try_skip_char_literal(bytes: &[u8], pos: usize, col: &mut usize) -> Option<usize> {
    let len = bytes.len();
    if pos + 2 >= len || bytes[pos] != b'\'' {
        return None;
    }
    if bytes[pos + 1] == b'\\' {
        // Escaped char literal: find closing `'` on same line within 12 bytes
        let mut p = pos + 2;
        while p < len && p < pos + 14 {
            if bytes[p] == b'\n' {
                return None;
            }
            if bytes[p] == b'\'' {
                *col += p + 1 - pos;
                return Some(p + 1);
            }
            p += 1;
        }
        None
    } else {
        // Single UTF-8 char followed immediately by `'`
        let rest = std::str::from_utf8(&bytes[pos + 1..]).ok()?;
        let ch = rest.chars().next()?;
        let close = pos + 1 + ch.len_utf8();
        if close < len && bytes[close] == b'\'' {
            *col += close + 1 - pos;
            Some(close + 1)
        } else {
            None
        }
    }
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_comments_strings_and_cfg_test_by_default() {
        let src = r##"
#![forbid(unsafe_code)]
// unsafe { foo.unwrap(); bar.clone(); }
/* nested /* unsafe { panic!("nope"); } */ still comment .unwrap() */
pub fn clean<'a>(s: &'a str) -> &'a str {
    let _note = "unsafe { x.unwrap(); y.clone(); }";
    let _raw = r#"unsafe fn fake() { z.expect("no"); }"#;
    let _ch = '\'';
    s
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_only() {
        let x: Option<i32> = Some(1);
        assert_eq!(x.unwrap(), 1);
    }
}
"##;
        let findings = scan_rust_source("src/lib.rs", src, false);
        assert!(findings.is_empty(), "expected 0 findings, got {findings:?}");

        let with_tests = scan_rust_source("src/lib.rs", src, true);
        assert_eq!(with_tests.len(), 1);
        assert_eq!(with_tests[0].kind, "unwrap_or_expect");
    }

    #[test]
    fn flags_real_unsafe_unwrap_clone_and_panic() {
        let src = r#"
pub fn bad(v: Option<String>) -> String {
    let s = v.unwrap();
    let c = s.clone();
    unsafe {
        if c.is_empty() {
            panic!("empty");
        }
    }
    c
}
"#;
        let findings = scan_rust_source("src/bad.rs", src, false);
        let kinds: Vec<&str> = findings.iter().map(|f| f.kind.as_str()).collect();
        assert_eq!(
            kinds,
            vec![
                "unwrap_or_expect",
                "clone_call",
                "unsafe_code",
                "panic_macro"
            ]
        );
    }

    #[test]
    fn normalizes_and_matches_custom_exclude_dirs() {
        let excludes = normalize_exclude_dirs(&[
            "gen/".to_string(),
            "./vendor\\proto/".to_string(),
            "gen".to_string(),
            "  ".to_string(),
        ]);
        assert_eq!(excludes, vec!["gen", "vendor/proto"]);

        let root = Path::new("crate_root");
        assert!(is_custom_excluded(
            root,
            &root.join("gen"),
            "gen",
            &excludes
        ));
        assert!(is_custom_excluded(
            root,
            &root.join("vendor").join("proto"),
            "proto",
            &excludes
        ));
        assert!(!is_custom_excluded(
            root,
            &root.join("src"),
            "src",
            &excludes
        ));
    }
}
