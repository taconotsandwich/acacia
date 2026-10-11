use std::collections::BTreeSet;

use syn::{Attribute, Item, Meta, Token, Visibility, punctuated::Punctuated};

use super::{
    FunctionId, ParsedSource, has_test_attribute, source_scope,
    test_inventory::{DeclaredModules, source_modules},
};

pub(super) fn production_apis(
    sources: &[ParsedSource],
    modules: &DeclaredModules,
) -> BTreeSet<FunctionId> {
    let mut apis = BTreeSet::new();
    let mut test_modules = BTreeSet::new();
    for source in sources {
        let (scope, default) = source_scope(&source.path);
        for module in source_modules(&source.path, &default, modules) {
            collect_test_modules(&scope, &module, &source.syntax.items, &mut test_modules);
        }
    }
    for source in sources {
        if test_configuration(&source.syntax.attrs)
            || source.path.components().any(|part| {
                part.as_os_str()
                    .to_str()
                    .is_some_and(|name| name == "tests" || name.eq_ignore_ascii_case("fixtures"))
            })
        {
            continue;
        }
        let (scope, default) = source_scope(&source.path);
        for module in source_modules(&source.path, &default, modules) {
            if !module
                .iter()
                .any(|part| matches!(part.as_str(), "test" | "tests"))
                && !test_modules
                    .iter()
                    .any(|(test_scope, prefix)| test_scope == &scope && module.starts_with(prefix))
            {
                collect(&scope, &module, &source.syntax.items, &mut apis);
            }
        }
    }
    apis
}

fn collect_test_modules(
    scope: &str,
    module: &[String],
    items: &[Item],
    test_modules: &mut BTreeSet<(String, Vec<String>)>,
) {
    for item in items {
        if let Item::Mod(nested) = item {
            let mut path = module.to_vec();
            path.push(nested.ident.to_string());
            if test_configuration(&nested.attrs) {
                test_modules.insert((scope.to_owned(), path.clone()));
            }
            if let Some((_, items)) = &nested.content {
                collect_test_modules(scope, &path, items, test_modules);
            }
        }
    }
}

fn collect(scope: &str, module: &[String], items: &[Item], apis: &mut BTreeSet<FunctionId>) {
    for item in items {
        match item {
            Item::Fn(function)
                if matches!(function.vis, Visibility::Public(_))
                    && !test_configuration(&function.attrs) =>
            {
                apis.insert(FunctionId {
                    scope: scope.to_owned(),
                    module: module.to_vec(),
                    name: function.sig.ident.to_string(),
                });
            }
            Item::Mod(nested)
                if !test_configuration(&nested.attrs)
                    && !matches!(nested.ident.to_string().as_str(), "test" | "tests") =>
            {
                if let Some((_, items)) = &nested.content {
                    let mut module = module.to_vec();
                    module.push(nested.ident.to_string());
                    collect(scope, &module, items, apis);
                }
            }
            _ => {}
        }
    }
}

fn test_configuration(attributes: &[Attribute]) -> bool {
    has_test_attribute(attributes)
        || attributes.iter().any(|attribute| {
            (attribute.path().is_ident("cfg") || attribute.path().is_ident("cfg_attr"))
                && attribute
                    .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                    .is_ok_and(|items| items.iter().any(mentions_test))
        })
}

fn mentions_test(meta: &Meta) -> bool {
    match meta {
        Meta::Path(path) => path.is_ident("test"),
        Meta::List(list) => list
            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            .is_ok_and(|items| items.iter().any(mentions_test)),
        Meta::NameValue(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::inventory_from_sources;

    #[test]
    fn exported_generator_output_is_an_executed_api_contract() {
        let inventory = inventory_from_sources(&[
            ("crates/example/src/lib.rs", r#"
fn template() -> &'static str { include_str!("runtime.js") }
pub fn generate(input: &str) -> String { format!("{}{}", template(), input) }
#[cfg(test)] mod tests {
    #[test] fn generated_output() { assert!(super::generate("input").contains("input")); }
    #[test] fn implementation_inspection() { assert!(include_str!("runtime.js").contains("input")); }
    #[test] fn private_helper_inspection() { assert!(super::template().contains("input")); }
}
"#),
            ("crates/example/src/runtime.js", ""),
        ]).unwrap();
        assert_eq!(
            inventory,
            [
                (
                    "crates/example/src/lib.rs".into(),
                    "tests::implementation_inspection".into()
                ),
                (
                    "crates/example/src/lib.rs".into(),
                    "tests::private_helper_inspection".into()
                ),
            ]
        );
    }

    #[test]
    fn public_test_helpers_cannot_hide_inspections() {
        let inventory = inventory_from_sources(&[
            (
                "crates/example/src/lib.rs",
                r#"
#[cfg(test)] #[path = "helper.rs"] mod support;
#[cfg(test)] pub fn source() -> &'static str { include_str!("engine.rs") }
#[test] fn inline_helper() { assert!(source().contains("expected")); }
#[test] fn external_helper() { assert!(support::source().contains("expected")); }
#[cfg_attr(feature = "testing", cfg(test))]
pub fn conditional_source() -> &'static str { include_str!("engine.rs") }
#[test] fn conditional_helper() { assert!(conditional_source().contains("expected")); }
#[tokio::test] pub async fn public_async_test() { assert!(include_str!("engine.rs").contains("expected")); }
"#,
            ),
            (
                "crates/example/src/helper.rs",
                r#"
pub fn source() -> &'static str { include_str!("engine.rs") }
"#,
            ),
            ("crates/example/src/engine.rs", ""),
        ])
        .unwrap();
        assert_eq!(
            inventory,
            [
                (
                    "crates/example/src/lib.rs".into(),
                    "conditional_helper".into()
                ),
                ("crates/example/src/lib.rs".into(), "external_helper".into()),
                ("crates/example/src/lib.rs".into(), "inline_helper".into()),
                (
                    "crates/example/src/lib.rs".into(),
                    "public_async_test".into()
                ),
            ]
        );
    }
}
