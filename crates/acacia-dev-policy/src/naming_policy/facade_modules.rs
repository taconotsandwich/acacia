//! Check that the `acacia` facade carries every item of the `script` modules
//! its modules list items from by name.
//!
//! A facade module fed by several crates, or by part of one, lists the items
//! of their `script` modules by name, and a crate's whole `script` module is
//! re-exported as one module. A by-name list that leaves an item out hides it
//! from games while the closure rule, which reads each crate's own `script`
//! module, still counts it as reachable. So for every crate whose `script`
//! module a by-name list draws from and the facade does not re-export whole,
//! each of its items must be listed by name in some facade module.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use syn::{Item, UseTree, Visibility};

use super::Violation;
use super::script_module::ScriptModuleInfo;

pub const RULE_ID: &str = "rust.facade-script-items";

const FACADE_LIB: &str = "crates/acacia/src/lib.rs";
const FACADE_MANIFEST: &str = "crates/acacia/Cargo.toml";

/// What the facade's `src/lib.rs` takes from each crate's `script` module,
/// keyed by the name the facade gives the crate.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct FacadeScriptUses {
    /// Crates whose whole `script` module a root-level `pub use` re-exports.
    pub whole: BTreeSet<String>,
    /// The items each crate's `script` module gives a module that lists them
    /// by name.
    pub listed: BTreeMap<String, BTreeSet<String>>,
}

/// Run the rule over the workspace at `root`.
pub fn check_workspace(root: &Path, script_crates: &[ScriptModuleInfo]) -> Result<Vec<Violation>, String> {
    let lib = fs::read_to_string(root.join(FACADE_LIB)).map_err(|error| format!("read {FACADE_LIB}: {error}"))?;
    let manifest =
        fs::read_to_string(root.join(FACADE_MANIFEST)).map_err(|error| format!("read {FACADE_MANIFEST}: {error}"))?;
    let uses = facade_script_uses(&lib)?;
    let packages = dependency_packages(&manifest)?;
    Ok(check(&uses, &packages, script_crates))
}

/// The violations of `uses`: `packages` maps each name the facade gives a
/// dependency to its package, and `script_crates` holds each package's
/// `script` items.
pub fn check(
    uses: &FacadeScriptUses,
    packages: &BTreeMap<String, String>,
    script_crates: &[ScriptModuleInfo],
) -> Vec<Violation> {
    let mut violations = Vec::new();
    for (name, listed) in &uses.listed {
        if uses.whole.contains(name) {
            continue;
        }
        let package = packages.get(name).map_or_else(|| name.replace('_', "-"), Clone::clone);
        let Some(info) = script_crates.iter().find(|info| info.package == package) else {
            continue;
        };
        for item in info.exported_names.difference(listed) {
            violations.push(Violation {
                rule: RULE_ID,
                location: FACADE_LIB.to_owned(),
                subject: format!("{package}::script::{item}"),
                message: format!(
                    "the facade lists items of `{package}`'s `script` module by name but not `{item}`; \
                     list it in the module of its C# namespace"
                ),
            });
        }
    }
    violations
}

/// Read what the facade's `src/lib.rs` takes from `script` modules: a
/// root-level `pub use <crate>::script` re-exports the module whole, and a
/// `pub use <crate>::script::...` inside a module lists items by name.
/// `__private` holds macro support, not script items, and is skipped.
pub fn facade_script_uses(source: &str) -> Result<FacadeScriptUses, String> {
    let file = syn::parse_file(source).map_err(|error| format!("parse {FACADE_LIB}: {error}"))?;
    let mut uses = FacadeScriptUses::default();
    for item in &file.items {
        match item {
            Item::Use(item_use) if is_pub(&item_use.vis) => {
                if let Some(name) = whole_script_module(&item_use.tree) {
                    uses.whole.insert(name);
                }
            }
            Item::Mod(module) if is_pub(&module.vis) && module.ident != "__private" => {
                collect_listed(&module.content, &mut uses.listed);
            }
            _ => {}
        }
    }
    Ok(uses)
}

/// The facade's dependency names mapped to their packages, which differ for
/// a renamed dependency (`acacia-cloth-runtime = { package = "acacia-cloth" }`).
pub fn dependency_packages(manifest: &str) -> Result<BTreeMap<String, String>, String> {
    let manifest: toml::Table = manifest
        .parse()
        .map_err(|error| format!("parse {FACADE_MANIFEST}: {error}"))?;
    let Some(dependencies) = manifest.get("dependencies").and_then(toml::Value::as_table) else {
        return Ok(BTreeMap::new());
    };
    Ok(dependencies
        .iter()
        .map(|(key, entry)| {
            let package = entry.get("package").and_then(toml::Value::as_str).unwrap_or(key);
            (key.replace('-', "_"), package.to_owned())
        })
        .collect())
}

fn is_pub(visibility: &Visibility) -> bool {
    matches!(visibility, Visibility::Public(_))
}

fn whole_script_module(tree: &UseTree) -> Option<String> {
    let UseTree::Path(root) = tree else {
        return None;
    };
    match &*root.tree {
        UseTree::Name(name) if name.ident == "script" => Some(root.ident.to_string()),
        UseTree::Rename(rename) if rename.ident == "script" => Some(root.ident.to_string()),
        _ => None,
    }
}

fn collect_listed(content: &Option<(syn::token::Brace, Vec<Item>)>, out: &mut BTreeMap<String, BTreeSet<String>>) {
    let Some((_, items)) = content else {
        return;
    };
    for item in items {
        match item {
            Item::Use(item_use) if is_pub(&item_use.vis) => {
                if let UseTree::Path(root) = &item_use.tree
                    && let UseTree::Path(script) = &*root.tree
                    && script.ident == "script"
                {
                    let names = out.entry(root.ident.to_string()).or_default();
                    collect_leaf_names(&script.tree, names);
                }
            }
            Item::Mod(module) if is_pub(&module.vis) => collect_listed(&module.content, out),
            _ => {}
        }
    }
}

fn collect_leaf_names(tree: &UseTree, out: &mut BTreeSet<String>) {
    match tree {
        UseTree::Name(name) => {
            out.insert(name.ident.to_string());
        }
        UseTree::Rename(rename) => {
            out.insert(rename.ident.to_string());
        }
        UseTree::Path(path) => collect_leaf_names(&path.tree, out),
        UseTree::Group(group) => {
            for item in &group.items {
                collect_leaf_names(item, out);
            }
        }
        UseTree::Glob(_) => {}
    }
}
