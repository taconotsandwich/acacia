//! Check that no Rust source under `crates/` uses `#[deprecated]`.
//!
//! Uses `syn` AST attribute traversal so `#[allow(deprecated)]` (allowing calls
//! to deprecated external APIs) and comments/strings are not misclassified.

use std::fs;
use std::path::Path;

use acacia_dev_support::git_source_files;
use syn::visit::{self, Visit};
use syn::{Attribute, File};

use super::Violation;

pub const RULE_ID: &str = "rust.no-deprecated";

/// Check every tracked Rust source file under `crates/` for `#[deprecated]`.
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

    let mut violations = Vec::new();
    for rel in files {
        let path = root.join(&rel);
        let Ok(source) = fs::read_to_string(&path) else {
            continue;
        };
        violations.extend(check_source(&rel, &source));
    }
    Ok(violations)
}

/// Check a single Rust source file for any `#[deprecated]` or `#![deprecated]`
/// attribute.
pub fn check_source(file: &str, source: &str) -> Vec<Violation> {
    if !source.contains("deprecated") {
        return Vec::new();
    }
    let Ok(parsed) = syn::parse_file(source) else {
        return Vec::new();
    };
    let mut visitor = DeprecatedVisitor {
        file,
        violations: Vec::new(),
    };
    visitor.visit_file(&parsed);
    visitor.violations
}

fn is_deprecated_attr(attr: &Attribute) -> bool {
    let path = attr.path();
    if path.is_ident("deprecated") {
        return true;
    }
    let segments: Vec<String> = path.segments.iter().map(|seg| seg.ident.to_string()).collect();
    matches!(
        segments.as_slice(),
        [prefix, name] if (prefix == "core" || prefix == "std") && name == "deprecated"
    )
}

struct DeprecatedVisitor<'a> {
    file: &'a str,
    violations: Vec<Violation>,
}

impl<'ast> Visit<'ast> for DeprecatedVisitor<'_> {
    fn visit_file(&mut self, file: &'ast File) {
        visit::visit_file(self, file);
    }

    fn visit_attribute(&mut self, attr: &'ast Attribute) {
        if is_deprecated_attr(attr) {
            self.violations.push(Violation {
                rule: RULE_ID,
                location: self.file.to_owned(),
                subject: "#[deprecated]".to_owned(),
                message: "renames are outright; remove `#[deprecated]` instead of keeping a migration path".to_owned(),
            });
        }
        visit::visit_attribute(self, attr);
    }
}
