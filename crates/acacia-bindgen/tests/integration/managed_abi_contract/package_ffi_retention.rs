//! Package-FFI unmodeled export retention parser, as the parity gate reads it.
//!
//! `crates/acacia-runtime/src/package_ffi.rs` registers every enabled
//! `-ffi` package crate's `domain_ffi_exports!` table. Any symbol in those
//! tables that is not already modeled in `acacia-bindgen` descriptors is
//! inventoried here to verify parity with unmodeled managed P/Imports (such
//! as test fixtures and `InputTestHelpers`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// The macro a domain crate declares its export table with.
const DOMAIN_TABLE_MACRO: &str = "domain_ffi_exports!";
const RETAIN_CALL: &str = "retain_domain_ffi_exports();";

/// Registered package FFI crates whose non-test sources declare a
/// `domain_ffi_exports!` table without calling `retain_domain_ffi_exports();`.
pub(super) fn unretained_domain_ffi_export_crates(root: &Path) -> Result<Vec<String>, String> {
    let mut unretained = Vec::new();
    for (crate_ident, _) in registered_package_ffi_crates(root)? {
        let crate_name = crate_ident.replace('_', "-");
        let src_dir = root.join("crates").join(&crate_name).join("src");
        let mut declares_table = false;
        let mut calls_retain = false;
        for file in non_test_rust_sources(&src_dir)? {
            let source =
                fs::read_to_string(&file).map_err(|error| format!("cannot read {}: {error}", file.display()))?;
            let code = code_only(&source).map_err(|error| format!("{}: {error}", file.display()))?;
            declares_table |= code.contains(DOMAIN_TABLE_MACRO);
            calls_retain |= code.contains(RETAIN_CALL);
        }
        if declares_table && !calls_retain {
            unretained.push(crate_name);
        }
    }
    unretained.sort();
    unretained.dedup();
    Ok(unretained)
}

fn non_test_rust_sources(src_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let mut pending = vec![src_dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).map_err(|error| format!("cannot read {}: {error}", dir.display()))? {
            let entry = entry.map_err(|error| format!("cannot read entry in {}: {error}", dir.display()))?;
            let path = entry.path();
            let name = entry.file_name();
            if path.is_dir() {
                if name != "tests" {
                    pending.push(path);
                }
            } else if name != "tests.rs" && path.extension().is_some_and(|ext| ext == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

fn registered_package_ffi_crates(root: &Path) -> Result<Vec<(String, usize)>, String> {
    let package_ffi_path = root.join("crates/acacia-runtime/src/package_ffi.rs");
    let source = fs::read_to_string(&package_ffi_path).map_err(|error| {
        format!(
            "cannot read package FFI registry {}: {error}",
            package_ffi_path.display()
        )
    })?;
    let code = code_only(&source)?;
    let bytes = code.as_bytes();
    let needle = b"::register";
    let mut crates = Vec::new();
    let mut cursor = 0_usize;
    while let Some(offset) = find_bytes(&bytes[cursor..], needle) {
        let pos = cursor + offset;
        cursor = pos + needle.len();
        let mut after = cursor;
        while bytes.get(after).is_some_and(u8::is_ascii_whitespace) {
            after += 1;
        }
        if bytes.get(after) != Some(&b'(') {
            continue;
        }
        let Some(close) = matching_delimiter(bytes, after, b'(', b')') else {
            continue;
        };
        let mut semi = close + 1;
        while bytes.get(semi).is_some_and(u8::is_ascii_whitespace) {
            semi += 1;
        }
        if bytes.get(semi) != Some(&b';') {
            continue;
        }
        let mut start = pos;
        while start > 0 && is_identifier_byte(bytes[start - 1]) {
            start -= 1;
        }
        let crate_ident = &code[start..pos];
        if !crate_ident.starts_with("acacia_") || !crate_ident.ends_with("_ffi") {
            continue;
        }
        crates.push((crate_ident.to_owned(), line_number(bytes, start)));
    }
    Ok(crates)
}

pub(super) fn parse_package_ffi_unmodeled_exports(
    root: &Path,
    modeled: &BTreeMap<String, usize>,
    exports: &mut BTreeMap<String, Vec<usize>>,
) -> Result<(), String> {
    for (crate_ident, line) in registered_package_ffi_crates(root)? {
        for symbol in package_crate_domain_exports(root, &crate_ident)? {
            if !modeled.contains_key(&symbol) {
                exports.entry(symbol).or_default().push(line);
            }
        }
    }
    Ok(())
}

fn package_crate_domain_exports(root: &Path, module: &str) -> Result<Vec<String>, String> {
    let crate_dir = root.join("crates").join(module.replace('_', "-")).join("src");
    let exports_file = crate_dir.join("exports.rs");
    if crate_dir.join("lib.rs").is_file() && exports_file.is_file() {
        return read_exports_macro_chain(&exports_file, &crate_dir.join("exports"));
    }
    domain_table_exports(root, module)
}

fn read_exports_macro_chain(exports_file: &Path, exports_dir: &Path) -> Result<Vec<String>, String> {
    let mut files = vec![exports_file.to_path_buf()];
    if exports_dir.is_dir() {
        for entry in
            fs::read_dir(exports_dir).map_err(|error| format!("cannot read {}: {error}", exports_dir.display()))?
        {
            let path = entry
                .map_err(|error| format!("cannot read entry in {}: {error}", exports_dir.display()))?
                .path();
            if path.extension().is_some_and(|ext| ext == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    let mut collected = Vec::new();
    for file in files {
        let source = fs::read_to_string(&file).map_err(|error| format!("cannot read {}: {error}", file.display()))?;
        let code = code_only(&source)?;
        let bytes = code.as_bytes();
        let body = if let Some(offset) = find_bytes(bytes, DOMAIN_TABLE_MACRO.as_bytes()) {
            let list = find_bytes(&bytes[offset..], b"exports:")
                .map(|inner| offset + inner)
                .ok_or_else(|| format!("{}: {DOMAIN_TABLE_MACRO} missing exports:", file.display()))?;
            let open = bytes[list..]
                .iter()
                .position(|b| *b == b'[')
                .map(|i| list + i)
                .ok_or_else(|| format!("{}: missing [", file.display()))?;
            let close =
                matching_delimiter(bytes, open, b'[', b']').ok_or_else(|| format!("{}: missing ]", file.display()))?;
            &code[open + 1..close]
        } else if let Some(offset) = find_bytes(bytes, b"_exports!") {
            let open = bytes[offset..]
                .iter()
                .position(|b| *b == b'{')
                .map(|i| offset + i)
                .ok_or_else(|| format!("{}: missing {{", file.display()))?;
            let close =
                matching_delimiter(bytes, open, b'{', b'}').ok_or_else(|| format!("{}: missing }}", file.display()))?;
            &code[open + 1..close]
        } else {
            continue;
        };
        for raw in strip_attributes(body).split(',') {
            let entry = raw.trim();
            if entry.is_empty() || entry.starts_with('$') {
                continue;
            }
            let symbol = entry.rsplit("::").next().unwrap_or(entry).trim();
            if !is_identifier(symbol) || !symbol.starts_with("acacia_") {
                return Err(format!("{}: invalid export entry `{entry}`", file.display()));
            }
            collected.push(symbol.to_owned());
        }
    }
    Ok(collected)
}

/// The export names the `domain_ffi_exports!` table of `module` declares.
pub(super) fn domain_table_exports(root: &Path, module: &str) -> Result<Vec<String>, String> {
    let path = domain_module_path(root, module)?;
    let source = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read domain table source {}: {error}", path.display()))?;
    domain_table_exports_in_source(&source).map_err(|error| format!("{}: {error}", path.display()))
}

fn domain_module_path(root: &Path, module: &str) -> Result<PathBuf, String> {
    let mut segments = module.split("::");
    let owner = segments
        .next()
        .filter(|segment| !segment.is_empty())
        .ok_or_else(|| format!("domain table path `{module}` names no crate"))?;
    let mut directory = root.join("crates").join(owner.replace('_', "-")).join("src");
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
    let close =
        matching_delimiter(bytes, open, b'[', b']').ok_or_else(|| "exports list has no closing bracket".to_owned())?;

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

fn matching_delimiter(bytes: &[u8], open: usize, left: u8, right: u8) -> Option<usize> {
    let mut depth = 0_usize;
    for (offset, byte) in bytes[open..].iter().enumerate() {
        match byte {
            byte if *byte == left => depth += 1,
            byte if *byte == right => {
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
            match matching_delimiter(bytes, index + 1, b'[', b']') {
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
/// address the same line of the original.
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
    String::from_utf8(code).map_err(|error| format!("package FFI retention source is not UTF-8: {error}"))
}

fn blank(region: &[u8], code: &mut Vec<u8>) {
    for byte in region {
        code.push(if *byte == b'\n' { b'\n' } else { b' ' });
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|window| window == needle)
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
    bytes[..offset].iter().filter(|byte| **byte == b'\n').count() + 1
}

#[cfg(test)]
#[path = "package_ffi_retention_tests.rs"]
mod tests;
