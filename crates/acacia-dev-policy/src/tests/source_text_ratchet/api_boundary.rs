use std::collections::BTreeSet;

use syn::{Attribute, Ident, Item, Meta, Token, Type, Visibility, punctuated::Punctuated};

use super::{
    FunctionId, ParsedSource, has_test_attribute, source_scope,
    test_inventory::{DeclaredModules, source_modules},
};

pub(super) fn production_apis(sources: &[ParsedSource], modules: &DeclaredModules) -> BTreeSet<FunctionId> {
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
            if !module.iter().any(|part| matches!(part.as_str(), "test" | "tests"))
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
                if matches!(function.vis, Visibility::Public(_)) && !test_configuration(&function.attrs) =>
            {
                apis.insert(api(scope, module, &function.sig.ident));
            }
            Item::Const(constant)
                if matches!(constant.vis, Visibility::Public(_))
                    && !test_configuration(&constant.attrs)
                    && !holds_text(&constant.ty) =>
            {
                apis.insert(api(scope, module, &constant.ident));
            }
            Item::Static(item)
                if matches!(item.vis, Visibility::Public(_))
                    && !test_configuration(&item.attrs)
                    && !holds_text(&item.ty) =>
            {
                apis.insert(api(scope, module, &item.ident));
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

fn api(scope: &str, module: &[String], name: &Ident) -> FunctionId {
    FunctionId {
        scope: scope.to_owned(),
        module: module.to_vec(),
        name: name.to_string(),
    }
}

/// Whether a value of `ty` holds text, as `include_str!` gives. Such a
/// constant is the source itself, not a product of it, so reading it stays
/// a source inspection.
fn holds_text(ty: &Type) -> bool {
    match ty {
        Type::Reference(reference) => holds_text(&reference.elem),
        Type::Slice(slice) => holds_text(&slice.elem),
        Type::Array(array) => holds_text(&array.elem),
        Type::Tuple(tuple) => tuple.elems.iter().any(holds_text),
        Type::Path(path) => path.path.is_ident("str"),
        _ => false,
    }
}

fn test_configuration(attributes: &[Attribute]) -> bool {
    has_test_attribute(attributes)
        || attributes.iter().any(|attribute| {
            acacia_dev_catalog::source_modules::requires_test(attribute)
                || (attribute.path().is_ident("cfg_attr")
                    && attribute
                        .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                        .is_ok_and(|items| items.iter().skip(1).any(applied_meta_requires_test)))
        })
}

fn applied_meta_requires_test(meta: &Meta) -> bool {
    match meta {
        Meta::Path(path) => path.segments.last().is_some_and(|segment| segment.ident == "test"),
        Meta::List(list) if list.path.is_ident("cfg") => list
            .parse_args::<Meta>()
            .is_ok_and(|inner| cfg_predicate_requires_test(&inner)),
        Meta::List(_) | Meta::NameValue(_) => false,
    }
}

fn cfg_predicate_requires_test(meta: &Meta) -> bool {
    match meta {
        Meta::Path(path) => path.is_ident("test"),
        Meta::List(list) if list.path.is_ident("all") => list
            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            .is_ok_and(|items| items.iter().any(cfg_predicate_requires_test)),
        Meta::List(list) if list.path.is_ident("any") => list
            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            .is_ok_and(|items| !items.is_empty() && items.iter().all(cfg_predicate_requires_test)),
        Meta::List(_) | Meta::NameValue(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::inventory_from_sources;

    #[test]
    fn exported_generator_output_is_an_executed_api_contract() {
        let inventory = inventory_from_sources(&[
            (
                "crates/example/src/lib.rs",
                r#"
fn template() -> &'static str { include_str!("runtime.js") }
pub fn generate(input: &str) -> String { format!("{}{}", template(), input) }
#[cfg(test)] mod tests {
    #[test] fn generated_output() { assert!(super::generate("input").contains("input")); }
    #[test] fn implementation_inspection() { assert!(include_str!("runtime.js").contains("input")); }
    #[test] fn private_helper_inspection() { assert!(super::template().contains("input")); }
}
"#,
            ),
            ("crates/example/src/runtime.js", ""),
        ])
        .unwrap();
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
                ("crates/example/src/lib.rs".into(), "conditional_helper".into()),
                ("crates/example/src/lib.rs".into(), "external_helper".into()),
                ("crates/example/src/lib.rs".into(), "inline_helper".into()),
                ("crates/example/src/lib.rs".into(), "public_async_test".into()),
            ]
        );
    }

    #[test]
    fn a_public_constant_is_a_product_unless_it_holds_the_text() {
        let inventory = inventory_from_sources(&[
            (
                "crates/example/src/lib.rs",
                r#"
pub const SOURCE: &str = include_str!("shader.wgsl");
pub static SOURCE_ARRAY: [&str; 1] = [SOURCE];
pub const SOURCES: &[(&str, &str)] = &[("shader", SOURCE)];
pub struct Set { pub source: &'static str }
pub const SETS: &[Set] = &[Set { source: SOURCE }];
const PRIVATE_SETS: &[Set] = &[Set { source: SOURCE }];
#[cfg(test)] mod tests {
    fn library() -> usize { crate::SETS.len() }
    #[test] fn builds_the_sets() { assert_eq!(library(), 1); }
    #[test] fn reads_the_text() { assert!(crate::SOURCE.contains("main")); }
    #[test] fn reads_the_text_array() { assert!(crate::SOURCE_ARRAY[0].contains("main")); }
    #[test] fn reads_the_text_pairs() { assert!(crate::SOURCES[0].1.contains("main")); }
    #[test] fn reads_private_sets() { assert_eq!(crate::PRIVATE_SETS.len(), 1); }
}
"#,
            ),
            ("crates/example/src/shader.wgsl", ""),
        ])
        .unwrap();
        assert_eq!(
            inventory,
            [
                ("crates/example/src/lib.rs".into(), "tests::reads_private_sets".into()),
                ("crates/example/src/lib.rs".into(), "tests::reads_the_text".into()),
                ("crates/example/src/lib.rs".into(), "tests::reads_the_text_array".into()),
                ("crates/example/src/lib.rs".into(), "tests::reads_the_text_pairs".into()),
            ]
        );
    }

    #[test]
    fn mixed_production_and_test_cfg_any_keeps_production_api_boundary() {
        let inventory = inventory_from_sources(&[
            (
                "crates/example/src/lib.rs",
                r#"
#[cfg(any(feature = "shader-authoring", all(test, feature = "runtime-render")))]
pub mod shader_registry;
#[cfg(any(test, all(test, unix)))]
pub mod test_only;
#[cfg(test)] mod tests {
    #[test] fn uses_prod_api() { let _ = crate::shader_registry::variant_sets(); }
    #[test] fn uses_test_only() { assert!(crate::test_only::source().contains("expected")); }
}
"#,
            ),
            (
                "crates/example/src/shader_registry.rs",
                r#"
const DATA: &str = include_str!("shader.wgsl");
pub const fn variant_sets() -> &'static str { DATA }
"#,
            ),
            (
                "crates/example/src/test_only.rs",
                r#"
pub fn source() -> &'static str { include_str!("shader.wgsl") }
"#,
            ),
            ("crates/example/src/shader.wgsl", ""),
        ])
        .unwrap();
        assert_eq!(
            inventory,
            [("crates/example/src/lib.rs".into(), "tests::uses_test_only".into())]
        );
    }
}
