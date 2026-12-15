//! C ABI symbol spelling check over `crates/*/api/*.toml` descriptors.
//!
//! Enforces `acacia_<domain>_<operation>`, with any dimension attached to the
//! domain word as `<domain>2d_` / `<domain>3d_`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::Violation;

pub const RULE_ID: &str = "rust.c-abi-spelling";

/// Leading verbs that indicate `<operation>` was placed before `<domain>`.
const OPERATION_VERBS: &[&str] = &[
    "add",
    "begin",
    "clear",
    "create",
    "destroy",
    "end",
    "find",
    "free",
    "get",
    "has",
    "is",
    "list",
    "load",
    "poll",
    "pop",
    "push",
    "register",
    "remove",
    "reset",
    "set",
    "unload",
    "unregister",
];

/// A single C ABI function entry parsed from a descriptor TOML file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DescriptorSymbol {
    pub file: String,
    pub name: String,
}

/// Check every `crates/*/api/*.toml` descriptor under `root`.
pub fn check_workspace(root: &Path) -> Result<Vec<Violation>, String> {
    let files = collect_descriptor_files(root)?;
    let mut symbols = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let text = fs::read_to_string(&path).map_err(|error| format!("read {rel}: {error}"))?;
        let parsed = parse_descriptor_symbols(&rel, &text)?;
        symbols.extend(parsed);
    }
    Ok(check_symbols(&symbols))
}

/// Collect all `crates/*/api/*.toml` files in sorted order (flat scan matching
/// bindgen's `api_sources::descriptor_files`, skipping subdirectories such as
/// `api/timeline/`).
pub fn collect_descriptor_files(root: &Path) -> Result<Vec<PathBuf>, String> {
    let crates_dir = root.join("crates");
    let mut files = Vec::new();
    let entries = fs::read_dir(&crates_dir).map_err(|error| format!("read {}: {error}", crates_dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("read crates entry: {error}"))?;
        let api_dir = entry.path().join("api");
        if !api_dir.is_dir() {
            continue;
        }
        let api_entries = fs::read_dir(&api_dir).map_err(|error| format!("read {}: {error}", api_dir.display()))?;
        for api_entry in api_entries {
            let api_entry = api_entry.map_err(|error| format!("read api entry: {error}"))?;
            let path = api_entry.path();
            if path.is_file() && path.extension().is_some_and(|ext| ext == "toml") {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// Parse `[[functions]]` names from a single descriptor TOML document.
pub fn parse_descriptor_symbols(file: &str, toml_text: &str) -> Result<Vec<DescriptorSymbol>, String> {
    let value: toml::Value = toml::from_str(toml_text).map_err(|error| format!("parse {file}: {error}"))?;
    let mut symbols = Vec::new();
    if let Some(functions) = value.get("functions").and_then(toml::Value::as_array) {
        for func in functions {
            if let Some(name) = func.get("name").and_then(toml::Value::as_str) {
                symbols.push(DescriptorSymbol {
                    file: file.to_owned(),
                    name: name.to_owned(),
                });
            }
        }
    }
    Ok(symbols)
}

/// Check a set of C ABI symbols for spelling, dimension placement, and
/// 2D/3D symmetry violations.
pub fn check_symbols(symbols: &[DescriptorSymbol]) -> Vec<Violation> {
    let mut violations = Vec::new();

    // Index normalized `(domain, operation)` pairs from dimensioned symbols,
    // tracking whether `2d`, `3d`, or both exist. An unsuffixed twin when only
    // one dimension exists (e.g. `acacia_terrain_sample` beside
    // `acacia_terrain2d_sample` with no `terrain3d_sample`) is missing its
    // dimension suffix; when both 2D and 3D exist (e.g. `acacia_gizmos2d_clear`
    // and `acacia_gizmos3d_clear`), an unsuffixed `acacia_gizmos_clear` is the
    // shared operation across both dimensions.
    let mut suffixed_ops: BTreeMap<(String, String), (bool, bool)> = BTreeMap::new();
    for sym in symbols {
        if let Some(rest) = sym.name.strip_prefix("acacia_")
            && let Some((domain, dim, op)) = split_dimensioned_domain_and_op(rest)
        {
            let entry = suffixed_ops.entry((domain, op)).or_default();
            if dim == "2d" {
                entry.0 = true;
            } else {
                entry.1 = true;
            }
        }
    }

    for sym in symbols {
        check_single_symbol(sym, &suffixed_ops, &mut violations);
    }

    violations
}

fn check_single_symbol(
    sym: &DescriptorSymbol,
    suffixed_ops: &BTreeMap<(String, String), (bool, bool)>,
    out: &mut Vec<Violation>,
) {
    let name = &sym.name;
    let Some(rest) = name.strip_prefix("acacia_") else {
        out.push(Violation {
            rule: RULE_ID,
            location: sym.file.clone(),
            subject: name.clone(),
            message: "C ABI symbol must start with `acacia_`".to_owned(),
        });
        return;
    };

    if rest.is_empty()
        || name.ends_with('_')
        || name.contains("__")
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    {
        out.push(Violation {
            rule: RULE_ID,
            location: sym.file.clone(),
            subject: name.clone(),
            message: "C ABI symbol must be lowercase snake_case `acacia_<domain>_<operation>`".to_owned(),
        });
        return;
    }

    let parts: Vec<&str> = rest.split('_').collect();
    if parts.len() < 2 {
        out.push(Violation {
            rule: RULE_ID,
            location: sym.file.clone(),
            subject: name.clone(),
            message: "C ABI symbol must have both `<domain>` and `<operation>` segments".to_owned(),
        });
        return;
    }

    // 1. Separated `_2d` or `_3d` token anywhere in the symbol.
    if parts.iter().any(|part| *part == "2d" || *part == "3d") {
        out.push(Violation {
            rule: RULE_ID,
            location: sym.file.clone(),
            subject: name.clone(),
            message: "attach `2d`/`3d` directly to the domain word without a `_` separator".to_owned(),
        });
    }

    // 2. Operation verb placed directly after `acacia_` (operation before domain).
    if is_operation_verb(parts[0]) {
        out.push(Violation {
            rule: RULE_ID,
            location: sym.file.clone(),
            subject: name.clone(),
            message: format!(
                "operation verb `{}` precedes the domain; use `acacia_<domain>_<operation>`",
                parts[0]
            ),
        });
    }

    // 3. Dimension attached to the operation part (after an operation verb or at
    // the end of the symbol).
    let first_verb_idx = parts.iter().position(|part| is_operation_verb(part));
    for (idx, part) in parts.iter().enumerate() {
        let Some(base) = strip_dim_suffix(part) else {
            continue;
        };
        if base.is_empty() {
            continue;
        }
        let after_verb = first_verb_idx.is_some_and(|verb_idx| idx >= verb_idx);
        let is_last = idx + 1 == parts.len();
        if after_verb || is_last {
            out.push(Violation {
                rule: RULE_ID,
                location: sym.file.clone(),
                subject: name.clone(),
                message: format!(
                    "dimension suffix on `{part}` belongs on the domain word \
                     (`<domain>2d_`/`<domain>3d_`), not the operation"
                ),
            });
        }
    }

    // 4. Missing dimension suffix when only one sibling dimension defines the
    // same operation under `<domain>2d_<op>` or `<domain>3d_<op>`.
    let has_dim = parts
        .iter()
        .any(|part| *part == "2d" || *part == "3d" || strip_dim_suffix(part).is_some_and(|b| !b.is_empty()));
    if !has_dim {
        for split_len in 1..parts.len() {
            let candidate_domain = parts[..split_len].join("_");
            let candidate_op = parts[split_len..].join("_");
            if let Some(&(has_2d, has_3d)) = suffixed_ops.get(&(candidate_domain.clone(), candidate_op))
                && (has_2d ^ has_3d)
            {
                let missing = if has_2d { "3d" } else { "2d" };
                out.push(Violation {
                    rule: RULE_ID,
                    location: sym.file.clone(),
                    subject: name.clone(),
                    message: format!(
                        "operation has only one dimensioned twin under `{candidate_domain}`; \
                         add the missing `{missing}` suffix"
                    ),
                });
                break;
            }
        }
    }
}

fn is_operation_verb(token: &str) -> bool {
    OPERATION_VERBS.contains(&token)
}

fn strip_dim_suffix(token: &str) -> Option<&str> {
    token.strip_suffix("2d").or_else(|| token.strip_suffix("3d"))
}

fn split_dimensioned_domain_and_op(rest: &str) -> Option<(String, &'static str, String)> {
    let parts: Vec<&str> = rest.split('_').collect();
    let first_verb = parts.iter().position(|part| is_operation_verb(part));
    for (idx, part) in parts.iter().enumerate() {
        if first_verb.is_some_and(|verb_idx| idx >= verb_idx) {
            break;
        }
        if idx + 1 == parts.len() {
            break;
        }
        if let Some(base) = part.strip_suffix("2d")
            && !base.is_empty()
        {
            let mut domain_parts: Vec<&str> = parts[..idx].to_vec();
            domain_parts.push(base);
            let op = parts[idx + 1..].join("_");
            return Some((domain_parts.join("_"), "2d", op));
        }
        if let Some(base) = part.strip_suffix("3d")
            && !base.is_empty()
        {
            let mut domain_parts: Vec<&str> = parts[..idx].to_vec();
            domain_parts.push(base);
            let op = parts[idx + 1..].join("_");
            return Some((domain_parts.join("_"), "3d", op));
        }
    }
    None
}
