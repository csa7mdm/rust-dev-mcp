//! Binary & WASM Size Bloat Diff Guard (`rust_bloat_diff`).
//!
//! Pure-Rust (`std` only, `#![forbid(unsafe_code)]`) size measurement and regression guard
//! modeled on `maqam-proof`. Detects binary format (WASM, PE, ELF, Mach-O), parses WASM and PE
//! sections natively with zero external crates, compares against a baseline file or byte budget,
//! and emits deterministic PASS/WARN/FAIL bloat verdicts.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::json::JsonValue;

#[derive(Debug, Clone, Default)]
pub struct BloatDiffRequest {
    pub current_path: String,
    pub baseline_path: Option<String>,
    pub baseline_bytes: Option<u64>,
    pub max_bytes: Option<u64>,
    pub max_growth_bytes: Option<i64>,
    pub max_growth_pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionSize {
    pub name: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionDiff {
    pub name: String,
    pub baseline_bytes: u64,
    pub current_bytes: u64,
    pub delta_bytes: i64,
}

#[derive(Debug, Clone)]
pub struct BloatDiffReport {
    pub verdict: String,
    pub format: String,
    pub current_path: String,
    pub current_bytes: u64,
    pub current_kb: f64,
    pub baseline_bytes: Option<u64>,
    pub delta_bytes: Option<i64>,
    pub delta_pct: Option<f64>,
    pub max_bytes: Option<u64>,
    pub budget_exceeded: bool,
    pub growth_exceeded: bool,
    pub sections: Vec<SectionSize>,
    pub section_diffs: Vec<SectionDiff>,
    pub reasons: Vec<String>,
    pub hints: Vec<String>,
}

impl BloatDiffReport {
    pub fn to_json(&self) -> JsonValue {
        let sec_vals: Vec<JsonValue> = self
            .sections
            .iter()
            .map(|s| {
                JsonValue::object(vec![
                    ("name", JsonValue::str_val(&s.name)),
                    ("bytes", JsonValue::Int(s.bytes as i64)),
                ])
            })
            .collect();

        let diff_vals: Vec<JsonValue> = self
            .section_diffs
            .iter()
            .map(|d| {
                JsonValue::object(vec![
                    ("name", JsonValue::str_val(&d.name)),
                    ("baseline_bytes", JsonValue::Int(d.baseline_bytes as i64)),
                    ("current_bytes", JsonValue::Int(d.current_bytes as i64)),
                    ("delta_bytes", JsonValue::Int(d.delta_bytes)),
                ])
            })
            .collect();

        JsonValue::object(vec![
            ("verdict", JsonValue::str_val(&self.verdict)),
            ("format", JsonValue::str_val(&self.format)),
            ("current_path", JsonValue::str_val(&self.current_path)),
            ("current_bytes", JsonValue::Int(self.current_bytes as i64)),
            (
                "current_kb",
                JsonValue::Float((self.current_kb * 10.0).round() / 10.0),
            ),
            (
                "baseline_bytes",
                self.baseline_bytes
                    .map(|v| JsonValue::Int(v as i64))
                    .unwrap_or(JsonValue::Null),
            ),
            (
                "delta_bytes",
                self.delta_bytes
                    .map(JsonValue::Int)
                    .unwrap_or(JsonValue::Null),
            ),
            (
                "delta_pct",
                self.delta_pct
                    .map(|v| JsonValue::Float((v * 100.0).round() / 100.0))
                    .unwrap_or(JsonValue::Null),
            ),
            (
                "max_bytes",
                self.max_bytes
                    .map(|v| JsonValue::Int(v as i64))
                    .unwrap_or(JsonValue::Null),
            ),
            ("budget_exceeded", JsonValue::Bool(self.budget_exceeded)),
            ("growth_exceeded", JsonValue::Bool(self.growth_exceeded)),
            ("sections", JsonValue::array(sec_vals)),
            ("section_diffs", JsonValue::array(diff_vals)),
            (
                "reasons",
                JsonValue::array(self.reasons.iter().map(JsonValue::str_val).collect()),
            ),
            (
                "hints",
                JsonValue::array(self.hints.iter().map(JsonValue::str_val).collect()),
            ),
        ])
    }
}

pub fn run_bloat_diff(req: &BloatDiffRequest) -> Result<BloatDiffReport, String> {
    let cur_raw = req.current_path.trim();
    if cur_raw.is_empty() {
        return Err("current_path must not be empty".to_string());
    }
    let cur_path = Path::new(cur_raw);
    if !cur_path.is_file() {
        return Err(format!(
            "current artifact not found: {}",
            cur_path.display()
        ));
    }

    let cur_data =
        fs::read(cur_path).map_err(|e| format!("failed to read {}: {e}", cur_path.display()))?;
    let current_bytes = cur_data.len() as u64;
    let format = detect_binary_format(&cur_data);
    let sections = parse_sections(&cur_data, format);

    let (baseline_bytes, baseline_sections) = if let Some(base_raw) = &req.baseline_path {
        let base_path = Path::new(base_raw.trim());
        if !base_path.is_file() {
            return Err(format!(
                "baseline artifact not found: {}",
                base_path.display()
            ));
        }
        let base_data = fs::read(base_path)
            .map_err(|e| format!("failed to read {}: {e}", base_path.display()))?;
        let base_fmt = detect_binary_format(&base_data);
        let base_secs = parse_sections(&base_data, base_fmt);
        (Some(base_data.len() as u64), Some(base_secs))
    } else {
        (req.baseline_bytes, None)
    };

    let (delta_bytes, delta_pct) = match baseline_bytes {
        Some(base) => {
            let delta = (current_bytes as i128 - base as i128) as i64;
            let pct = if base > 0 {
                (delta as f64 / base as f64) * 100.0
            } else if current_bytes > 0 {
                100.0
            } else {
                0.0
            };
            (Some(delta), Some(pct))
        }
        None => (None, None),
    };

    let section_diffs = match baseline_sections {
        Some(base_secs) if !base_secs.is_empty() || !sections.is_empty() => {
            diff_sections(&base_secs, &sections)
        }
        _ => Vec::new(),
    };

    let mut reasons = Vec::new();
    let mut budget_exceeded = false;
    let mut growth_exceeded = false;

    if let Some(max_b) = req.max_bytes {
        if current_bytes > max_b {
            budget_exceeded = true;
            reasons.push(format!(
                "Artifact size ({current_bytes} B) exceeds max_bytes budget ({max_b} B)."
            ));
        }
    }

    if let (Some(delta), Some(pct)) = (delta_bytes, delta_pct) {
        if let Some(max_g_bytes) = req.max_growth_bytes {
            if delta > max_g_bytes {
                growth_exceeded = true;
                reasons.push(format!(
                    "Size grew by +{delta} B, exceeding max_growth_bytes (+{max_g_bytes} B)."
                ));
            }
        }
        let pct_limit = req.max_growth_pct.or_else(|| {
            if req.max_growth_bytes.is_none() {
                Some(5.0)
            } else {
                None
            }
        });
        if let Some(limit) = pct_limit {
            if pct > limit {
                growth_exceeded = true;
                reasons.push(format!(
                    "Size grew by +{pct:.2}%, exceeding max_growth_pct (+{limit:.2}%)."
                ));
            }
        }
    }

    let verdict = if budget_exceeded || growth_exceeded {
        "FAIL".to_string()
    } else if delta_bytes.is_some_and(|d| d > 0) {
        "WARN".to_string()
    } else {
        "PASS".to_string()
    };

    let mut hints = Vec::new();
    if verdict != "PASS" {
        hints.push(
            "Verify `[profile.release]` uses `opt-level = \"z\"`, `lto = true`, `codegen-units = 1`, `strip = true`, `panic = \"abort\"`.".to_string(),
        );
        if format == "WASM" {
            hints.push(
                "Run `wasm-opt -Oz --strip-debug` and inspect `custom`/`code` sections for debug names or monomorphized generics.".to_string(),
            );
        } else {
            hints.push(
                "Audit newly added dependencies or generic monomorphization (`cargo tree --duplicates`).".to_string(),
            );
        }
    }

    Ok(BloatDiffReport {
        verdict,
        format: format.to_string(),
        current_path: cur_raw.replace('\\', "/"),
        current_bytes,
        current_kb: current_bytes as f64 / 1024.0,
        baseline_bytes,
        delta_bytes,
        delta_pct,
        max_bytes: req.max_bytes,
        budget_exceeded,
        growth_exceeded,
        sections,
        section_diffs,
        reasons,
        hints,
    })
}

pub fn detect_binary_format(data: &[u8]) -> &'static str {
    if data.len() >= 4 && &data[0..4] == b"\0asm" {
        return "WASM";
    }
    if data.len() >= 2 && &data[0..2] == b"MZ" {
        return "PE";
    }
    if data.len() >= 4 && &data[0..4] == b"\x7fELF" {
        return "ELF";
    }
    if data.len() >= 4
        && matches!(
            &data[0..4],
            b"\xcf\xfa\xed\xfe" | b"\xfe\xed\xfa\xcf" | b"\xce\xfa\xed\xfe" | b"\xca\xfe\xba\xbe"
        )
    {
        return "Mach-O";
    }
    if data.len() >= 8 && &data[0..8] == b"!<arch>\n" {
        return "Archive";
    }
    "Unknown"
}

fn parse_sections(data: &[u8], format: &str) -> Vec<SectionSize> {
    let mut secs = match format {
        "WASM" => parse_wasm_sections(data),
        "PE" => parse_pe_sections(data),
        _ => Vec::new(),
    };
    secs.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    secs.truncate(12);
    secs
}

pub fn parse_wasm_sections(data: &[u8]) -> Vec<SectionSize> {
    if data.len() < 8 || &data[0..4] != b"\0asm" {
        return Vec::new();
    }
    let mut totals: BTreeMap<String, u64> = BTreeMap::new();
    let mut pos = 8usize;

    while pos < data.len() {
        let sec_id = data[pos];
        pos += 1;
        let Some((sec_len, next_pos)) = read_leb128_u32(data, pos) else {
            break;
        };
        pos = next_pos;
        let sec_len_usize = sec_len as usize;
        if pos.saturating_add(sec_len_usize) > data.len() {
            break;
        }
        let sec_name = if sec_id == 0 {
            parse_wasm_custom_name(&data[pos..pos + sec_len_usize])
                .map(|n| format!("custom:{n}"))
                .unwrap_or_else(|| "custom".to_string())
        } else {
            wasm_section_name(sec_id).to_string()
        };
        *totals.entry(sec_name).or_insert(0) += u64::from(sec_len);
        pos += sec_len_usize;
    }

    totals
        .into_iter()
        .map(|(name, bytes)| SectionSize { name, bytes })
        .collect()
}

fn read_leb128_u32(data: &[u8], mut pos: usize) -> Option<(u32, usize)> {
    let mut result = 0u32;
    let mut shift = 0u32;
    for _ in 0..5 {
        let byte = *data.get(pos)?;
        pos += 1;
        result |= u32::from(byte & 0x7f) << shift;
        if (byte & 0x80) == 0 {
            return Some((result, pos));
        }
        shift += 7;
    }
    None
}

fn parse_wasm_custom_name(payload: &[u8]) -> Option<String> {
    let (name_len, start) = read_leb128_u32(payload, 0)?;
    let end = start.checked_add(name_len as usize)?;
    let slice = payload.get(start..end)?;
    let s = std::str::from_utf8(slice).ok()?;
    if s.is_empty() || s.len() > 48 {
        None
    } else {
        Some(s.to_string())
    }
}

fn wasm_section_name(id: u8) -> &'static str {
    match id {
        1 => "type",
        2 => "import",
        3 => "function",
        4 => "table",
        5 => "memory",
        6 => "global",
        7 => "export",
        8 => "start",
        9 => "element",
        10 => "code",
        11 => "data",
        12 => "data_count",
        _ => "unknown",
    }
}

pub fn parse_pe_sections(data: &[u8]) -> Vec<SectionSize> {
    if data.len() < 0x40 || &data[0..2] != b"MZ" {
        return Vec::new();
    }
    let Some(pe_off_bytes) = data.get(0x3c..0x40) else {
        return Vec::new();
    };
    let pe_off = u32::from_le_bytes([
        pe_off_bytes[0],
        pe_off_bytes[1],
        pe_off_bytes[2],
        pe_off_bytes[3],
    ]) as usize;

    let Some(sig) = data.get(pe_off..pe_off + 4) else {
        return Vec::new();
    };
    if sig != b"PE\0\0" {
        return Vec::new();
    }

    let coff_start = pe_off + 4;
    let Some(coff) = data.get(coff_start..coff_start + 20) else {
        return Vec::new();
    };
    let num_sections = u16::from_le_bytes([coff[2], coff[3]]) as usize;
    let opt_hdr_size = u16::from_le_bytes([coff[16], coff[17]]) as usize;

    let sec_table = coff_start + 20 + opt_hdr_size;
    let mut totals: BTreeMap<String, u64> = BTreeMap::new();
    for idx in 0..num_sections.min(64) {
        let entry_off = sec_table + idx * 40;
        let Some(entry) = data.get(entry_off..entry_off + 40) else {
            break;
        };
        let raw_name = &entry[0..8];
        let end = raw_name.iter().position(|&b| b == 0).unwrap_or(8);
        let name = String::from_utf8_lossy(&raw_name[..end]).trim().to_string();
        let raw_size = u32::from_le_bytes([entry[16], entry[17], entry[18], entry[19]]);
        if !name.is_empty() && raw_size > 0 {
            *totals.entry(name).or_insert(0) += u64::from(raw_size);
        }
    }

    totals
        .into_iter()
        .map(|(name, bytes)| SectionSize { name, bytes })
        .collect()
}

fn diff_sections(base: &[SectionSize], curr: &[SectionSize]) -> Vec<SectionDiff> {
    let mut map: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    for s in base {
        map.entry(s.name.as_str()).or_insert((0, 0)).0 += s.bytes;
    }
    for s in curr {
        map.entry(s.name.as_str()).or_insert((0, 0)).1 += s.bytes;
    }
    let mut diffs: Vec<SectionDiff> = map
        .into_iter()
        .map(|(name, (b, c))| SectionDiff {
            name: name.to_string(),
            baseline_bytes: b,
            current_bytes: c,
            delta_bytes: (c as i128 - b as i128) as i64,
        })
        .filter(|d| d.delta_bytes != 0)
        .collect();
    diffs.sort_by(|a, b| {
        b.delta_bytes
            .abs()
            .cmp(&a.delta_bytes.abs())
            .then_with(|| a.name.cmp(&b.name))
    });
    diffs.truncate(10);
    diffs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_wasm(code_payload_len: u8, include_custom_name: bool) -> Vec<u8> {
        let mut bytes = vec![0x00, b'a', b's', b'm', 0x01, 0x00, 0x00, 0x00];
        // code section (id=10)
        bytes.push(10);
        bytes.push(code_payload_len);
        bytes.extend(std::iter::repeat(0x01).take(code_payload_len as usize));
        if include_custom_name {
            // custom section (id=0): name="name" (len 4) + 6 bytes
            bytes.push(0);
            bytes.push(11);
            bytes.push(4);
            bytes.extend_from_slice(b"name");
            bytes.extend(std::iter::repeat(0xaa).take(6));
        }
        bytes
    }

    #[test]
    fn parses_wasm_sections_and_computes_section_diffs() {
        let base = sample_wasm(20, false);
        let curr = sample_wasm(40, true);
        assert_eq!(detect_binary_format(&curr), "WASM");
        let base_secs = parse_wasm_sections(&base);
        let curr_secs = parse_wasm_sections(&curr);
        assert_eq!(base_secs.len(), 1);
        assert_eq!(base_secs[0].name, "code");
        assert_eq!(base_secs[0].bytes, 20);

        let diffs = diff_sections(&base_secs, &curr_secs);
        assert_eq!(diffs.len(), 2);
        assert_eq!(diffs[0].name, "code");
        assert_eq!(diffs[0].delta_bytes, 20);
        assert_eq!(diffs[1].name, "custom:name");
        assert_eq!(diffs[1].delta_bytes, 11);
    }

    #[test]
    fn detects_common_binary_magics() {
        assert_eq!(detect_binary_format(b"\x7fELF\x02"), "ELF");
        assert_eq!(detect_binary_format(b"MZ\x90\x00"), "PE");
        assert_eq!(detect_binary_format(b"\xcf\xfa\xed\xfe"), "Mach-O");
        assert_eq!(detect_binary_format(b"!<arch>\n"), "Archive");
    }
}
