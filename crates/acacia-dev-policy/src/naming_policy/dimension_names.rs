//! 2D/3D spelling check for workspace crate names and Rust module names.
//!
//! Dimensions attach directly to the word with no separator (`transform2d`,
//! `acacia-navigation3d`), never `transform_2d` or `acacia-navigation-3d`.

use std::fs;
use std::path::Path;

use acacia_dev_support::git_source_files;
use cargo_metadata::MetadataCommand;
use syn::visit::{self, Visit};
use syn::{File, ItemMod};

use super::Violation;

pub const RULE_ID: &str = "rust.dimension-names";

/// Check every workspace crate name and every `mod` declaration across tracked
/// `.rs` files under `crates/`.
pub fn check_workspace(root: &Path) -> Result<Vec<Violation>, String> {
    let mut violations = check_crate_names(root)?;
    let files = git_source_files::enumerate(
        root,
        ["--", "crates/*.rs", "crates/**/*.rs"],
        "list Rust source files",
        "git returned a non-UTF-8 Rust source path",
        |command| command.output(),
        Some,
    )
    .map_err(|error| error.to_string())?;

    for rel in files {
        let path = root.join(&rel);
        let Ok(source) = fs::read_to_string(&path) else {
            continue;
        };
        violations.extend(check_module_names_in_source(&rel, &source));
    }

    Ok(violations)
}

fn check_crate_names(root: &Path) -> Result<Vec<Violation>, String> {
    let metadata = MetadataCommand::new()
        .no_deps()
        .current_dir(root)
        .exec()
        .map_err(|error| format!("cargo metadata: {error}"))?;
    let names: Vec<String> = metadata
        .workspace_packages()
        .into_iter()
        .map(|package| package.name.to_string())
        .collect();
    Ok(check_crate_name_list(&names))
}

/// Check a list of crate names for separated or uppercase dimension tokens.
pub fn check_crate_name_list(names: &[String]) -> Vec<Violation> {
    let mut violations = Vec::new();
    for name in names {
        if has_separated_dimension(name) {
            violations.push(Violation {
                rule: RULE_ID,
                location: format!("crates/{name}/Cargo.toml"),
                subject: name.clone(),
                message: "attach `2d`/`3d` directly to the word without a `-` or `_` separator".to_owned(),
            });
        }
    }
    violations
}

/// Check all `mod <ident>` declarations inside a single Rust source file.
pub fn check_module_names_in_source(file: &str, source: &str) -> Vec<Violation> {
    if !source.contains("mod ") {
        return Vec::new();
    }
    let Ok(parsed) = syn::parse_file(source) else {
        return Vec::new();
    };
    let mut visitor = ModuleVisitor {
        file,
        violations: Vec::new(),
    };
    visitor.visit_file(&parsed);
    visitor.violations
}

/// Returns true when `ident` contains a standalone `2d`/`3d` segment separated
/// by `_` or `-` (such as `transform_2d`, `view_3d`, `acacia-physics-2d`), or
/// an uppercase `2D`/`3D` suffix.
pub fn has_separated_dimension(ident: &str) -> bool {
    if ident.contains("2D") || ident.contains("3D") {
        return true;
    }
    let parts: Vec<&str> = ident.split(['_', '-']).collect();
    // A standalone `2d` or `3d` token after another segment means a separator
    // preceded the dimension.
    parts
        .iter()
        .enumerate()
        .any(|(idx, part)| idx > 0 && (*part == "2d" || *part == "3d"))
}

struct ModuleVisitor<'a> {
    file: &'a str,
    violations: Vec<Violation>,
}

impl<'ast> Visit<'ast> for ModuleVisitor<'_> {
    fn visit_file(&mut self, file: &'ast File) {
        visit::visit_file(self, file);
    }

    fn visit_item_mod(&mut self, item: &'ast ItemMod) {
        let name = item.ident.to_string();
        if has_separated_dimension(&name) {
            self.violations.push(Violation {
                rule: RULE_ID,
                location: self.file.to_owned(),
                subject: format!("mod {name}"),
                message: "attach `2d`/`3d` directly to the module name without a `_` separator".to_owned(),
            });
        }
        visit::visit_item_mod(self, item);
    }
}
