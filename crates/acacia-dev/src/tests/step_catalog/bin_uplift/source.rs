//! The items a workspace target compiles: the root file Cargo metadata names
//! for it, then every module it declares, by `#[path]` or by the 2018 layout,
//! and every item-level `include!` of a literal path, transitively. Only
//! proven test-only gates are projected; other configurations retain their union.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use syn::punctuated::Punctuated;
use syn::visit::Visit;
use syn::{Expr, ImplItem, Item as SynItem, Lit, Meta, Token, TraitItem};

use super::names::{flatten, Names};
use crate::source_modules::requires_test;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Kind {
    Fn,
    /// A `const` or `static`.
    Value,
    /// A `macro_rules!` definition.
    Macro,
    /// An item-level macro call, such as one that declares tests.
    Anonymous,
}

/// Whether a test carries `#[ignore]`: never, always, or under a
/// `cfg_attr` the source alone cannot settle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Ignored {
    Never,
    Always,
    Sometimes,
}

/// How a function is a test.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Test {
    pub(super) ignored: Ignored,
    /// Whether libtest names it after its module path and itself, as for
    /// `#[test]` and any attribute spelled `test`, such as `#[tokio::test]`.
    /// Another test attribute, such as `#[test_case]`, declares tests under
    /// names only it knows.
    pub(super) named: bool,
}

#[derive(Debug)]
pub(super) struct Item {
    pub(super) module: Vec<String>,
    pub(super) name: String,
    /// The type, and the trait, an associated item belongs to.
    pub(super) owners: Vec<String>,
    pub(super) kind: Kind,
    pub(super) test: Option<Test>,
    /// Present only when this crate itself is compiled for testing.
    pub(super) test_only: bool,
    pub(super) private: bool,
    /// The type parameters in scope: a path through one names an
    /// associated item of whatever type it stands for.
    pub(super) generics: Vec<String>,
    /// Whether it takes `self`, so a method call can reach it.
    pub(super) receiver: bool,
    /// The names in its signature, or in a constant's type: the types its
    /// callers hand it and it hands back.
    pub(super) signature: BTreeSet<String>,
    /// Exact free-function return path; unsupported type syntax stays unknown.
    pub(super) returns: Option<Vec<String>>,
    pub(super) names: Names,
}

/// A compiled target's items, each module's `use` declarations as (local
/// name, path), a glob as (`*`, path), and each type it defines with the
/// names its fields, variants or alias spell.
#[derive(Debug, Default)]
pub(super) struct Unit {
    pub(super) items: Vec<Item>,
    pub(super) uses: BTreeMap<Vec<String>, Vec<(String, Vec<String>)>>,
    pub(super) opaque_imports: BTreeSet<Vec<String>>,
    pub(super) types: BTreeMap<String, BTreeSet<String>>,
    /// Lexical type-namespace declarations, retaining every cfg alternative.
    pub(super) declarations: BTreeMap<Vec<String>, BTreeSet<String>>,
}

/// Every path segment a piece of syntax spells, type arguments among them.
#[derive(Default)]
struct Spelled(BTreeSet<String>);

impl<'ast> Visit<'ast> for Spelled {
    fn visit_path_segment(&mut self, segment: &'ast syn::PathSegment) {
        self.0.insert(segment.ident.to_string());
        syn::visit::visit_path_segment(self, segment);
    }
}

fn spelled(visit: impl FnOnce(&mut Spelled)) -> BTreeSet<String> {
    let mut spelled = Spelled::default();
    visit(&mut spelled);
    spelled.0
}

pub(super) fn unit(root: &Path) -> Result<Unit, String> {
    let mut unit = Unit::default();
    // A crate root declares its modules beside itself, as a `mod.rs` does.
    visit_file(root, &folder(root), &[], false, false, &mut unit)?;
    Ok(unit)
}

/// The items of a crate root whose text is `text` and whose modules are all
/// inline.
pub(super) fn unit_of(text: &str) -> Result<Unit, String> {
    let syntax = syn::parse_file(text).map_err(|error| format!("parse: {error}"))?;
    let mut unit = Unit::default();
    let at = Place {
        file: Path::new("lib.rs"),
        children: Path::new(""),
        paths: Path::new(""),
        module: &[],
        test_only: syntax.attrs.iter().any(requires_test),
        api_unknown: unknown_api_attributes(&syntax.attrs),
    };
    visit_items(&syntax.items, &at, &mut unit)?;
    Ok(unit)
}

fn folder(file: &Path) -> PathBuf {
    file.parent().unwrap_or(Path::new("")).to_path_buf()
}

fn parse(file: &Path) -> Result<syn::File, String> {
    let text = std::fs::read_to_string(file)
        .map_err(|error| format!("read {}: {error}", file.display()))?;
    syn::parse_file(&text).map_err(|error| format!("parse {}: {error}", file.display()))
}

/// Reads `file`, whose `mod x;` declarations find `x` in `children`.
fn visit_file(
    file: &Path,
    children: &Path,
    module: &[String],
    test_only: bool,
    api_unknown: bool,
    unit: &mut Unit,
) -> Result<(), String> {
    let syntax = parse(file)?;
    let at = Place {
        file,
        children,
        paths: &folder(file),
        module,
        test_only: test_only || syntax.attrs.iter().any(requires_test),
        api_unknown: api_unknown || unknown_api_attributes(&syntax.attrs),
    };
    visit_items(&syntax.items, &at, unit)
}

/// `children` is where `mod x;` finds `x.rs` or `x/mod.rs`; `paths` is where
/// `#[path]` resolves, the file's folder or, inside an inline module, that
/// module's folder.
struct Place<'a> {
    file: &'a Path,
    children: &'a Path,
    paths: &'a Path,
    module: &'a [String],
    test_only: bool,
    api_unknown: bool,
}

fn visit_items(items: &[SynItem], at: &Place<'_>, unit: &mut Unit) -> Result<(), String> {
    for syntax in items {
        let attributes: &[syn::Attribute] = match syntax {
            SynItem::Mod(item) => &item.attrs,
            SynItem::Macro(item) => &item.attrs,
            SynItem::Fn(item) => &item.attrs,
            SynItem::Const(item) => &item.attrs,
            SynItem::Static(item) => &item.attrs,
            SynItem::Impl(item) => &item.attrs,
            SynItem::Trait(item) => &item.attrs,
            _ => &[],
        };
        let context = Place {
            test_only: at.test_only || attributes.iter().any(requires_test),
            api_unknown: at.api_unknown || unknown_api_attributes(attributes),
            ..*at
        };
        let at = &context;
        let declared = match syntax {
            SynItem::Struct(item) => Some(&item.ident),
            SynItem::Enum(item) => Some(&item.ident),
            SynItem::Union(item) => Some(&item.ident),
            SynItem::Type(item) => Some(&item.ident),
            SynItem::Trait(item) => Some(&item.ident),
            SynItem::TraitAlias(item) => Some(&item.ident),
            SynItem::Mod(item) => Some(&item.ident),
            _ => None,
        };
        if let Some(name) = declared {
            unit.declarations
                .entry(at.module.to_vec())
                .or_default()
                .insert(name.to_string());
        }
        let item = |name: String, owners: Vec<String>, kind, test, generics, receiver, names| {
            Item {
                module: at.module.to_vec(),
                name,
                owners,
                kind,
                test,
                test_only: at.test_only,
                private: matches!(syntax, SynItem::Fn(function) if matches!(function.vis, syn::Visibility::Inherited)),
                generics,
                receiver,
                signature: BTreeSet::new(),
                returns: None,
                names,
            }
        };
        let typed = |item: Item, signature| Item { signature, ..item };
        let gated = |mut item: Item, attributes: &[syn::Attribute]| {
            item.test_only |= attributes.iter().any(requires_test);
            item
        };
        match syntax {
            SynItem::Mod(module) => {
                let name = module.ident.to_string();
                let inner = at.children.join(&name);
                let mut path = at.module.to_vec();
                path.push(name.clone());
                if let Some((_, content)) = &module.content {
                    let nested = Place {
                        file: at.file,
                        children: &inner,
                        paths: &inner,
                        module: &path,
                        test_only: at.test_only,
                        api_unknown: at.api_unknown,
                    };
                    visit_items(content, &nested, unit)?;
                } else if let Some(file) = path_attribute(&module.attrs) {
                    // Rust reads a `#[path]` file as a `mod.rs`: its modules
                    // sit beside it.
                    let target = at.paths.join(file);
                    visit_file(
                        &target,
                        &folder(&target),
                        &path,
                        at.test_only,
                        at.api_unknown,
                        unit,
                    )?;
                } else {
                    let flat = at.children.join(format!("{name}.rs"));
                    let target = if flat.is_file() {
                        flat
                    } else {
                        inner.join("mod.rs")
                    };
                    visit_file(&target, &inner, &path, at.test_only, at.api_unknown, unit)?;
                }
            }
            SynItem::Macro(call) if call.mac.path.is_ident("include") => {
                // A path built by other macros, such as one under `OUT_DIR`,
                // names a generated file outside the tree.
                let Ok(path) = call.mac.parse_body::<syn::LitStr>() else {
                    continue;
                };
                let target = folder(at.file).join(path.value());
                let syntax = parse(&target)?;
                // The included items join the including module, and their
                // `#[path]` resolves beside the included file.
                let included = Place {
                    file: &target,
                    paths: &folder(&target),
                    test_only: at.test_only || syntax.attrs.iter().any(requires_test),
                    api_unknown: at.api_unknown || unknown_api_attributes(&syntax.attrs),
                    ..*at
                };
                visit_items(&syntax.items, &included, unit)?;
            }
            SynItem::Macro(call) => {
                let names = Names::of(|collector| collector.visit_macro(&call.mac));
                unit.items.push(match &call.ident {
                    Some(name) => item(
                        name.to_string(),
                        Vec::new(),
                        Kind::Macro,
                        None,
                        Vec::new(),
                        false,
                        names,
                    ),
                    None => item(
                        String::new(),
                        Vec::new(),
                        Kind::Anonymous,
                        None,
                        Vec::new(),
                        false,
                        names,
                    ),
                });
            }
            SynItem::Fn(function) => {
                let mut names =
                    Names::of(|collector| collector.function(&function.sig, &function.block));
                if at.api_unknown || !function.attrs.is_empty() {
                    names.directories.clear();
                }
                if !at.api_unknown && !unknown_api_attributes(&function.attrs) {
                    names.process = Some(super::names::process_syntax::function(
                        &function.sig,
                        &function.block,
                    ));
                }
                let test = test_attribute(&function.attrs);
                let signature = spelled(|spelled| spelled.visit_signature(&function.sig));
                let mut declared = typed(
                    item(
                        function.sig.ident.to_string(),
                        Vec::new(),
                        Kind::Fn,
                        test,
                        parameters(&[&function.sig.generics]),
                        false,
                        names,
                    ),
                    signature,
                );
                if !at.api_unknown && function.attrs.is_empty() {
                    declared.names.call_arity = super::names::call_syntax::arity(&function.sig);
                    declared.returns = return_path(&function.sig);
                }
                unit.items.push(declared);
            }
            SynItem::Const(value) => {
                let names = Names::of(|collector| collector.visit_expr(&value.expr));
                unit.items.push(typed(
                    item(
                        value.ident.to_string(),
                        Vec::new(),
                        Kind::Value,
                        None,
                        Vec::new(),
                        false,
                        names,
                    ),
                    spelled(|spelled| spelled.visit_type(&value.ty)),
                ));
            }
            SynItem::Static(value) => {
                let names = Names::of(|collector| collector.visit_expr(&value.expr));
                unit.items.push(typed(
                    item(
                        value.ident.to_string(),
                        Vec::new(),
                        Kind::Value,
                        None,
                        Vec::new(),
                        false,
                        names,
                    ),
                    spelled(|spelled| spelled.visit_type(&value.ty)),
                ));
            }
            SynItem::Struct(definition) => {
                let fields = spelled(|spelled| spelled.visit_fields(&definition.fields));
                unit.types
                    .entry(definition.ident.to_string())
                    .or_default()
                    .extend(fields);
            }
            SynItem::Enum(definition) => {
                let fields = spelled(|spelled| {
                    for variant in &definition.variants {
                        spelled.visit_fields(&variant.fields);
                    }
                });
                unit.types
                    .entry(definition.ident.to_string())
                    .or_default()
                    .extend(fields);
            }
            SynItem::Union(definition) => {
                let fields = spelled(|spelled| spelled.visit_fields_named(&definition.fields));
                unit.types
                    .entry(definition.ident.to_string())
                    .or_default()
                    .extend(fields);
            }
            SynItem::Type(alias) => {
                let target = spelled(|spelled| spelled.visit_type(&alias.ty));
                unit.types
                    .entry(alias.ident.to_string())
                    .or_default()
                    .extend(target);
            }
            SynItem::Impl(block) => {
                let mut owners = type_name(&block.self_ty).into_iter().collect::<Vec<_>>();
                if let Some((_, path, _)) = &block.trait_ {
                    owners.extend(path.segments.last().map(|last| last.ident.to_string()));
                }
                for member in &block.items {
                    let (name, kind, generics, receiver, signature, names) = match member {
                        ImplItem::Fn(function) => (
                            function.sig.ident.to_string(),
                            Kind::Fn,
                            parameters(&[&block.generics, &function.sig.generics]),
                            function.sig.receiver().is_some(),
                            spelled(|spelled| spelled.visit_signature(&function.sig)),
                            {
                                let mut names =
                                    Names::of(|collector| collector.visit_block(&function.block));
                                if !at.api_unknown && !unknown_api_attributes(&function.attrs) {
                                    names.process = Some(super::names::process_syntax::function(
                                        &function.sig,
                                        &function.block,
                                    ));
                                }
                                if !at.api_unknown
                                    && block.attrs.is_empty()
                                    && function.attrs.is_empty()
                                {
                                    names.call_arity =
                                        super::names::call_syntax::arity(&function.sig);
                                }
                                names
                            },
                        ),
                        ImplItem::Const(value) => (
                            value.ident.to_string(),
                            Kind::Value,
                            parameters(&[&block.generics]),
                            false,
                            spelled(|spelled| spelled.visit_type(&value.ty)),
                            Names::of(|collector| collector.visit_expr(&value.expr)),
                        ),
                        _ => continue,
                    };
                    let attributes = match member {
                        ImplItem::Fn(item) => &item.attrs,
                        ImplItem::Const(item) => &item.attrs,
                        _ => unreachable!(),
                    };
                    unit.items.push(gated(
                        typed(
                            item(name, owners.clone(), kind, None, generics, receiver, names),
                            signature,
                        ),
                        attributes,
                    ));
                }
            }
            SynItem::Trait(definition) => {
                // `Self` in a default body stands for every implementing
                // type, as a type parameter does.
                let owners = vec![definition.ident.to_string()];
                for member in &definition.items {
                    let (name, kind, generics, receiver, signature, names) = match member {
                        TraitItem::Fn(function) => match &function.default {
                            Some(body) => (
                                function.sig.ident.to_string(),
                                Kind::Fn,
                                trait_parameters(&[&definition.generics, &function.sig.generics]),
                                function.sig.receiver().is_some(),
                                spelled(|spelled| spelled.visit_signature(&function.sig)),
                                Names::of(|collector| collector.visit_block(body)),
                            ),
                            None => continue,
                        },
                        TraitItem::Const(value) => match &value.default {
                            Some((_, expr)) => (
                                value.ident.to_string(),
                                Kind::Value,
                                trait_parameters(&[&definition.generics]),
                                false,
                                spelled(|spelled| spelled.visit_type(&value.ty)),
                                Names::of(|collector| collector.visit_expr(expr)),
                            ),
                            None => continue,
                        },
                        _ => continue,
                    };
                    let attributes = match member {
                        TraitItem::Fn(item) => &item.attrs,
                        TraitItem::Const(item) => &item.attrs,
                        _ => unreachable!(),
                    };
                    unit.items.push(gated(
                        typed(
                            item(name, owners.clone(), kind, None, generics, receiver, names),
                            signature,
                        ),
                        attributes,
                    ));
                }
            }
            SynItem::ExternCrate(declaration) => {
                if unknown_api_attributes(&declaration.attrs) {
                    unit.opaque_imports.insert(at.module.to_vec());
                }
                let local = declaration
                    .rename
                    .as_ref()
                    .map(|(_, local)| local)
                    .unwrap_or(&declaration.ident);
                unit.uses
                    .entry(at.module.to_vec())
                    .or_default()
                    .push((local.to_string(), vec![declaration.ident.to_string()]));
            }
            SynItem::Use(declaration) => {
                if unknown_api_attributes(&declaration.attrs) {
                    unit.opaque_imports.insert(at.module.to_vec());
                }
                let uses = unit.uses.entry(at.module.to_vec()).or_default();
                flatten(&declaration.tree, &mut Vec::new(), uses);
            }
            _ => {}
        }
    }
    Ok(())
}

/// Only compiler attributes whose role is gating or diagnostics leave a
/// written API signature usable here. Unknown attribute expansion keeps union.
fn unknown_api_attributes(attributes: &[syn::Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        !["cfg", "path", "doc", "allow", "warn", "deny", "forbid"]
            .iter()
            .any(|name| attribute.path().is_ident(name))
    })
}

fn return_path(signature: &syn::Signature) -> Option<Vec<String>> {
    let syn::ReturnType::Type(_, ty) = &signature.output else {
        return None;
    };
    let syn::Type::Path(ty) = &**ty else {
        return None;
    };
    (ty.qself.is_none()
        && ty
            .path
            .segments
            .iter()
            .all(|part| matches!(part.arguments, syn::PathArguments::None)))
    .then(|| {
        ty.path
            .segments
            .iter()
            .map(|part| part.ident.to_string())
            .collect()
    })
}

fn parameters(generics: &[&syn::Generics]) -> Vec<String> {
    generics
        .iter()
        .flat_map(|generics| generics.type_params())
        .map(|parameter| parameter.ident.to_string())
        .collect()
}

fn trait_parameters(generics: &[&syn::Generics]) -> Vec<String> {
    let mut parameters = parameters(generics);
    parameters.push("Self".to_owned());
    parameters
}

fn type_name(ty: &syn::Type) -> Option<String> {
    match ty {
        syn::Type::Path(path) => path.path.segments.last().map(|last| last.ident.to_string()),
        _ => None,
    }
}

/// How a function's attributes make it a test: an attribute whose last
/// segment is `test` names it as libtest does, and one that only contains
/// `test`, such as `#[test_case]` or `#[acacia_test]`, declares tests of its
/// own.
fn test_attribute(attributes: &[syn::Attribute]) -> Option<Test> {
    let last = |attribute: &syn::Attribute| {
        attribute
            .path()
            .segments
            .last()
            .map(|last| last.ident.to_string())
            .unwrap_or_default()
    };
    let named = attributes.iter().any(|attribute| last(attribute) == "test");
    if !named
        && !attributes
            .iter()
            .any(|attribute| last(attribute).contains("test"))
    {
        return None;
    }
    let ignored = if attributes
        .iter()
        .any(|attribute| attribute.path().is_ident("ignore"))
    {
        Ignored::Always
    } else if attributes.iter().any(|attribute| {
        attribute.path().is_ident("cfg_attr")
            && attribute
                .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                .is_ok_and(|metas| {
                    metas
                        .iter()
                        .skip(1)
                        .any(|meta| meta.path().is_ident("ignore"))
                })
    }) {
        Ignored::Sometimes
    } else {
        Ignored::Never
    };
    Some(Test { ignored, named })
}

fn path_attribute(attributes: &[syn::Attribute]) -> Option<String> {
    attributes
        .iter()
        .find_map(|attribute| match &attribute.meta {
            Meta::NameValue(value) if value.path.is_ident("path") => match &value.value {
                Expr::Lit(literal) => match &literal.lit {
                    Lit::Str(path) => Some(path.value()),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        })
}
