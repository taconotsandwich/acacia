use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, Path, PathBuf},
};

use syn::Item;

use super::{
    functions_from_parsed_sources, repository_parsed_sources, source_scope, FunctionFacts,
    ParsedSource,
};

pub(super) fn repository_test_inventory(root: &Path) -> Result<Vec<(String, String)>, String> {
    let sources = repository_parsed_sources(root)?;
    let overrides = include_module_overrides(&sources);
    let functions = functions_from_parsed_sources(&sources);
    let mut inventory = direct_test_inventory(&functions, &overrides);
    for source in &sources {
        let (_, default_module) = source_scope(&source.path);
        let modules = source_modules(&source.path, &default_module, &overrides);
        for module in modules {
            collect_macro_tests(&source.path, &module, &source.syntax.items, &mut inventory);
        }
    }
    Ok(inventory.into_iter().collect())
}

fn direct_test_inventory(
    functions: &[FunctionFacts],
    overrides: &BTreeMap<PathBuf, Vec<Vec<String>>>,
) -> BTreeSet<(String, String)> {
    let mut inventory = BTreeSet::new();
    for function in functions {
        let Some(call_site) = function.test_call_site.as_deref() else {
            continue;
        };
        let Some((path, _)) = call_site.split_once("::") else {
            continue;
        };
        let path = Path::new(path);
        let (_, default_module) = source_scope(path);
        let nested_module = function
            .id
            .module
            .strip_prefix(default_module.as_slice())
            .unwrap_or_default();
        for mut module in source_modules(path, &default_module, overrides) {
            module.extend_from_slice(nested_module);
            module.push(function.id.name.clone());
            inventory.insert((path.display().to_string(), module.join("::")));
        }
    }
    inventory
}

fn source_modules(
    path: &Path,
    default_module: &[String],
    overrides: &BTreeMap<PathBuf, Vec<Vec<String>>>,
) -> Vec<Vec<String>> {
    overrides
        .get(path)
        .cloned()
        .unwrap_or_else(|| vec![default_module.to_vec()])
}

pub(super) fn include_module_overrides(
    sources: &[ParsedSource],
) -> BTreeMap<PathBuf, Vec<Vec<String>>> {
    let mut overrides = BTreeMap::new();
    let source_paths = sources
        .iter()
        .map(|source| source.path.clone())
        .collect::<BTreeSet<_>>();
    for source in sources {
        let (_, module) = source_scope(&source.path);
        collect_include_modules(
            &source.path,
            &module,
            &source.syntax.items,
            &source_paths,
            &mut overrides,
        );
    }
    overrides
}

fn collect_include_modules(
    source_path: &Path,
    module: &[String],
    items: &[Item],
    source_paths: &BTreeSet<PathBuf>,
    overrides: &mut BTreeMap<PathBuf, Vec<Vec<String>>>,
) {
    for item in items {
        match item {
            Item::Macro(item_macro) if item_macro.mac.path.is_ident("include") => {
                let Ok(included) = syn::parse2::<syn::LitStr>(item_macro.mac.tokens.clone()) else {
                    continue;
                };
                let path = normalized_path(
                    source_path
                        .parent()
                        .unwrap_or_else(|| Path::new(""))
                        .join(included.value()),
                );
                let modules = overrides.entry(path).or_default();
                if !modules.iter().any(|seen| seen == module) {
                    modules.push(module.to_vec());
                }
            }
            Item::Mod(item_mod) if item_mod.content.is_some() => {
                let (_, nested_items) = item_mod.content.as_ref().expect("checked inline module");
                let mut nested = module.to_vec();
                nested.push(item_mod.ident.to_string());
                collect_include_modules(
                    source_path,
                    &nested,
                    nested_items,
                    source_paths,
                    overrides,
                );
            }
            Item::Mod(item_mod) => {
                let Some(path) = external_module_path(source_path, item_mod, source_paths) else {
                    continue;
                };
                let mut nested = module.to_vec();
                nested.push(item_mod.ident.to_string());
                let modules = overrides.entry(path).or_default();
                if !modules.iter().any(|seen| seen == &nested) {
                    modules.push(nested);
                }
            }
            _ => {}
        }
    }
}

fn external_module_path(
    source_path: &Path,
    module: &syn::ItemMod,
    source_paths: &BTreeSet<PathBuf>,
) -> Option<PathBuf> {
    if let Some(path) = module.attrs.iter().find_map(path_attribute) {
        return Some(normalized_path(
            source_path
                .parent()
                .unwrap_or_else(|| Path::new(""))
                .join(path),
        ));
    }
    let parent = source_path.parent().unwrap_or_else(|| Path::new(""));
    let stem = source_path.file_stem()?.to_str()?;
    let name = module.ident.to_string();
    [
        parent.join(stem).join(format!("{name}.rs")),
        parent.join(stem).join(&name).join("mod.rs"),
        parent.join(format!("{name}.rs")),
        parent.join(name).join("mod.rs"),
    ]
    .into_iter()
    .find(|candidate| source_paths.contains(candidate))
}

fn path_attribute(attribute: &syn::Attribute) -> Option<String> {
    if !attribute.path().is_ident("path") {
        return None;
    }
    let syn::Meta::NameValue(value) = &attribute.meta else {
        return None;
    };
    let syn::Expr::Lit(expression) = &value.value else {
        return None;
    };
    let syn::Lit::Str(path) = &expression.lit else {
        return None;
    };
    Some(path.value())
}

fn normalized_path(path: PathBuf) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            _ => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

fn collect_macro_tests(
    path: &Path,
    module: &[String],
    items: &[Item],
    inventory: &mut BTreeSet<(String, String)>,
) {
    for item in items {
        match item {
            Item::Macro(item_macro) if item_macro.ident.is_none() => {
                for name in macro_test_names(&item_macro.mac.tokens.to_string()) {
                    let mut qualified = module.to_vec();
                    qualified.push(name);
                    inventory.insert((path.display().to_string(), qualified.join("::")));
                }
            }
            Item::Mod(item_mod) => {
                let Some((_, nested_items)) = &item_mod.content else {
                    continue;
                };
                let mut nested = module.to_vec();
                nested.push(item_mod.ident.to_string());
                collect_macro_tests(path, &nested, nested_items, inventory);
            }
            _ => {}
        }
    }
}

fn macro_test_names(tokens: &str) -> Vec<String> {
    let marker = "# [test] fn ";
    let mut names = Vec::new();
    let mut remaining = tokens;
    while let Some(offset) = remaining.find(marker) {
        let after_marker = &remaining[offset + marker.len()..];
        let name = after_marker
            .chars()
            .take_while(|character| character.is_ascii_alphanumeric() || *character == '_')
            .collect::<String>();
        if !name.is_empty() {
            names.push(name);
        }
        remaining = after_marker;
    }
    names
}
