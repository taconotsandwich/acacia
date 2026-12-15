//! The tests of a libtest integration test and its top-level modules, read
//! from the files rustc loads for them.

use std::path::{Path, PathBuf};

use acacia_module_files::{DeclaredModule, ModuleContext, hidden_wiring, included_file, is_ident};
use syn::{
    Attribute, Ident, Item, ItemMod, Meta, Token,
    ext::IdentExt,
    parse::{ParseStream, Parser},
    punctuated::Punctuated,
    token::Brace,
};

use super::super::CargoInventoryError;
use super::{
    FeaturePredicate, attribute_gate, is_inner,
    item_macros::{ItemMacros, MacroLibraries, Refusal},
    normalize_all, parse_source,
};

/// A top-level module of a libtest integration test that a feature gates.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GatedModule {
    pub predicate: FeaturePredicate,
    pub tests: Vec<ModuleTest>,
}

/// A test function, by the name libtest gives it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleTest {
    pub name: String,
    /// The feature predicate of the `cfg`s on the test and on the modules
    /// and `include!`s between it and its top-level module, or the crate
    /// root when it is in none; `None` when it has none.
    pub gate: Option<FeaturePredicate>,
    pub ignored: bool,
}

/// A top-level `mod` item of a crate root, with the file and the context
/// that declare it and the gates of the `include!`s that splice it into
/// the root.
pub(super) struct TopModule {
    pub(super) file: PathBuf,
    pub(super) context: ModuleContext,
    pub(super) item: ItemMod,
    pub(super) gates: Vec<FeaturePredicate>,
}

/// The tests the crate root `root`, whose items are `items`, holds outside
/// its top-level modules, and those modules. What the walk cannot name
/// fails closed: an item macro other than `include!`, `macro_rules!`,
/// `prop_compose!`, `proptest!` and one `macros` shows adds no test or
/// module, an attribute macro that may generate tests, and a `cfg_attr`
/// that makes an item a test, ignored, or gated.
pub(super) fn root_tests(
    root: &Path,
    items: &[Item],
    macros: &ItemMacros<'_>,
) -> Result<(Vec<ModuleTest>, Vec<TopModule>), CargoInventoryError> {
    let mut walk = TestWalk {
        tests: Vec::new(),
        top: Some(Vec::new()),
        macros,
    };
    walk.items(root, &ModuleContext::mod_rs(root), items, "", &[])?;
    Ok((walk.tests, walk.top.unwrap_or_default()))
}

/// The tests of the top-level module `module`, as [`root_tests`] reads them.
pub(super) fn module_tests(
    module: &TopModule,
    macros: &ItemMacros<'_>,
) -> Result<Vec<ModuleTest>, CargoInventoryError> {
    let mut walk = TestWalk {
        tests: Vec::new(),
        top: None,
        macros,
    };
    walk.module(&module.file, &module.context, &module.item, "", &[])?;
    Ok(walk.tests)
}

/// Whether this root can contain the full libtest name without walking a
/// production module. A matching module namespace remains unknown; root
/// macros and attributes use the same fail-closed reader as the inventory,
/// resolving workspace macros through `libraries`.
pub fn possibly_contains_test(
    root: &Path,
    name: &str,
    libraries: &MacroLibraries,
) -> Result<bool, CargoInventoryError> {
    let source = parse_source(root)?;
    let macros = ItemMacros::new(root, libraries);
    let (tests, modules) = root_tests(root, &source.items, &macros)?;
    Ok(tests.iter().any(|test| test.name == name)
        || modules.iter().any(|module| {
            name.strip_prefix(&module.item.ident.unraw().to_string())
                .is_some_and(|rest| rest.starts_with("::"))
        }))
}

/// The libtest name of the first test the crate root `root` holds, in the
/// root or in any module it declares, read as [`root_tests`] reads them;
/// `None` when it holds none.
pub fn first_test(root: &Path, libraries: &MacroLibraries) -> Result<Option<String>, CargoInventoryError> {
    let source = parse_source(root)?;
    let macros = ItemMacros::new(root, libraries);
    let (tests, modules) = root_tests(root, &source.items, &macros)?;
    if let Some(test) = tests.into_iter().next() {
        return Ok(Some(test.name));
    }
    for module in &modules {
        if let Some(test) = module_tests(module, &macros)?.into_iter().next() {
            return Ok(Some(test.name));
        }
    }
    Ok(None)
}

struct TestWalk<'a> {
    tests: Vec<ModuleTest>,
    /// The top-level modules, collected instead of walked.
    top: Option<Vec<TopModule>>,
    macros: &'a ItemMacros<'a>,
}

impl TestWalk<'_> {
    /// The tests of the module `item`, declared in `file` within `context`
    /// below the module path `parent`, under the nested gates `gates`.
    fn module(
        &mut self,
        file: &Path,
        context: &ModuleContext,
        item: &ItemMod,
        parent: &str,
        gates: &[FeaturePredicate],
    ) -> Result<(), CargoInventoryError> {
        let name = item.ident.unraw().to_string();
        let path = if parent.is_empty() {
            name.clone()
        } else {
            format!("{parent}::{name}")
        };
        let declaration =
            context
                .declare(item, Path::is_file)
                .map_err(|source| CargoInventoryError::ModuleDeclare {
                    path: file.to_path_buf(),
                    source,
                })?;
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
    ) -> Result<(), CargoInventoryError> {
        for item in items {
            match item {
                Item::Mod(module) => match self.top.as_mut().filter(|_| path.is_empty()) {
                    Some(top) => top.push(TopModule {
                        file: file.to_path_buf(),
                        context: context.clone(),
                        item: module.clone(),
                        gates: gates.to_vec(),
                    }),
                    None => self.module(file, context, module, path, gates)?,
                },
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
    ) -> Result<(), CargoInventoryError> {
        let name = if path.is_empty() {
            name.to_owned()
        } else {
            format!("{path}::{name}")
        };
        let scope = format!("function `{name}`");
        reject_conditional_test(attributes, file, &scope)?;
        if let Some(generator) = attributes.iter().find_map(test_generator) {
            return Err(source_error(
                file,
                &format!("{scope} attribute `{generator}` may generate tests, which cannot be modeled"),
            ));
        }
        if !attributes.iter().any(is_test_attribute) {
            return Ok(());
        }
        let gate = attribute_gate(attributes, file, &scope)?;
        self.tests.push(ModuleTest {
            gate: normalize_all(gates.iter().cloned().chain(gate).collect()),
            ignored: attributes.iter().any(|attribute| is_ident(attribute.path(), "ignore")),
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
    ) -> Result<(), CargoInventoryError> {
        let mac = &item.mac;
        let macro_name = mac
            .path
            .segments
            .last()
            .map(|segment| segment.ident.unraw().to_string())
            .unwrap_or_default();
        let scope = if path.is_empty() {
            format!("macro `{macro_name}!` in the crate root")
        } else {
            format!("macro `{macro_name}!` in module `{path}`")
        };
        let gated = |gates: &[FeaturePredicate]| -> Result<Vec<FeaturePredicate>, CargoInventoryError> {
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
            // A definition expands to nothing where it stands, and a
            // proptest strategy to a function that returns it.
            "macro_rules" | "prop_compose" => Ok(()),
            "proptest" => {
                let gates = gated(gates)?;
                let functions = proptest_functions(mac).map_err(|source| CargoInventoryError::ProptestSyntax {
                    path: file.to_path_buf(),
                    scope: scope.clone(),
                    source,
                })?;
                for (attributes, name) in functions {
                    self.function(file, &attributes, &name, path, &gates)?;
                }
                Ok(())
            }
            _ => match self.macros.check(&mac.path) {
                Ok(()) => Ok(()),
                Err(Refusal::Unresolved) => Err(source_error(
                    file,
                    &format!("{scope} may expand to tests or modules, which cannot be modeled"),
                )),
                Err(Refusal::Holds(found)) => Err(source_error(
                    file,
                    &format!("{scope} may expand to tests or modules, which cannot be modeled: {found}"),
                )),
            },
        }
    }
}

/// The feature predicate of an item's `cfg`s, rejecting a `cfg_attr` that
/// could make an item a test or ignore it.
fn item_gate(
    attributes: &[Attribute],
    file: &Path,
    scope: &str,
) -> Result<Option<FeaturePredicate>, CargoInventoryError> {
    reject_conditional_test(attributes, file, scope)?;
    attribute_gate(attributes, file, scope)
}

fn reject_conditional_test(attributes: &[Attribute], file: &Path, scope: &str) -> Result<(), CargoInventoryError> {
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
    if !is_ident(&list.path, "cfg_attr") {
        return None;
    }
    let nested = list
        .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
        .ok()?;
    nested.iter().skip(1).find_map(|meta| {
        let path = meta.path();
        if is_ident(path, "ignore") {
            Some("ignore")
        } else if path
            .segments
            .last()
            .is_some_and(|segment| segment.ident.unraw() == "test")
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
        .is_some_and(|segment| segment.ident.unraw() == "test")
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

fn source_error(file: &Path, message: &str) -> CargoInventoryError {
    CargoInventoryError::SourceModel {
        path: file.to_path_buf(),
        message: message.to_owned(),
    }
}
