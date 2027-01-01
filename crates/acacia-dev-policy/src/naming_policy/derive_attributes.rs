//! Source-level metadata extracted with `syn` that `cargo-public-api` does not
//! surface directly:
//! - Script derive macro helper attributes (`#[proc_macro_derive(..., attributes(...))]`)
//!   and `#[proc_macro_attribute]` functions in the script derive crates.
//! - Source declaration order of `pub` fields on structs whose fields are all
//!   `pub` (enabling struct-literal construction).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use acacia_dev_support::git_source_files;
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Attribute, Fields, File, Ident, ItemFn, ItemMacro, ItemStruct, Meta, Token, Visibility};

use super::rust_public_api::RustApiEntry;

/// Script derive crates scanned for `#[proc_macro_attribute]` and
/// `#[proc_macro_derive(..., attributes(...))]`.
const SCRIPT_DERIVE_CRATES: &[(&str, &str)] = &[
    ("acacia-script-rs-derive", "Acacia.Engine"),
    ("acacia-derive", "Acacia.Engine"),
    ("acacia-net-derive", "Acacia.Engine"),
    ("acacia-input-macros", "Acacia.Engine"),
    ("acacia-test-derive", "Acacia.Testing"),
];

/// The attributes of `acacia-script-rs-derive` that `acacia-script-rs` or the
/// runtime crate they belong to exports in its `script` module. Every other one is an editor attribute,
/// the counterpart of an `Acacia.Editor` attribute, which `acacia-editor-rs`
/// exports.
const SCRIPT_RS_ENGINE_ATTRS: &[&str] = &[
    "behavior_leaves",
    "behavior_task_type",
    "data",
    "inspector_attribute",
    "options",
    "project_settings",
    "script",
    "script_methods",
    "serializable",
];

/// Attributes a script author writes on a field, which the attribute macro on
/// the type reads and removes, as `(derive crate, macro, field attribute,
/// target assembly)`.
/// Unlike a derive macro, an attribute macro declares no `attributes(...)`
/// list to read them from. `#[field]` is left out because each of its
/// arguments is an attribute of its own in C#.
const ATTRIBUTE_MACRO_HELPERS: &[(&str, &str, &str, &str)] =
    &[("acacia-script-rs-derive", "script", "replicated", "Acacia.Engine")];

/// Workspace catalog of `#[proc_macro_attribute]` functions and
/// `#[proc_macro_derive(Derive, attributes(...))]` helper attributes, plus
/// `ATTRIBUTE_MACRO_HELPERS`, with each attribute's target C# assembly.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DeriveAttributeCatalog {
    /// Maps each `#[proc_macro_attribute]` name (including `editor_hook!`) to
    /// its target C# assembly (`Acacia.Engine`, `Acacia.Editor`, `Acacia.Testing`).
    pub proc_macro_attrs: BTreeMap<String, String>,
    /// Maps a macro name (e.g. `NetMessage` or `script`) to `(helper_attr, target_assembly)` pairs.
    pub helpers_by_macro: BTreeMap<String, Vec<(String, String)>>,
    /// All derive helper attribute names across workspace derive crates.
    pub all_derive_helpers: BTreeSet<String>,
}

/// Collect the workspace catalog of proc-macro attributes and derive helpers.
pub fn collect_attribute_catalog(root: &Path) -> Result<DeriveAttributeCatalog, String> {
    let mut catalog = DeriveAttributeCatalog::default();
    for &(crate_name, default_target) in SCRIPT_DERIVE_CRATES {
        let lib_path = root.join("crates").join(crate_name).join("src/lib.rs");
        let Ok(source) = fs::read_to_string(&lib_path) else {
            continue;
        };
        let Ok(parsed) = syn::parse_file(&source) else {
            continue;
        };
        let mut visitor = CatalogAttrVisitor {
            crate_name,
            default_target,
            catalog: &mut catalog,
        };
        visitor.visit_file(&parsed);
    }
    for &(_, macro_name, helper, target) in ATTRIBUTE_MACRO_HELPERS {
        catalog
            .helpers_by_macro
            .entry(macro_name.to_owned())
            .or_default()
            .push((helper.to_owned(), target.to_owned()));
    }
    Ok(catalog)
}

fn attribute_target_assembly(crate_name: &str, default_target: &str, attr_name: &str) -> &'static str {
    if crate_name == "acacia-script-rs-derive" && !SCRIPT_RS_ENGINE_ATTRS.contains(&attr_name) {
        "Acacia.Editor"
    } else if default_target == "Acacia.Testing" {
        "Acacia.Testing"
    } else if default_target == "Acacia.Editor" {
        "Acacia.Editor"
    } else {
        "Acacia.Engine"
    }
}

/// Collect all script attribute entries across the script derive crates (used
/// by seed generation across the full workspace API).
pub fn collect_workspace_attributes(root: &Path) -> Result<Vec<RustApiEntry>, String> {
    let mut entries = BTreeSet::new();
    for &(crate_name, default_target) in SCRIPT_DERIVE_CRATES {
        let lib_path = root.join("crates").join(crate_name).join("src/lib.rs");
        let Ok(source) = fs::read_to_string(&lib_path) else {
            continue;
        };
        for (name, detail) in extract_attributes_from_source(&source) {
            let target = if crate_name == "acacia-script-rs-derive" && !SCRIPT_RS_ENGINE_ATTRS.contains(&name.as_str())
            {
                "Acacia.Editor"
            } else {
                default_target
            };
            entries.insert(RustApiEntry {
                crate_name: crate_name.to_owned(),
                target_assembly: target.to_owned(),
                kind: "attribute".to_owned(),
                type_name: String::new(),
                member_name: name,
                detail,
                is_script_api: true,
            });
        }
    }
    for &(crate_name, _, helper, target) in ATTRIBUTE_MACRO_HELPERS {
        entries.insert(RustApiEntry {
            crate_name: crate_name.to_owned(),
            target_assembly: target.to_owned(),
            kind: "attribute".to_owned(),
            type_name: String::new(),
            member_name: helper.to_owned(),
            detail: "derive_helper".to_owned(),
            is_script_api: true,
        });
    }
    Ok(entries.into_iter().collect())
}

/// Extract `(attr_name, detail)` pairs from a proc-macro crate's `src/lib.rs`:
/// - `#[proc_macro_attribute] pub fn <name>(...)`
/// - `#[proc_macro_derive(Derive, attributes(a, b, ...))]`
/// - `editor_hook!(<name>, ...)` macro invocations that expand to
///   `#[proc_macro_attribute]`.
pub fn extract_attributes_from_source(source: &str) -> Vec<(String, String)> {
    let Ok(parsed) = syn::parse_file(source) else {
        return Vec::new();
    };
    let mut visitor = DeriveAttrVisitor { found: Vec::new() };
    visitor.visit_file(&parsed);
    visitor.found
}

struct DeriveAttrVisitor {
    found: Vec<(String, String)>,
}

impl<'ast> Visit<'ast> for DeriveAttrVisitor {
    fn visit_item_fn(&mut self, item: &'ast ItemFn) {
        for attr in &item.attrs {
            if attr.path().is_ident("proc_macro_attribute") {
                self.found
                    .push((item.sig.ident.to_string(), "proc_macro_attribute".to_owned()));
            } else if attr.path().is_ident("proc_macro_derive") {
                for helper in parse_derive_helper_attrs(attr) {
                    self.found.push((helper, "derive_helper".to_owned()));
                }
            }
        }
        visit::visit_item_fn(self, item);
    }

    fn visit_item_macro(&mut self, item: &'ast ItemMacro) {
        if item.mac.path.is_ident("editor_hook")
            && let Some(ident) = parse_editor_hook_ident(&item.mac)
        {
            self.found.push((ident, "proc_macro_attribute".to_owned()));
        }
        visit::visit_item_macro(self, item);
    }
}

fn parse_derive_name_and_helpers(attr: &Attribute) -> (Option<String>, Vec<String>) {
    let mut derive_name = None;
    let mut helpers = Vec::new();
    let Meta::List(list) = &attr.meta else {
        return (derive_name, helpers);
    };
    let _ = list.parse_nested_meta(|meta| {
        if meta.path.is_ident("attributes") {
            let content;
            syn::parenthesized!(content in meta.input);
            let idents = Punctuated::<Ident, Token![,]>::parse_terminated(&content)?;
            for ident in idents {
                helpers.push(ident.to_string());
            }
        } else if derive_name.is_none()
            && let Some(ident) = meta.path.get_ident()
        {
            derive_name = Some(ident.to_string());
        }
        Ok(())
    });
    (derive_name, helpers)
}

fn parse_derive_helper_attrs(attr: &Attribute) -> Vec<String> {
    parse_derive_name_and_helpers(attr).1
}

struct CatalogAttrVisitor<'a> {
    crate_name: &'static str,
    default_target: &'static str,
    catalog: &'a mut DeriveAttributeCatalog,
}

impl<'ast> Visit<'ast> for CatalogAttrVisitor<'_> {
    fn visit_item_fn(&mut self, item: &'ast ItemFn) {
        for attr in &item.attrs {
            if attr.path().is_ident("proc_macro_attribute") {
                let name = item.sig.ident.to_string();
                let target = attribute_target_assembly(self.crate_name, self.default_target, &name);
                self.catalog.proc_macro_attrs.insert(name, target.to_owned());
            } else if attr.path().is_ident("proc_macro_derive") {
                let (derive_name, helpers) = parse_derive_name_and_helpers(attr);
                let mut pairs = Vec::with_capacity(helpers.len());
                for helper in helpers {
                    let target = attribute_target_assembly(self.crate_name, self.default_target, &helper);
                    self.catalog.all_derive_helpers.insert(helper.clone());
                    pairs.push((helper, target.to_owned()));
                }
                if let Some(name) = derive_name
                    && !pairs.is_empty()
                {
                    self.catalog.helpers_by_macro.entry(name).or_default().extend(pairs);
                }
            }
        }
        visit::visit_item_fn(self, item);
    }

    fn visit_item_macro(&mut self, item: &'ast ItemMacro) {
        if item.mac.path.is_ident("editor_hook")
            && let Some(ident) = parse_editor_hook_ident(&item.mac)
        {
            let target = attribute_target_assembly(self.crate_name, self.default_target, &ident);
            self.catalog.proc_macro_attrs.insert(ident, target.to_owned());
        }
        visit::visit_item_macro(self, item);
    }
}

fn parse_editor_hook_ident(mac: &syn::Macro) -> Option<String> {
    let parser = |input: syn::parse::ParseStream| -> syn::Result<Ident> {
        let _ = Attribute::parse_outer(input)?;
        let ident = input.parse::<Ident>()?;
        let _ = input.parse::<Token![,]>()?;
        let _ = input.parse::<syn::LitStr>()?;
        let _ = input.parse::<Option<Token![,]>>()?;
        Ok(ident)
    };
    parser.parse2(mac.tokens.clone()).ok().map(|ident| ident.to_string())
}

/// Scan `crates/<package>/src/**/*.rs` for every named `pub struct` whose
/// fields are ALL `pub` (at least one field) and return a map from struct name
/// to its ordered public field names in declaration order.
pub fn collect_pub_struct_field_order(root: &Path, package: &str) -> Result<BTreeMap<String, Vec<String>>, String> {
    let prefix = format!("crates/{package}/src");
    let pattern = format!("{prefix}/**/*.rs");
    let top_pattern = format!("{prefix}/*.rs");
    let files = git_source_files::enumerate(
        root,
        ["--", &top_pattern, &pattern],
        "list crate source files for struct fields",
        "git returned a non-UTF-8 Rust source path",
        |command| command.output(),
        Some,
    )
    .map_err(|error| error.to_string())?;

    let mut result: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for rel in files {
        let path = root.join(&rel);
        let Ok(source) = fs::read_to_string(&path) else {
            continue;
        };
        if !source.contains("struct ") {
            continue;
        }
        let Ok(parsed) = syn::parse_file(&source) else {
            continue;
        };
        let mut visitor = PubStructVisitor { structs: &mut result };
        visitor.visit_file(&parsed);
    }
    Ok(result)
}

/// Extract ordered all-pub named structs from a single source string.
pub fn extract_pub_structs_from_source(source: &str) -> BTreeMap<String, Vec<String>> {
    let mut result = BTreeMap::new();
    let Ok(parsed) = syn::parse_file(source) else {
        return result;
    };
    let mut visitor = PubStructVisitor { structs: &mut result };
    visitor.visit_file(&parsed);
    result
}

struct PubStructVisitor<'a> {
    structs: &'a mut BTreeMap<String, Vec<String>>,
}

impl<'ast> Visit<'ast> for PubStructVisitor<'_> {
    fn visit_file(&mut self, file: &'ast File) {
        visit::visit_file(self, file);
    }

    fn visit_item_struct(&mut self, item: &'ast ItemStruct) {
        if matches!(item.vis, Visibility::Public(_))
            && let Fields::Named(named) = &item.fields
            && !named.named.is_empty()
            && named
                .named
                .iter()
                .all(|field| matches!(field.vis, Visibility::Public(_)))
        {
            let fields: Vec<String> = named
                .named
                .iter()
                .filter_map(|field| field.ident.as_ref().map(ToString::to_string))
                .collect();
            self.structs.entry(item.ident.to_string()).or_insert(fields);
        }
        visit::visit_item_struct(self, item);
    }
}
