//! Discovery and validation of opt-in `pub mod script` modules in workspace
//! crates.
//!
//! Each crate that exposes Rust script API declares `pub mod script`, listing
//! its script items explicitly via `pub use` without globs.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use syn::{Attribute, Item, Meta, UseTree, Visibility};

/// Parsed summary of a crate's `pub mod script`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptModuleInfo {
    /// Cargo package name (e.g. `acacia-physics2d`).
    pub package: String,
    /// Relative crate directory under `crates/` (usually identical to `package`).
    pub crate_dir: String,
    /// Explicit item names exported from `pub mod script`.
    pub exported_names: BTreeSet<String>,
    /// Exported names that another workspace crate defines, keyed by the
    /// exported name with the defining package as the value. `cargo-public-api`
    /// lists such a re-export without the type's members, so the defining
    /// crate's listing supplies them.
    pub foreign_sources: BTreeMap<String, String>,
}

/// Discover every workspace crate under `crates/` that declares `pub mod script`
/// in `src/lib.rs`, validating that `pub mod script` contains no glob re-exports.
pub fn discover_script_crates(root: &Path) -> Result<Vec<ScriptModuleInfo>, String> {
    let crates_dir = root.join("crates");
    let entries = fs::read_dir(&crates_dir).map_err(|error| format!("read {}: {error}", crates_dir.display()))?;

    let mut dir_names: Vec<String> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("read dir entry: {error}"))?;
        let path = entry.path();
        if path.is_dir()
            && path.join("src/lib.rs").is_file()
            && let Some(name) = entry.file_name().to_str()
        {
            dir_names.push(name.to_owned());
        }
    }
    dir_names.sort();

    let mut found = Vec::new();
    for crate_dir in dir_names {
        let package =
            read_package_name(&crates_dir.join(&crate_dir).join("Cargo.toml")).unwrap_or_else(|| crate_dir.clone());
        if let Some(info) = inspect_crate_script_module(root, &crate_dir, &package)? {
            found.push(info);
        }
    }
    Ok(found)
}

/// Inspect a single crate's `src/lib.rs` (and `src/script.rs` / `src/script/mod.rs`
/// if out-of-line) for `pub mod script`. Returns `Ok(None)` if the crate has no
/// `pub mod script`, or `Err` if `pub mod script` contains a glob re-export.
pub fn inspect_crate_script_module(
    root: &Path,
    crate_dir: &str,
    package: &str,
) -> Result<Option<ScriptModuleInfo>, String> {
    let lib_path = root.join("crates").join(crate_dir).join("src/lib.rs");
    let Ok(source) = fs::read_to_string(&lib_path) else {
        return Ok(None);
    };
    if !source.contains("mod script") {
        return Ok(None);
    }

    let parsed = syn::parse_file(&source).map_err(|error| format!("parse {}: {error}", lib_path.display()))?;
    for item in &parsed.items {
        let Item::Mod(item_mod) = item else {
            continue;
        };
        if item_mod.ident != "script" || !matches!(item_mod.vis, Visibility::Public(_)) {
            continue;
        }

        let mut exported_names = BTreeSet::new();
        let mut foreign_sources = BTreeMap::new();
        let src_dir = root.join("crates").join(crate_dir).join("src");
        let child_dir = src_dir.join("script");
        if let Some((_, items)) = &item_mod.content {
            collect_script_module_exports(package, Some(&child_dir), items, &mut exported_names)?;
            collect_foreign_sources(package, items, &mut foreign_sources);
        } else {
            let mod_path = resolve_out_of_line_mod_path(&src_dir, "script", &item_mod.attrs).ok_or_else(|| {
                format!(
                    "crate `{package}` declares `pub mod script;` but neither `src/script.rs` \
                     nor `src/script/mod.rs` exists"
                )
            })?;
            let mod_source =
                fs::read_to_string(&mod_path).map_err(|error| format!("read {}: {error}", mod_path.display()))?;
            let mod_file =
                syn::parse_file(&mod_source).map_err(|error| format!("parse {}: {error}", mod_path.display()))?;
            collect_script_module_exports(package, Some(&child_dir), &mod_file.items, &mut exported_names)?;
            collect_foreign_sources(package, &mod_file.items, &mut foreign_sources);
        }

        return Ok(Some(ScriptModuleInfo {
            package: package.to_owned(),
            crate_dir: crate_dir.to_owned(),
            exported_names,
            foreign_sources,
        }));
    }

    Ok(None)
}

/// Inspect raw Rust source text for a top-level `pub mod script { ... }` block.
/// Used by unit tests.
pub fn inspect_script_module_source(package: &str, source: &str) -> Result<Option<BTreeSet<String>>, String> {
    let parsed = syn::parse_file(source).map_err(|error| format!("parse source for `{package}`: {error}"))?;
    for item in &parsed.items {
        let Item::Mod(item_mod) = item else {
            continue;
        };
        if item_mod.ident != "script" || !matches!(item_mod.vis, Visibility::Public(_)) {
            continue;
        }
        let mut exported_names = BTreeSet::new();
        if let Some((_, items)) = &item_mod.content {
            collect_script_module_exports(package, None, items, &mut exported_names)?;
        }
        return Ok(Some(exported_names));
    }
    Ok(None)
}

fn collect_script_module_exports(
    package: &str,
    sub_dir: Option<&Path>,
    items: &[Item],
    out: &mut BTreeSet<String>,
) -> Result<(), String> {
    for item in items {
        match item {
            Item::Use(item_use) if matches!(item_use.vis, Visibility::Public(_)) => {
                collect_use_tree_names(package, &item_use.tree, out)?;
            }
            Item::Struct(s) if matches!(s.vis, Visibility::Public(_)) => {
                out.insert(s.ident.to_string());
            }
            Item::Enum(e) if matches!(e.vis, Visibility::Public(_)) => {
                out.insert(e.ident.to_string());
            }
            Item::Trait(t) if matches!(t.vis, Visibility::Public(_)) => {
                out.insert(t.ident.to_string());
            }
            Item::Union(u) if matches!(u.vis, Visibility::Public(_)) => {
                out.insert(u.ident.to_string());
            }
            Item::Type(t) if matches!(t.vis, Visibility::Public(_)) => {
                out.insert(t.ident.to_string());
            }
            Item::Fn(f) if matches!(f.vis, Visibility::Public(_)) => {
                out.insert(f.sig.ident.to_string());
            }
            Item::Const(c) if matches!(c.vis, Visibility::Public(_)) => {
                out.insert(c.ident.to_string());
            }
            Item::Static(s) if matches!(s.vis, Visibility::Public(_)) => {
                out.insert(s.ident.to_string());
            }
            Item::Mod(m) if matches!(m.vis, Visibility::Public(_)) => {
                let child_name = m.ident.to_string();
                let next_dir = sub_dir.map(|dir| dir.join(&child_name));
                if let Some((_, nested)) = &m.content {
                    collect_script_module_exports(package, next_dir.as_deref(), nested, out)?;
                } else if let Some(base) = sub_dir
                    && let Some(nested_path) = resolve_out_of_line_mod_path(base, &child_name, &m.attrs)
                {
                    let nested_source = fs::read_to_string(&nested_path)
                        .map_err(|error| format!("read {}: {error}", nested_path.display()))?;
                    let nested_file = syn::parse_file(&nested_source)
                        .map_err(|error| format!("parse {}: {error}", nested_path.display()))?;
                    collect_script_module_exports(package, next_dir.as_deref(), &nested_file.items, out)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Records each `pub use <crate>::...::Name` of the script module whose first
/// segment names another crate, mapping `Name` to that crate's package name.
fn collect_foreign_sources(package: &str, items: &[Item], out: &mut BTreeMap<String, String>) {
    for item in items {
        if let Item::Use(item_use) = item
            && matches!(item_use.vis, Visibility::Public(_))
            && let UseTree::Path(path) = &item_use.tree
        {
            let root = path.ident.to_string();
            if !matches!(root.as_str(), "crate" | "self" | "super") {
                let source = root.replace('_', "-");
                if source != package {
                    collect_tree_leaf_names(&path.tree, &source, out);
                }
            }
        }
    }
}

fn collect_tree_leaf_names(tree: &UseTree, source: &str, out: &mut BTreeMap<String, String>) {
    match tree {
        UseTree::Name(name) if name.ident != "self" => {
            out.insert(name.ident.to_string(), source.to_owned());
        }
        UseTree::Rename(rename) if rename.rename != "_" => {
            out.insert(rename.rename.to_string(), source.to_owned());
        }
        UseTree::Path(path) => collect_tree_leaf_names(&path.tree, source, out),
        UseTree::Group(group) => {
            for item in &group.items {
                collect_tree_leaf_names(item, source, out);
            }
        }
        _ => {}
    }
}

fn collect_use_tree_names(package: &str, tree: &UseTree, out: &mut BTreeSet<String>) -> Result<(), String> {
    match tree {
        UseTree::Glob(_) => Err(format!(
            "crate `{package}`: `pub mod script` must list items by name; \
             glob re-exports (`pub use ...::*`) are forbidden"
        )),
        UseTree::Name(name) => {
            if name.ident != "self" {
                out.insert(name.ident.to_string());
            }
            Ok(())
        }
        UseTree::Rename(rename) => {
            if rename.rename != "_" {
                out.insert(rename.rename.to_string());
            }
            Ok(())
        }
        UseTree::Path(path) => collect_use_tree_names(package, &path.tree, out),
        UseTree::Group(group) => {
            for item in &group.items {
                collect_use_tree_names(package, item, out)?;
            }
            Ok(())
        }
    }
}

fn resolve_out_of_line_mod_path(base_dir: &Path, mod_name: &str, attrs: &[Attribute]) -> Option<std::path::PathBuf> {
    for attr in attrs {
        if attr.path().is_ident("path")
            && let Meta::NameValue(nv) = &attr.meta
            && let syn::Expr::Lit(expr_lit) = &nv.value
            && let syn::Lit::Str(lit) = &expr_lit.lit
        {
            let candidate = base_dir.join(lit.value());
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let file_candidate = base_dir.join(format!("{mod_name}.rs"));
    if file_candidate.is_file() {
        return Some(file_candidate);
    }
    let dir_candidate = base_dir.join(mod_name).join("mod.rs");
    if dir_candidate.is_file() {
        return Some(dir_candidate);
    }
    None
}

fn read_package_name(cargo_toml: &Path) -> Option<String> {
    let text = fs::read_to_string(cargo_toml).ok()?;
    let table: toml::Value = toml::from_str(&text).ok()?;
    table.get("package")?.get("name")?.as_str().map(str::to_owned)
}
