//! The tests of a gated top-level module of a libtest integration test, read
//! from the files rustc loads for it.

use std::path::Path;

use syn::{
    ext::IdentExt,
    parse::{ParseStream, Parser},
    punctuated::Punctuated,
    token::Brace,
    Attribute, Ident, Item, ItemMod, Meta, Token,
};

use super::super::module_files::{hidden_wiring, included_file, DeclaredModule, ModuleContext};
use super::{attribute_gate, is_inner, normalize_all, parse_source, FeaturePredicate};

/// A top-level module of a libtest integration test that a feature gates.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct GatedModule {
    pub(crate) predicate: FeaturePredicate,
    pub(crate) tests: Vec<ModuleTest>,
}

/// A test function of a gated module, by the name libtest gives it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ModuleTest {
    pub(crate) name: String,
    /// The feature predicate of the `cfg`s on the test and on the modules
    /// between it and the gated module; `None` when it has none.
    pub(crate) gate: Option<FeaturePredicate>,
    pub(crate) ignored: bool,
}

/// The tests of the top-level module `item` of the crate root `root`. What
/// the walk cannot name fails closed: an item macro other than `include!`,
/// `macro_rules!` and `proptest!`, an attribute macro that may generate
/// tests, and a `cfg_attr` that makes an item a test, ignored, or gated.
pub(super) fn module_tests(root: &Path, item: &ItemMod) -> Result<Vec<ModuleTest>, String> {
    let mut walk = TestWalk { tests: Vec::new() };
    walk.module(root, &ModuleContext::mod_rs(root), item, "", &[])?;
    Ok(walk.tests)
}

struct TestWalk {
    tests: Vec<ModuleTest>,
}

impl TestWalk {
    /// The tests of the module `item`, declared in `file` within `context`
    /// below the module path `parent`, under the nested gates `gates`.
    fn module(
        &mut self,
        file: &Path,
        context: &ModuleContext,
        item: &ItemMod,
        parent: &str,
        gates: &[FeaturePredicate],
    ) -> Result<(), String> {
        let name = item.ident.unraw().to_string();
        let path = if parent.is_empty() {
            name.clone()
        } else {
            format!("{parent}::{name}")
        };
        let declaration = context
            .declare(item, Path::is_file)
            .map_err(|error| source_error(file, &error))?;
        let mut gates = gates.to_vec();
        // The gated module's own gate is the unit's; only nested ones count.
        if !parent.is_empty() {
            gates.extend(item_gate(&item.attrs, file, &format!("module `{path}`"))?);
        }
        match declaration.module {
            DeclaredModule::Inline(inner) => {
                let items = &item.content.as_ref().expect("an inline module").1;
                self.items(file, &inner, items, &path, &gates)
            }
            DeclaredModule::File(module_file, inner) => {
                let source = parse_source(&module_file)?;
                if !parent.is_empty() {
                    let attributes = source.attrs.iter().filter(|attribute| is_inner(attribute));
                    let scope = format!("module `{path}` inner");
                    gates.extend(attribute_gate(attributes, &module_file, &scope)?);
                }
                self.items(&module_file, &inner, &source.items, &path, &gates)
            }
        }
    }

    fn items(
        &mut self,
        file: &Path,
        context: &ModuleContext,
        items: &[Item],
        path: &str,
        gates: &[FeaturePredicate],
    ) -> Result<(), String> {
        for item in items {
            match item {
                Item::Mod(module) => self.module(file, context, module, path, gates)?,
                Item::Fn(function) => {
                    let name = function.sig.ident.unraw().to_string();
                    self.function(file, &function.attrs, &name, path, gates)?;
                }
                Item::Macro(item) => self.item_macro(file, item, path, gates)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// Records the function `name` of module `path` when `attributes` make
    /// it a test.
    fn function(
        &mut self,
        file: &Path,
        attributes: &[Attribute],
        name: &str,
        path: &str,
        gates: &[FeaturePredicate],
    ) -> Result<(), String> {
        let name = format!("{path}::{name}");
        let scope = format!("function `{name}`");
        reject_conditional_test(attributes, file, &scope)?;
        if let Some(generator) = attributes.iter().find_map(test_generator) {
            return Err(source_error(
                file,
                &format!(
                    "{scope} attribute `{generator}` may generate tests, which cannot be modeled"
                ),
            ));
        }
        if !attributes.iter().any(is_test_attribute) {
            return Ok(());
        }
        let gate = attribute_gate(attributes, file, &scope)?;
        self.tests.push(ModuleTest {
            gate: normalize_all(gates.iter().cloned().chain(gate).collect()),
            ignored: attributes
                .iter()
                .any(|attribute| attribute.path().is_ident("ignore")),
            name,
        });
        Ok(())
    }

    fn item_macro(
        &mut self,
        file: &Path,
        item: &syn::ItemMacro,
        path: &str,
        gates: &[FeaturePredicate],
    ) -> Result<(), String> {
        let mac = &item.mac;
        let macro_name = mac
            .path
            .segments
            .last()
            .map(|segment| segment.ident.unraw().to_string())
            .unwrap_or_default();
        let scope = format!("macro `{macro_name}!` in module `{path}`");
        let gated = |gates: &[FeaturePredicate]| -> Result<Vec<FeaturePredicate>, String> {
            let mut gates = gates.to_vec();
            gates.extend(item_gate(&item.attrs, file, &scope)?);
            Ok(gates)
        };
        if let Some((_, included)) = included_file(file, mac) {
            let gates = gated(gates)?;
            let source = parse_source(&included)?;
            let context = ModuleContext::mod_rs(&included);
            return self.items(&included, &context, &source.items, path, &gates);
        }
        if let Some(hidden) = hidden_wiring(mac) {
            return Err(source_error(
                file,
                &format!("{scope} wraps {hidden}, which cannot be resolved"),
            ));
        }
        match macro_name.as_str() {
            // A definition expands to nothing where it stands.
            "macro_rules" => Ok(()),
            "proptest" => {
                let gates = gated(gates)?;
                let functions = proptest_functions(mac)
                    .map_err(|error| source_error(file, &format!("{scope}: {error}")))?;
                for (attributes, name) in functions {
                    self.function(file, &attributes, &name, path, &gates)?;
                }
                Ok(())
            }
            _ => Err(source_error(
                file,
                &format!("{scope} may expand to tests or modules, which cannot be modeled"),
            )),
        }
    }
}

/// The feature predicate of an item's `cfg`s, rejecting a `cfg_attr` that
/// could make an item a test or ignore it.
fn item_gate(
    attributes: &[Attribute],
    file: &Path,
    scope: &str,
) -> Result<Option<FeaturePredicate>, String> {
    reject_conditional_test(attributes, file, scope)?;
    attribute_gate(attributes, file, scope)
}

fn reject_conditional_test(
    attributes: &[Attribute],
    file: &Path,
    scope: &str,
) -> Result<(), String> {
    match attributes
        .iter()
        .find_map(|attribute| conditional_test_attribute(&attribute.meta))
    {
        Some(name) => Err(source_error(
            file,
            &format!("{scope} `cfg_attr` that sets `{name}` is not modeled"),
        )),
        None => Ok(()),
    }
}

/// `test` or `ignore` when a `cfg_attr`, at any nesting depth, sets it.
fn conditional_test_attribute(meta: &Meta) -> Option<&'static str> {
    let Meta::List(list) = meta else {
        return None;
    };
    if !list.path.is_ident("cfg_attr") {
        return None;
    }
    let nested = list
        .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
        .ok()?;
    nested.iter().skip(1).find_map(|meta| {
        let path = meta.path();
        if path.is_ident("ignore") {
            Some("ignore")
        } else if path
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "test")
        {
            Some("test")
        } else {
            conditional_test_attribute(meta)
        }
    })
}

/// `#[test]` and the test attributes of async runtimes, such as
/// `#[tokio::test]`.
fn is_test_attribute(attribute: &Attribute) -> bool {
    attribute
        .path()
        .segments
        .last()
        .is_some_and(|segment| segment.ident == "test")
}

/// An attribute other than a test attribute whose name says it makes
/// tests, such as `#[test_case(..)]` or `#[rstest]`.
fn test_generator(attribute: &Attribute) -> Option<String> {
    let name = attribute.path().segments.last()?.ident.unraw().to_string();
    (name != "test" && name.contains("test")).then_some(name)
}

/// The attributes and names of the functions a `proptest!` block defines,
/// each of which it expands to a function of the same name.
fn proptest_functions(mac: &syn::Macro) -> syn::Result<Vec<(Vec<Attribute>, String)>> {
    let parser = |input: ParseStream<'_>| {
        input.call(Attribute::parse_inner)?;
        let mut functions = Vec::new();
        while !input.is_empty() {
            let attributes = input.call(Attribute::parse_outer)?;
            input.parse::<Token![fn]>()?;
            let name = input.call(Ident::parse_any)?.unraw().to_string();
            // The arguments hold proptest's own syntax; the body ends it.
            while !input.peek(Brace) {
                skip_token_tree(input)?;
            }
            skip_token_tree(input)?;
            functions.push((attributes, name));
        }
        Ok(functions)
    };
    parser.parse2(mac.tokens.clone())
}

fn skip_token_tree(input: ParseStream<'_>) -> syn::Result<()> {
    input.step(|cursor| {
        cursor
            .token_tree()
            .map(|(_, next)| ((), next))
            .ok_or_else(|| cursor.error("expected a function body"))
    })
}

fn source_error(file: &Path, message: &str) -> String {
    format!("parse Cargo target source {}: {message}", file.display())
}
