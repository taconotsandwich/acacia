//! Snapshot of the supported Rust API: every item the crate root re-exports,
//! as declared (docs and bodies dropped, private fields elided), with its
//! public inherent methods and the traits it implements.
//!
//! [`api_surface`](super::api_surface) proves at compile time that the locked
//! signatures still exist; this snapshot also catches additions and changes
//! to fields, variants, derives and serde attributes, which a compile-time
//! check cannot see. A difference here is an API change: update the snapshot
//! only together with `SPEC.md`.

mod crate_walk;
mod expand;

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use syn::{Attribute, Fields, ImplItem, Item, ItemImpl, ItemUse, Type, TypeInfer, Visibility};

use crate_walk::{Crates, ModulePath, Resolved, item_name, use_leaves};

#[test]
fn the_public_api_matches_its_snapshot() {
    let lib = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs");
    let particles3d =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-particles3d/src/lib.rs");
    let particles2d =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-particles2d/src/lib.rs");
    let krate = Crates::load(&[
        ("acacia_vfx", &lib),
        ("acacia_particles3d", &particles3d),
        ("acacia_particles2d", &particles2d),
    ]);
    insta::assert_snapshot!("public_api", render(&krate));
}

/// One root export: the name it is reachable by, the attributes of the
/// `pub use` (its `cfg`) and what it resolves to.
struct Export<'a> {
    attrs: Vec<Attribute>,
    resolved: Resolved<'a>,
}

fn root_exports<'a>(krate: &'a Crates, root: &ModulePath) -> BTreeMap<String, Export<'a>> {
    let mut exports: BTreeMap<String, Export<'_>> = BTreeMap::new();
    for item in &krate.modules[root] {
        match item {
            Item::Use(ItemUse {
                vis: Visibility::Public(_),
                attrs,
                tree,
                ..
            }) => {
                use_leaves(tree, &mut Vec::new(), &mut |path, alias| {
                    let resolved = krate.resolve(root, path).unwrap_or_else(|| {
                        panic!("cannot resolve root export `{}`", path.join("::"))
                    });
                    exports.insert(
                        alias.to_owned(),
                        Export {
                            attrs: kept_attrs(attrs),
                            resolved,
                        },
                    );
                });
            }
            Item::Mod(_) => {}
            item if is_public(item) => {
                let name = item_name(item).expect("a public root item has a name");
                exports.insert(
                    name,
                    Export {
                        attrs: Vec::new(),
                        resolved: Resolved::Local(item),
                    },
                );
            }
            _ => {}
        }
    }

    exports
}

fn render(krate: &Crates) -> String {
    let roots: Vec<_> = krate
        .roots()
        .map(|root| (root, root_exports(krate, root)))
        .collect();
    let exported: HashSet<*const Item> = roots
        .iter()
        .flat_map(|(_, exports)| exports.values())
        .map(|export| item_ptr(&export.resolved))
        .collect();
    let mut out = String::new();
    for (root, exports) in &roots {
        if roots.len() > 1 {
            out.push_str(&format!("// ==== crate {} ====\n\n", root[0]));
        }
        render_exports(krate, exports, &exported, &mut out);
    }
    out
}

fn render_exports(
    krate: &Crates,
    exports: &BTreeMap<String, Export<'_>>,
    exported: &HashSet<*const Item>,
    out: &mut String,
) {
    for (name, export) in exports {
        out.push_str(&format!("// ==== {name} ====\n"));
        let mut items = Vec::new();
        match &export.resolved {
            Resolved::External(path) => {
                let path: syn::Path = syn::parse_str(path).expect("an external path");
                items.push(syn::parse_quote!(pub use #path;));
            }
            Resolved::Local(item) => {
                let mut item = clean_item((*item).clone());
                prepend_attrs(&mut item, &export.attrs);
                items.push(item);
                let (inherent, traits) =
                    impls_of(krate, name, item_ptr(&export.resolved), exported);
                items.extend(inherent);
                items.extend(traits);
            }
        }
        out.push_str(&prettyplease::unparse(&syn::File {
            shebang: None,
            frontmatter: None,
            attrs: Vec::new(),
            items,
        }));
        out.push('\n');
    }
}

fn item_ptr(resolved: &Resolved<'_>) -> *const Item {
    match resolved {
        Resolved::Local(item) => *item as *const Item,
        Resolved::External(_) => std::ptr::null(),
    }
}

/// The inherent impls (public members only) and the public trait impls
/// (headers only) of the item `definition`, sorted so moving code between
/// files does not change the snapshot.
fn impls_of(
    krate: &Crates,
    name: &str,
    definition: *const Item,
    exported: &HashSet<*const Item>,
) -> (Vec<Item>, Vec<Item>) {
    let mut inherent = Vec::new();
    let mut traits = Vec::new();
    for (module, item) in krate.items() {
        let Item::Impl(imp) = item else { continue };
        let Type::Path(self_ty) = &*imp.self_ty else {
            continue;
        };
        let Some(last) = self_ty.path.segments.last() else {
            continue;
        };
        if last.ident != name {
            continue;
        }
        let segments: Vec<String> = self_ty
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        match krate.resolve(module, &segments) {
            Some(Resolved::Local(target)) if std::ptr::eq(target, definition) => {}
            Some(_) => continue,
            None => panic!(
                "cannot resolve the impl target `{}` in `{}`",
                segments.join("::"),
                module.join("::")
            ),
        }
        if let Some((trait_path, _)) = &imp.trait_
            && names_private_item(krate, module, trait_path, exported)
        {
            continue;
        }
        let mut imp = imp.clone();
        imp.attrs = kept_attrs(&imp.attrs);
        if imp.trait_.is_some() {
            imp.items
                .retain(|item| matches!(item, ImplItem::Type(_) | ImplItem::Const(_)));
            for item in &mut imp.items {
                strip_impl_item(item);
            }
            traits.push(Item::Impl(imp));
        } else {
            imp.items.retain(|item| match item {
                ImplItem::Fn(f) => matches!(f.vis, Visibility::Public(_)),
                ImplItem::Const(c) => matches!(c.vis, Visibility::Public(_)),
                _ => false,
            });
            if imp.items.is_empty() {
                continue;
            }
            for item in &mut imp.items {
                strip_impl_item(item);
            }
            inherent.push(Item::Impl(imp));
        }
    }
    let by_text = |items: &mut Vec<Item>| {
        items.sort_by_cached_key(|item| quote::quote!(#item).to_string());
        items.dedup_by_key(|item| quote::quote!(#item).to_string());
    };
    by_text(&mut inherent);
    by_text(&mut traits);
    (merge_inherent(inherent), traits)
}

/// Inherent impls with the same header, merged into one block.
fn merge_inherent(impls: Vec<Item>) -> Vec<Item> {
    let mut merged: Vec<ItemImpl> = Vec::new();
    for item in impls {
        let Item::Impl(imp) = item else {
            unreachable!()
        };
        let header = |imp: &ItemImpl| {
            let ItemImpl {
                attrs,
                generics,
                self_ty,
                ..
            } = imp;
            quote::quote!(#(#attrs)* #generics #self_ty #generics.where_clause).to_string()
        };
        match merged
            .iter_mut()
            .find(|existing| header(existing) == header(&imp))
        {
            Some(existing) => existing.items.extend(imp.items),
            None => merged.push(imp),
        }
    }
    for imp in &mut merged {
        imp.items
            .sort_by_cached_key(|item| quote::quote!(#item).to_string());
    }
    merged.into_iter().map(Item::Impl).collect()
}

/// Whether `path` (a trait, with its generic arguments) names an item of
/// this crate that the root does not export, which makes the impl
/// unreachable for dependents.
fn names_private_item(
    krate: &Crates,
    module: &ModulePath,
    path: &syn::Path,
    exported: &HashSet<*const Item>,
) -> bool {
    let private = |path: &syn::Path| {
        let segments: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
        matches!(krate.resolve(module, &segments), Some(Resolved::Local(item)) if !exported.contains(&(item as *const Item)))
    };
    if private(path) {
        return true;
    }
    path.segments.iter().any(|segment| {
        match &segment.arguments {
        syn::PathArguments::AngleBracketed(arguments) => arguments.args.iter().any(|argument| {
            matches!(argument, syn::GenericArgument::Type(Type::Path(ty)) if private(&ty.path))
        }),
        _ => false,
    }
    })
}

fn is_public(item: &Item) -> bool {
    let vis = match item {
        Item::Const(item) => &item.vis,
        Item::Enum(item) => &item.vis,
        Item::Fn(item) => &item.vis,
        Item::Static(item) => &item.vis,
        Item::Struct(item) => &item.vis,
        Item::Trait(item) => &item.vis,
        Item::Type(item) => &item.vis,
        Item::Union(item) => &item.vis,
        _ => return false,
    };
    matches!(vis, Visibility::Public(_))
}

/// Attributes that are part of the API: everything but docs and lint or
/// codegen hints.
fn kept_attrs(attrs: &[Attribute]) -> Vec<Attribute> {
    const DROPPED: &[&str] = &["doc", "inline", "allow", "expect", "warn", "deny"];
    attrs
        .iter()
        .filter(|attr| !DROPPED.iter().any(|name| attr.path().is_ident(name)))
        .cloned()
        .collect()
}

fn prepend_attrs(item: &mut Item, outer: &[Attribute]) {
    if let Some(attrs) = attrs_mut(item) {
        let text = |attr: &Attribute| quote::quote!(#attr).to_string();
        let own: HashSet<String> = attrs.iter().map(text).collect();
        let mut merged: Vec<Attribute> = outer
            .iter()
            .filter(|attr| !own.contains(&text(attr)))
            .cloned()
            .collect();
        merged.append(attrs);
        *attrs = merged;
    }
}

fn attrs_mut(item: &mut Item) -> Option<&mut Vec<Attribute>> {
    Some(match item {
        Item::Const(item) => &mut item.attrs,
        Item::Enum(item) => &mut item.attrs,
        Item::Fn(item) => &mut item.attrs,
        Item::Static(item) => &mut item.attrs,
        Item::Struct(item) => &mut item.attrs,
        Item::Trait(item) => &mut item.attrs,
        Item::Type(item) => &mut item.attrs,
        Item::Union(item) => &mut item.attrs,
        _ => return None,
    })
}

/// An item as declared: docs and bodies dropped, private fields elided.
fn clean_item(mut item: Item) -> Item {
    if let Some(attrs) = attrs_mut(&mut item) {
        *attrs = kept_attrs(attrs);
    }
    match &mut item {
        Item::Struct(item) => {
            let private = clean_fields(&mut item.fields, true);
            if private {
                item.attrs
                    .push(syn::parse_quote!(#[doc = " (has private fields)"]));
            }
        }
        Item::Enum(item) => {
            for variant in &mut item.variants {
                variant.attrs = kept_attrs(&variant.attrs);
                // Variant fields are as public as their enum.
                clean_fields(&mut variant.fields, false);
            }
        }
        Item::Union(item) => {
            item.fields.named = std::mem::take(&mut item.fields.named)
                .into_iter()
                .filter(|field| matches!(field.vis, Visibility::Public(_)))
                .collect();
        }
        Item::Fn(item) => *item.block = syn::parse_quote!({}),
        Item::Trait(item) => {
            for member in &mut item.items {
                if let syn::TraitItem::Fn(f) = member {
                    f.attrs = kept_attrs(&f.attrs);
                    f.default = None;
                    f.semi_token = Some(Default::default());
                }
            }
        }
        _ => {}
    }
    item
}

/// Drop field docs and, with `hide_private`, private fields (a private
/// tuple field prints as `_`); whether a struct had private named fields.
fn clean_fields(fields: &mut Fields, hide_private: bool) -> bool {
    let mut private = false;
    match fields {
        _ if !hide_private => {}
        Fields::Named(named) => {
            named.named = std::mem::take(&mut named.named)
                .into_iter()
                .filter(|field| {
                    let public = matches!(field.vis, Visibility::Public(_));
                    private |= !public;
                    public
                })
                .collect();
        }
        Fields::Unnamed(unnamed) => {
            for field in &mut unnamed.unnamed {
                if !matches!(field.vis, Visibility::Public(_)) {
                    field.ty = Type::Infer(TypeInfer {
                        attrs: Vec::new(),
                        underscore_token: Default::default(),
                    });
                }
            }
        }
        Fields::Unit => {}
    }
    for field in fields.iter_mut() {
        field.attrs = kept_attrs(&field.attrs);
    }
    private
}

fn strip_impl_item(item: &mut ImplItem) {
    match item {
        ImplItem::Fn(f) => {
            f.attrs = kept_attrs(&f.attrs);
            f.block = syn::parse_quote!({});
        }
        ImplItem::Const(c) => c.attrs = kept_attrs(&c.attrs),
        ImplItem::Type(t) => t.attrs = kept_attrs(&t.attrs),
        _ => {}
    }
}
