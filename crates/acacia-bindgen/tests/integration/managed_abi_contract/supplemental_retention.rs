//! The hand-written half of FFI export retention, as the parity gate reads it.
//!
//! `acacia-runtime`'s `ffi_exports/supplemental.rs` retains by hand every
//! export the API descriptors do not generate retention for. Two forms count
//! as retention here, and the last path segment decides which:
//!
//! - `retain!(acacia_http::ffi::acacia_http_server_start);` retains one
//!   export. The last segment is the C symbol and must be `acacia_*`.
//! - `retain!(acacia_tween_ffi::retain_domain_ffi_exports);` retains a whole
//!   domain table through the entry point `domain_ffi_exports!` emits under
//!   that fixed name. The last segment is the entry point rather than a
//!   symbol, so the exports are read from the owning crate's table and every
//!   one of them is attributed to that line.
//!
//! Only text the compiler sees is retention. Comments and string literals are
//! blanked before the scan -- the registration contract documents the domain
//! form in prose, so a copy of that prose in a comment must not be mistaken
//! for a live retention of the whole table -- and `retain!` is only a marker
//! when no identifier character precedes it, so `some_other_retain!` is a
//! different macro rather than this one.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// The macro invocation `acacia-runtime` retains an export path with.
const RETAIN_MARKER: &str = "retain!";

/// The entry point `domain_ffi_exports!` emits under a fixed name.
const DOMAIN_ENTRY_POINT: &str = "retain_domain_ffi_exports";

/// The macro a domain crate declares its export table with.
const DOMAIN_TABLE_MACRO: &str = "domain_ffi_exports!";

/// Every symbol the supplemental source retains, with the lines retaining it.
///
/// `domain_table` resolves a domain module path such as `acacia_tween_ffi`
/// to the export names its table declares.
pub(super) fn parse_supplemental_retention(
    source: &str,
    domain_table: &dyn Fn(&str) -> Result<Vec<String>, String>,
) -> Result<BTreeMap<String, Vec<usize>>, String> {
    let code = code_only(source)?;
    let bytes = code.as_bytes();
    let mut symbols = BTreeMap::<String, Vec<usize>>::new();
    let mut invocations = 0_usize;
    let mut cursor = 0_usize;
    while let Some(start) = next_retain_marker(bytes, cursor) {
        invocations += 1;
        let line = line_number(bytes, start);
        let mut open = start + RETAIN_MARKER.len();
        while bytes.get(open).is_some_and(u8::is_ascii_whitespace) {
            open += 1;
        }
        if bytes.get(open) != Some(&b'(') {
            return Err(format!("line {line} has retain! without an argument list"));
        }
        let Some(close) = bytes[open + 1..]
            .iter()
            .position(|byte| *byte == b')')
            .map(|offset| open + 1 + offset)
        else {
            return Err(format!("line {line} has unterminated retain! invocation"));
        };
        let mut semicolon = close + 1;
        while bytes.get(semicolon).is_some_and(u8::is_ascii_whitespace) {
            semicolon += 1;
        }
        if bytes.get(semicolon) != Some(&b';') {
            return Err(format!("line {line} retain! invocation has no semicolon"));
        }

        let path = code[open + 1..close]
            .chars()
            .filter(|character| !character.is_ascii_whitespace())
            .collect::<String>();
        validate_rust_symbol_path(&path).map_err(|error| format!("line {line}: {error}"))?;
        for symbol in
            retained_symbols(&path, domain_table).map_err(|error| format!("line {line} {error}"))?
        {
            symbols.entry(symbol).or_default().push(line);
        }
        cursor = semicolon + 1;
    }

    let markers = retain_marker_count(bytes);
    if invocations != markers {
        return Err(format!(
            "found {markers} retain! markers but parsed {invocations} invocations"
        ));
    }
    if symbols.is_empty() {
        return Err("supplemental retention source has no retain! invocations".to_owned());
    }
    Ok(symbols)
}

/// The exports one retained path stands for: the symbol itself, or every
/// export of the domain table its entry point retains.
fn retained_symbols(
    path: &str,
    domain_table: &dyn Fn(&str) -> Result<Vec<String>, String>,
) -> Result<Vec<String>, String> {
    let (module, last) = path
        .rsplit_once("::")
        .expect("a validated path has at least two components");
    if last != DOMAIN_ENTRY_POINT {
        if !last.starts_with("acacia_") {
            return Err(format!("retains non-Acacia symbol {last}"));
        }
        return Ok(vec![last.to_owned()]);
    }

    let owner = module
        .split("::")
        .next()
        .expect("a validated path has a leading crate");
    if !owner.starts_with("acacia_") {
        return Err(format!(
            "retains the domain table of non-Acacia crate {owner}"
        ));
    }
    let exports = domain_table(module)?;
    if exports.is_empty() {
        return Err(format!("retains empty domain table {module}"));
    }
    for export in &exports {
        if !export.starts_with("acacia_") {
            return Err(format!(
                "retains domain table {module} exporting non-Acacia symbol {export}"
            ));
        }
    }
    Ok(exports)
}

/// The export names the `domain_ffi_exports!` table of `module` declares.
///
/// `module` is a Rust module path rooted at a crate, as it appears in the
/// supplemental source: `acacia_tween_ffi` resolves to
/// `crates/acacia-tween-ffi/src/lib.rs`.
pub(super) fn domain_table_exports(root: &Path, module: &str) -> Result<Vec<String>, String> {
    let path = domain_module_path(root, module)?;
    let source = fs::read_to_string(&path).map_err(|error| {
        format!(
            "cannot read domain table source {}: {error}",
            path.display()
        )
    })?;
    domain_table_exports_in_source(&source).map_err(|error| format!("{}: {error}", path.display()))
}

fn domain_module_path(root: &Path, module: &str) -> Result<PathBuf, String> {
    let mut segments = module.split("::");
    let owner = segments
        .next()
        .filter(|segment| !segment.is_empty())
        .ok_or_else(|| format!("domain table path `{module}` names no crate"))?;
    let mut directory = root
        .join("crates")
        .join(owner.replace('_', "-"))
        .join("src");
    let modules = segments.collect::<Vec<_>>();
    let Some((leaf, parents)) = modules.split_last() else {
        return Ok(directory.join("lib.rs"));
    };
    for parent in parents {
        directory.push(parent);
    }
    let file = directory.join(format!("{leaf}.rs"));
    if file.is_file() {
        return Ok(file);
    }
    let nested = directory.join(leaf).join("mod.rs");
    if nested.is_file() {
        return Ok(nested);
    }
    Err(format!(
        "domain table module `{module}` has no source at {} or {}",
        file.display(),
        nested.display()
    ))
}

fn domain_table_exports_in_source(source: &str) -> Result<Vec<String>, String> {
    let code = code_only(source)?;
    let bytes = code.as_bytes();
    let table = find_bytes(bytes, DOMAIN_TABLE_MACRO.as_bytes())
        .ok_or_else(|| format!("source declares no {DOMAIN_TABLE_MACRO} table"))?;
    let list = find_bytes(&bytes[table..], b"exports:")
        .map(|offset| table + offset)
        .ok_or_else(|| format!("{DOMAIN_TABLE_MACRO} table declares no exports list"))?;
    let open = bytes[list..]
        .iter()
        .position(|byte| *byte == b'[')
        .map(|offset| list + offset)
        .ok_or_else(|| "exports list has no opening bracket".to_owned())?;
    let close = matching_bracket(bytes, open)
        .ok_or_else(|| "exports list has no closing bracket".to_owned())?;

    let mut exports = Vec::new();
    for entry in strip_attributes(&code[open + 1..close]).split(',') {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        if !is_identifier(entry) {
            return Err(format!("exports list has non-identifier entry `{entry}`"));
        }
        exports.push(entry.to_owned());
    }
    Ok(exports)
}

/// The offset of the `]` closing the `[` at `open`.
fn matching_bracket(bytes: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0_usize;
    for (offset, byte) in bytes[open..].iter().enumerate() {
        match byte {
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + offset);
                }
            }
            _ => {}
        }
    }
    None
}

/// The exports list without the `#[...]` attributes individual entries carry.
fn strip_attributes(list: &str) -> String {
    let bytes = list.as_bytes();
    let mut stripped = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'#' && bytes.get(index + 1) == Some(&b'[') {
            match matching_bracket(bytes, index + 1) {
                Some(close) => index = close + 1,
                None => break,
            }
            continue;
        }
        stripped.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&stripped).into_owned()
}

/// `source` with every comment and string literal blanked.
///
/// Byte offsets and line breaks are preserved, so offsets into the result
/// address the same line of the original. Blanking rather than deleting is
/// what keeps the reported line numbers honest.
fn code_only(source: &str) -> Result<String, String> {
    let bytes = source.as_bytes();
    let mut code = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'/') {
            while index < bytes.len() && bytes[index] != b'\n' {
                code.push(b' ');
                index += 1;
            }
            continue;
        }
        if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'*') {
            let Some(end) = find_bytes(&bytes[index + 2..], b"*/") else {
                return Err(format!(
                    "line {} has an unterminated block comment",
                    line_number(bytes, index)
                ));
            };
            let stop = index + 2 + end + 2;
            blank(&bytes[index..stop], &mut code);
            index = stop;
            continue;
        }
        if bytes[index] == b'"' {
            let start = index;
            let mut scan = index + 1;
            let mut terminated = false;
            while scan < bytes.len() {
                match bytes[scan] {
                    b'\\' => scan += 2,
                    b'"' => {
                        scan += 1;
                        terminated = true;
                        break;
                    }
                    _ => scan += 1,
                }
            }
            if !terminated {
                return Err(format!(
                    "line {} has an unterminated string literal",
                    line_number(bytes, start)
                ));
            }
            blank(&bytes[start..scan], &mut code);
            index = scan;
            continue;
        }
        code.push(bytes[index]);
        index += 1;
    }
    String::from_utf8(code)
        .map_err(|error| format!("supplemental retention source is not UTF-8: {error}"))
}

fn blank(region: &[u8], code: &mut Vec<u8>) {
    for byte in region {
        code.push(if *byte == b'\n' { b'\n' } else { b' ' });
    }
}

/// The next `retain!` marker at or after `from` that stands on its own.
fn next_retain_marker(bytes: &[u8], from: usize) -> Option<usize> {
    let mut index = from;
    loop {
        let offset = find_bytes(bytes.get(index..)?, RETAIN_MARKER.as_bytes())?;
        let start = index + offset;
        index = start + RETAIN_MARKER.len();
        if start == 0 || !is_identifier_byte(bytes[start - 1]) {
            return Some(start);
        }
    }
}

fn retain_marker_count(bytes: &[u8]) -> usize {
    let mut count = 0;
    let mut cursor = 0;
    while let Some(start) = next_retain_marker(bytes, cursor) {
        count += 1;
        cursor = start + RETAIN_MARKER.len();
    }
    count
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn validate_rust_symbol_path(path: &str) -> Result<(), String> {
    let components = path.split("::").collect::<Vec<_>>();
    if components.len() < 2 || !components.iter().all(|component| is_identifier(component)) {
        return Err(format!("invalid retained Rust symbol path `{path}`"));
    }
    Ok(())
}

fn is_identifier(value: &str) -> bool {
    let mut characters = value.chars();
    characters
        .next()
        .is_some_and(|character| character.is_ascii_alphabetic() || character == '_')
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
}

fn is_identifier_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn line_number(bytes: &[u8], offset: usize) -> usize {
    bytes[..offset]
        .iter()
        .filter(|byte| **byte == b'\n')
        .count()
        + 1
}

#[cfg(test)]
#[path = "supplemental_retention_tests.rs"]
mod tests;
