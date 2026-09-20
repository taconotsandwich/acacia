use syn::visit::{self, Visit};
use syn::{ImplItem, Item};

use super::production_modules::attributes_require_test;

fn item_attributes(item: &Item) -> &[syn::Attribute] {
    match item {
        Item::Const(item) => &item.attrs,
        Item::Enum(item) => &item.attrs,
        Item::ExternCrate(item) => &item.attrs,
        Item::Fn(item) => &item.attrs,
        Item::ForeignMod(item) => &item.attrs,
        Item::Impl(item) => &item.attrs,
        Item::Macro(item) => &item.attrs,
        Item::Mod(item) => &item.attrs,
        Item::Static(item) => &item.attrs,
        Item::Struct(item) => &item.attrs,
        Item::Trait(item) => &item.attrs,
        Item::TraitAlias(item) => &item.attrs,
        Item::Type(item) => &item.attrs,
        Item::Union(item) => &item.attrs,
        Item::Use(item) => &item.attrs,
        _ => &[],
    }
}

fn impl_item_attributes(item: &ImplItem) -> &[syn::Attribute] {
    match item {
        ImplItem::Const(item) => &item.attrs,
        ImplItem::Fn(item) => &item.attrs,
        ImplItem::Type(item) => &item.attrs,
        ImplItem::Macro(item) => &item.attrs,
        _ => &[],
    }
}

fn use_tree_has_glob(tree: &syn::UseTree) -> bool {
    match tree {
        syn::UseTree::Path(path) => use_tree_has_glob(&path.tree),
        syn::UseTree::Group(group) => group.items.iter().any(use_tree_has_glob),
        syn::UseTree::Glob(_) => true,
        syn::UseTree::Name(_) | syn::UseTree::Rename(_) => false,
    }
}

struct SuperGlobVisitor {
    found: bool,
}

impl<'ast> Visit<'ast> for SuperGlobVisitor {
    fn visit_item(&mut self, item: &'ast Item) {
        if !attributes_require_test(item_attributes(item)) {
            visit::visit_item(self, item);
        }
    }

    fn visit_impl_item(&mut self, item: &'ast ImplItem) {
        if !attributes_require_test(impl_item_attributes(item)) {
            visit::visit_impl_item(self, item);
        }
    }

    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        if !attributes_require_test(&item.attrs) && use_tree_has_glob(&item.tree) {
            self.found = true;
        }
    }
}

pub(super) fn production_imports_glob(source: &str) -> bool {
    let file = syn::parse_file(source).expect("parse import source");
    let mut visitor = SuperGlobVisitor { found: false };
    visitor.visit_file(&file);
    visitor.found
}

pub(super) fn implements_trait_for_owner(tokens: &[String], trait_name: &str, owner: &str) -> bool {
    tokens.iter().enumerate().any(|(impl_index, token)| {
        if token != "impl" {
            return false;
        }
        let mut parentheses = 0usize;
        let mut brackets = 0usize;
        let mut angles = 0usize;
        let mut nested_braces = 0usize;
        let end = (impl_index + 1..tokens.len())
            .find(|index| match tokens[*index].as_str() {
                "(" => {
                    parentheses += 1;
                    false
                }
                ")" => {
                    parentheses = parentheses.saturating_sub(1);
                    false
                }
                "[" => {
                    brackets += 1;
                    false
                }
                "]" => {
                    brackets = brackets.saturating_sub(1);
                    false
                }
                "<" if parentheses == 0 && brackets == 0 && nested_braces == 0 => {
                    angles += 1;
                    false
                }
                ">" if parentheses == 0
                    && brackets == 0
                    && nested_braces == 0
                    && angles > 0
                    && tokens
                        .get(index.wrapping_sub(1))
                        .is_none_or(|token| token != "-") =>
                {
                    angles -= 1;
                    false
                }
                "{" if parentheses == 0 && brackets == 0 && angles == 0 => true,
                "{" => {
                    nested_braces += 1;
                    false
                }
                "}" if nested_braces > 0 => {
                    nested_braces -= 1;
                    false
                }
                _ => false,
            })
            .unwrap_or(tokens.len());
        let header = &tokens[impl_index..end];
        let mut index = 1usize;
        if header.get(index).is_some_and(|token| token == "<") {
            let mut depth = 1usize;
            index += 1;
            while index < header.len() && depth > 0 {
                match header[index].as_str() {
                    "<" => depth += 1,
                    ">" if header
                        .get(index.wrapping_sub(1))
                        .is_none_or(|token| token != "-") =>
                    {
                        depth -= 1
                    }
                    _ => {}
                }
                index += 1;
            }
        }
        while header
            .get(index)
            .is_some_and(|token| matches!(token.as_str(), "const" | "!"))
        {
            index += 1;
        }
        let mut angles = 0usize;
        let mut trait_leaf = None;
        let mut for_index = None;
        while index < header.len() {
            match header[index].as_str() {
                "<" => angles += 1,
                ">" if header
                    .get(index.wrapping_sub(1))
                    .is_none_or(|token| token != "-") =>
                {
                    angles = angles.saturating_sub(1)
                }
                "for" if angles == 0 => {
                    for_index = Some(index);
                    break;
                }
                token
                    if angles == 0
                        && token
                            .chars()
                            .next()
                            .is_some_and(|first| first.is_ascii_alphabetic() || first == '_') =>
                {
                    trait_leaf = Some(token);
                }
                _ => {}
            }
            index += 1;
        }
        let Some(for_index) = for_index else {
            return false;
        };
        trait_leaf == Some(trait_name)
            && header.iter().any(|token| token == owner)
            && for_index + 1 < header.len()
    })
}

#[test]
fn super_glob_guard_handles_grouping_local_uses_and_test_only_imports() {
    for source in [
        "use super::*;",
        "use super::{MODEL_DEPENDENCIES, *};",
        "use { super::* };",
        "fn local() { use super::*; }",
        "use crate::app::background_work::import_watcher::*;",
    ] {
        assert!(production_imports_glob(source));
    }
    assert!(!production_imports_glob(
        "use super::MODEL_DEPENDENCIES; #[cfg(test)] use super::*;"
    ));
}
