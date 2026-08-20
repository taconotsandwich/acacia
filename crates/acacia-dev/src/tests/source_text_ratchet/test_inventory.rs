use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, Path, PathBuf},
};

use syn::Item;

use super::{
    functions_from_parsed_sources, repository_parsed_sources, source_scope, FunctionFacts,
    ParsedSource,
};

// Seven levels need propagation plus a stability check; failure to converge means redirects cycle.
const MAX_OVERRIDE_PASSES: usize = 16;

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
    let source_paths = sources
        .iter()
        .map(|source| source.path.clone())
        .collect::<BTreeSet<_>>();
    let mut overrides = BTreeMap::new();
    for _ in 0..MAX_OVERRIDE_PASSES {
        let mut next = BTreeMap::new();
        for source in sources {
            let (_, default_module) = source_scope(&source.path);
            for module in source_modules(&source.path, &default_module, &overrides) {
                collect_include_modules(
                    &source.path,
                    &module,
                    &source.syntax.items,
                    &source_paths,
                    &mut next,
                );
            }
        }
        if next == overrides {
            return next;
        }
        overrides = next;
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

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{include_module_overrides, source_modules};
    use crate::source_text_ratchet::{parse_owned_sources, source_scope, ParsedSource};

    #[test]
    fn redirects_descendant_modules_from_the_declared_module() {
        let sources = parsed_sources(&[
            (
                "crates/example/src/lib.rs",
                r#"#[path = "tests/a/mod.rs"]
mod a;"#,
            ),
            ("crates/example/src/tests/a/mod.rs", "mod b;"),
            ("crates/example/src/tests/a/b.rs", ""),
        ]);

        let overrides = include_module_overrides(&sources);
        let modules = modules_at("crates/example/src/tests/a/b.rs", &overrides);

        assert_eq!(modules, vec![module(&["a", "b"])]);
        assert!(!modules.contains(&module(&["tests", "a", "b"])));
    }

    #[test]
    fn redirects_descendants_through_three_external_modules() {
        let sources = parsed_sources(&[
            (
                "crates/example/src/lib.rs",
                r#"#[path = "tests/a/mod.rs"]
mod a;"#,
            ),
            ("crates/example/src/tests/a/mod.rs", "mod b;"),
            ("crates/example/src/tests/a/b.rs", "mod c;"),
            ("crates/example/src/tests/a/b/c.rs", ""),
        ]);

        let overrides = include_module_overrides(&sources);

        assert_eq!(
            modules_at("crates/example/src/tests/a/b/c.rs", &overrides),
            vec![module(&["a", "b", "c"])]
        );
    }

    #[test]
    fn redirects_included_files_from_the_declared_module() {
        let sources = parsed_sources(&[
            (
                "crates/example/src/lib.rs",
                r#"#[path = "tests/backend/mod.rs"]
mod backend;"#,
            ),
            (
                "crates/example/src/tests/backend/mod.rs",
                r#"mod tests {
    include!("core.rs");
}"#,
            ),
            ("crates/example/src/tests/backend/core.rs", ""),
        ]);

        let overrides = include_module_overrides(&sources);

        assert_eq!(
            modules_at("crates/example/src/tests/backend/core.rs", &overrides),
            vec![module(&["backend", "tests"])]
        );
    }

    #[test]
    fn keeps_path_derived_module_without_an_override() {
        let sources = parsed_sources(&[("crates/example/src/plain/nested.rs", "")]);

        let overrides = include_module_overrides(&sources);

        assert_eq!(
            modules_at("crates/example/src/plain/nested.rs", &overrides),
            vec![module(&["plain", "nested"])]
        );
    }

    #[test]
    fn keeps_every_module_that_splices_the_same_file() {
        let sources = parsed_sources(&[
            (
                "crates/example/src/lib.rs",
                r#"#[path = "shared.rs"]
mod first;

#[path = "shared.rs"]
mod second;"#,
            ),
            ("crates/example/src/shared.rs", ""),
        ]);

        let overrides = include_module_overrides(&sources);

        assert_eq!(
            modules_at("crates/example/src/shared.rs", &overrides),
            vec![module(&["first"]), module(&["second"])]
        );
    }

    fn parsed_sources(sources: &[(&str, &str)]) -> Vec<ParsedSource> {
        let owned = sources
            .iter()
            .map(|(path, source)| (PathBuf::from(path), (*source).to_string()))
            .collect::<Vec<_>>();
        parse_owned_sources(&owned).expect("parse synthetic Rust sources")
    }

    fn modules_at(
        path: &str,
        overrides: &std::collections::BTreeMap<PathBuf, Vec<Vec<String>>>,
    ) -> Vec<Vec<String>> {
        let path = Path::new(path);
        let (_, default_module) = source_scope(path);
        source_modules(path, &default_module, overrides)
    }

    fn module(segments: &[&str]) -> Vec<String> {
        segments
            .iter()
            .map(|segment| (*segment).to_string())
            .collect()
    }
}
