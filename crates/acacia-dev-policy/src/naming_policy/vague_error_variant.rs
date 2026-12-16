//! Check that Rust error enums do not define vague catch-all variant names.
//!
//! Any `enum` whose name ends in `Error` or that implements `std::error::Error`
//! (via `impl ... Error for T` or `#[derive(thiserror::Error)]`) must not
//! declare any variant in `VAGUE_VARIANT_NAMES`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use acacia_dev_support::git_source_files;
use syn::visit::{self, Visit};
use syn::{Attribute, File, ItemEnum, ItemImpl, Type};

use super::Violation;

pub const RULE_ID: &str = "rust.vague-error-variant";

pub const VAGUE_VARIANT_NAMES: &[&str] = &[
    "Call",
    "CommandFailed",
    "Editor",
    "Error",
    "Failed",
    "Invoke",
    "Load",
    "Lookup",
    "Managed",
    "Message",
    "Other",
    "Refused",
    "Rust",
    "Source",
];

/// Check every tracked Rust source file under `crates/` for vague error enum
/// variants.
pub fn check_workspace(root: &Path) -> Result<Vec<Violation>, String> {
    let files = git_source_files::enumerate(
        root,
        ["--", "crates/*.rs", "crates/**/*.rs"],
        "list Rust source files",
        "git returned a non-UTF-8 Rust source path",
        |command| command.output(),
        Some,
    )
    .map_err(|error| error.to_string())?;

    let mut by_crate: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for rel in files {
        let path = root.join(&rel);
        let Ok(source) = fs::read_to_string(&path) else {
            continue;
        };
        if !source.contains("enum ") && !source.contains("Error") {
            continue;
        }
        let crate_key = crate_dir_key(&rel);
        by_crate.entry(crate_key).or_default().push((rel, source));
    }

    let mut violations = Vec::new();
    for sources in by_crate.values() {
        violations.extend(check_crate_sources(sources));
    }
    Ok(violations)
}

/// Check a single crate's `(file_path, source_text)` pairs.
pub fn check_crate_sources(sources: &[(String, String)]) -> Vec<Violation> {
    let mut parsed_files: Vec<(&str, File)> = Vec::new();
    let mut error_impl_types: BTreeSet<String> = BTreeSet::new();

    for (file, source) in sources {
        let Ok(parsed) = syn::parse_file(source) else {
            continue;
        };
        let mut impl_collector = ErrorImplCollector {
            types: &mut error_impl_types,
        };
        impl_collector.visit_file(&parsed);
        parsed_files.push((file.as_str(), parsed));
    }

    let mut violations = Vec::new();
    for (file, parsed) in &parsed_files {
        let mut visitor = EnumVisitor {
            file,
            error_impl_types: &error_impl_types,
            violations: &mut violations,
        };
        visitor.visit_file(parsed);
    }
    violations
}

/// Convenience helper for checking a single Rust source file.
pub fn check_source(file: &str, source: &str) -> Vec<Violation> {
    check_crate_sources(&[(file.to_owned(), source.to_owned())])
}

fn crate_dir_key(rel_path: &str) -> String {
    let mut parts = rel_path.split('/');
    match (parts.next(), parts.next()) {
        (Some("crates"), Some(crate_dir)) => crate_dir.to_owned(),
        _ => String::new(),
    }
}

fn is_error_trait_path(path: &syn::Path) -> bool {
    let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
    match segs.as_slice() {
        [name] => name == "Error",
        [a, b] => a == "error" && b == "Error",
        [a, b, c] => (a == "std" || a == "core") && b == "error" && c == "Error",
        _ => false,
    }
}

fn self_type_ident(ty: &Type) -> Option<String> {
    if let Type::Path(type_path) = ty {
        return type_path.path.segments.last().map(|seg| seg.ident.to_string());
    }
    None
}

fn derives_error(attrs: &[Attribute]) -> bool {
    for attr in attrs {
        if !attr.path().is_ident("derive") {
            continue;
        }
        let mut found = false;
        let _ = attr.parse_nested_meta(|meta| {
            let segs: Vec<String> = meta.path.segments.iter().map(|s| s.ident.to_string()).collect();
            if matches!(segs.as_slice(), [name] if name == "Error")
                || matches!(segs.as_slice(), [pkg, name] if pkg == "thiserror" && name == "Error")
            {
                found = true;
            }
            Ok(())
        });
        if found {
            return true;
        }
    }
    false
}

struct ErrorImplCollector<'a> {
    types: &'a mut BTreeSet<String>,
}

impl<'ast> Visit<'ast> for ErrorImplCollector<'_> {
    fn visit_item_impl(&mut self, item: &'ast ItemImpl) {
        if let Some((trait_path, _)) = &item.trait_
            && is_error_trait_path(trait_path)
            && let Some(ident) = self_type_ident(&item.self_ty)
        {
            self.types.insert(ident);
        }
        visit::visit_item_impl(self, item);
    }
}

struct EnumVisitor<'a> {
    file: &'a str,
    error_impl_types: &'a BTreeSet<String>,
    violations: &'a mut Vec<Violation>,
}

impl<'ast> Visit<'ast> for EnumVisitor<'_> {
    fn visit_item_enum(&mut self, item: &'ast ItemEnum) {
        let enum_name = item.ident.to_string();
        let is_error_enum =
            enum_name.ends_with("Error") || self.error_impl_types.contains(&enum_name) || derives_error(&item.attrs);

        if is_error_enum {
            for variant in &item.variants {
                let variant_name = variant.ident.to_string();
                if VAGUE_VARIANT_NAMES.contains(&variant_name.as_str()) {
                    self.violations.push(Violation {
                        rule: RULE_ID,
                        location: self.file.to_owned(),
                        subject: format!("{enum_name}::{variant_name}"),
                        message: format!(
                            "error enum variant `{variant_name}` is too vague; name the specific failure condition"
                        ),
                    });
                }
            }
        }
        visit::visit_item_enum(self, item);
    }
}
