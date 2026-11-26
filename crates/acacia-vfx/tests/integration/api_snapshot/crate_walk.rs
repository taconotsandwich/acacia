//! The crate's items as rustc sees them: every module the crate root reaches
//! (test modules aside), `include!`d files spliced in place, and invocations
//! of the crate's own `macro_rules!` expanded.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use acacia_module_files::{DeclaredModule, ModuleContext, included_file};
use syn::{Attribute, Item, ItemMacro, UseTree};

use super::expand::MacroRules;

/// A module path below the crate root; the root itself is empty.
pub type ModulePath = Vec<String>;

/// Every module's items, by module path.
pub struct Crate {
    pub modules: BTreeMap<ModulePath, Vec<Item>>,
}

/// What a name at the crate root resolves to.
pub enum Resolved<'a> {
    /// An item of this crate, in the module that defines it.
    Local(&'a Item),
    /// An item of another crate, by its path.
    External(String),
}

impl Crate {
    /// Load the crate whose root is `lib`.
    pub fn load(lib: &Path) -> Self {
        let mut modules = BTreeMap::new();
        let items = parse(lib);
        collect(
            items,
            lib,
            ModuleContext::mod_rs(lib),
            Vec::new(),
            &mut modules,
        );
        let mut krate = Self { modules };
        krate.expand_macros();
        krate
    }

    /// Replace every invocation of a local `macro_rules!` with its expansion,
    /// carrying the invocation's attributes (its `cfg`) onto each item.
    fn expand_macros(&mut self) {
        let mut rules = HashMap::new();
        for items in self.modules.values() {
            for item in items {
                if let Item::Macro(mac) = item
                    && let Some(name) = &mac.ident
                {
                    rules.insert(name.to_string(), MacroRules::parse(mac.mac.tokens.clone()));
                }
            }
        }
        for items in self.modules.values_mut() {
            let mut expanded = Vec::new();
            for item in std::mem::take(items) {
                expand_item(item, &rules, &[], &mut expanded);
            }
            *items = expanded;
        }
    }

    /// Resolve `path`, as written in module `module`, to the item it names.
    pub fn resolve<'a>(&'a self, module: &ModulePath, path: &[String]) -> Option<Resolved<'a>> {
        self.resolve_in(module, path, 0)
    }

    fn resolve_in<'a>(
        &'a self,
        module: &ModulePath,
        path: &[String],
        depth: usize,
    ) -> Option<Resolved<'a>> {
        assert!(depth < 32, "re-export cycle at `{}`", path.join("::"));
        let (first, rest) = path.split_first()?;
        if !rest.is_empty() {
            let next = match first.as_str() {
                "crate" => Vec::new(),
                "self" => module.clone(),
                "super" => module[..module.len() - 1].to_vec(),
                name => {
                    let mut child = module.clone();
                    child.push(name.to_owned());
                    if !self.modules.contains_key(&child) {
                        if module.is_empty() || !self.modules.contains_key(&vec![name.to_owned()]) {
                            return Some(Resolved::External(path.join("::")));
                        }
                        child = vec![name.to_owned()];
                    }
                    child
                }
            };
            return self.resolve_in(&next, rest, depth + 1);
        }
        let items = self.modules.get(module)?;
        if let Some(item) = items.iter().find(|item| defines(item, first)) {
            return Some(Resolved::Local(item));
        }
        for item in items {
            let Item::Use(item) = item else { continue };
            let mut found = None;
            use_leaves(&item.tree, &mut Vec::new(), &mut |leaf, alias| {
                if found.is_none() && alias == first {
                    found = Some(leaf.to_vec());
                }
            });
            if let Some(target) = found
                && let Some(resolved) = self.resolve_in(module, &target, depth + 1)
            {
                return Some(resolved);
            }
        }
        for item in items {
            let Item::Use(item) = item else { continue };
            let mut globs = Vec::new();
            use_globs(&item.tree, &mut Vec::new(), &mut globs);
            for glob in globs {
                let Some(target) = self.module_of(module, &glob) else {
                    continue;
                };
                if let Some(resolved @ Resolved::Local(..)) =
                    self.resolve_in(&target, std::slice::from_ref(first), depth + 1)
                {
                    return Some(resolved);
                }
            }
        }
        None
    }

    /// The module `path`, as written in `module`, names, if it is local.
    fn module_of(&self, module: &ModulePath, path: &[String]) -> Option<ModulePath> {
        let mut at = module.clone();
        for (index, segment) in path.iter().enumerate() {
            match segment.as_str() {
                "crate" if index == 0 => at.clear(),
                "self" if index == 0 => {}
                "super" => {
                    at.pop()?;
                }
                name => at.push(name.to_owned()),
            }
        }
        self.modules.contains_key(&at).then_some(at)
    }

    /// Every item of the crate, with its module.
    pub fn items(&self) -> impl Iterator<Item = (&ModulePath, &Item)> {
        self.modules
            .iter()
            .flat_map(|(path, items)| items.iter().map(move |item| (path, item)))
    }
}

/// Each leaf of a `use` tree: its full path and the name it binds.
pub fn use_leaves(
    tree: &UseTree,
    prefix: &mut Vec<String>,
    visit: &mut impl FnMut(&[String], &str),
) {
    match tree {
        UseTree::Path(path) => {
            prefix.push(path.ident.to_string());
            use_leaves(&path.tree, prefix, visit);
            prefix.pop();
        }
        UseTree::Name(name) => {
            prefix.push(name.ident.to_string());
            visit(prefix, &name.ident.to_string());
            prefix.pop();
        }
        UseTree::Rename(rename) => {
            prefix.push(rename.ident.to_string());
            visit(prefix, &rename.rename.to_string());
            prefix.pop();
        }
        UseTree::Glob(_) => {}
        UseTree::Group(group) => {
            for tree in &group.items {
                use_leaves(tree, prefix, visit);
            }
        }
    }
}

/// The module path of each glob (`path::*`) in a `use` tree.
fn use_globs(tree: &UseTree, prefix: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
    match tree {
        UseTree::Path(path) => {
            prefix.push(path.ident.to_string());
            use_globs(&path.tree, prefix, out);
            prefix.pop();
        }
        UseTree::Glob(_) => out.push(prefix.clone()),
        UseTree::Group(group) => {
            for tree in &group.items {
                use_globs(tree, prefix, out);
            }
        }
        UseTree::Name(_) | UseTree::Rename(_) => {}
    }
}

/// The name an item defines, if any.
pub fn item_name(item: &Item) -> Option<String> {
    let ident = match item {
        Item::Const(item) => &item.ident,
        Item::Enum(item) => &item.ident,
        Item::Fn(item) => &item.sig.ident,
        Item::Static(item) => &item.ident,
        Item::Struct(item) => &item.ident,
        Item::Trait(item) => &item.ident,
        Item::Type(item) => &item.ident,
        Item::Union(item) => &item.ident,
        _ => return None,
    };
    Some(ident.to_string())
}

fn defines(item: &Item, name: &str) -> bool {
    item_name(item).is_some_and(|defined| defined == name)
}

fn parse(file: &Path) -> Vec<Item> {
    let source = std::fs::read_to_string(file)
        .unwrap_or_else(|error| panic!("read {}: {error}", file.display()));
    syn::parse_file(&source)
        .unwrap_or_else(|error| panic!("parse {}: {error}", file.display()))
        .items
}

fn is_cfg_test(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg")
            && attr
                .parse_args::<syn::Meta>()
                .is_ok_and(|meta| meta.path().is_ident("test"))
    })
}

fn collect(
    items: Vec<Item>,
    file: &Path,
    context: ModuleContext,
    path: ModulePath,
    modules: &mut BTreeMap<ModulePath, Vec<Item>>,
) {
    let mut kept = Vec::new();
    for item in items {
        match item {
            Item::Mod(module) if is_cfg_test(&module.attrs) => {}
            Item::Mod(module) => {
                let declared = context
                    .declare(&module, Path::exists)
                    .unwrap_or_else(|error| panic!("{}: {error}", file.display()));
                let mut child = path.clone();
                child.push(module.ident.to_string());
                match declared.module {
                    DeclaredModule::Inline(inner) => {
                        let items = module.content.map(|(_, items)| items).unwrap_or_default();
                        collect(items, file, inner, child, modules);
                    }
                    DeclaredModule::File(child_file, inner) => {
                        collect(parse(&child_file), &child_file, inner, child, modules);
                    }
                }
            }
            Item::Macro(mac) if included(file, &mac).is_some() => {
                let spliced: PathBuf = included(file, &mac).unwrap();
                let context = ModuleContext::mod_rs(&spliced);
                let mut sub = BTreeMap::new();
                collect(parse(&spliced), &spliced, context, path.clone(), &mut sub);
                for (module, items) in sub {
                    if module == path {
                        kept.extend(items);
                    } else {
                        modules.entry(module).or_default().extend(items);
                    }
                }
            }
            other => kept.push(other),
        }
    }
    modules.entry(path).or_default().extend(kept);
}

fn included(file: &Path, mac: &ItemMacro) -> Option<PathBuf> {
    included_file(file, &mac.mac).map(|(_, path)| path)
}

fn expand_item(
    item: Item,
    rules: &HashMap<String, MacroRules>,
    outer: &[Attribute],
    out: &mut Vec<Item>,
) {
    let Item::Macro(mac) = &item else {
        out.push(with_attrs(item, outer));
        return;
    };
    let name = mac
        .mac
        .path
        .segments
        .last()
        .map(|segment| segment.ident.to_string());
    let Some(rule) = name
        .as_ref()
        .filter(|_| mac.ident.is_none())
        .and_then(|name| rules.get(name))
    else {
        out.push(with_attrs(item, outer));
        return;
    };
    let tokens = rule.expand(name.as_deref().unwrap(), mac.mac.tokens.clone());
    let file: syn::File = syn::parse2(tokens)
        .unwrap_or_else(|error| panic!("`{}!` expands to invalid items: {error}", name.unwrap()));
    let mut attrs = outer.to_vec();
    attrs.extend(mac.attrs.iter().cloned());
    for expanded in file.items {
        expand_item(expanded, rules, &attrs, out);
    }
}

/// `item` with `outer` (an invocation's attributes) in front of its own.
fn with_attrs(mut item: Item, outer: &[Attribute]) -> Item {
    if outer.is_empty() {
        return item;
    }
    let attrs = match &mut item {
        Item::Const(item) => &mut item.attrs,
        Item::Enum(item) => &mut item.attrs,
        Item::Fn(item) => &mut item.attrs,
        Item::Impl(item) => &mut item.attrs,
        Item::Static(item) => &mut item.attrs,
        Item::Struct(item) => &mut item.attrs,
        Item::Trait(item) => &mut item.attrs,
        Item::Type(item) => &mut item.attrs,
        Item::Union(item) => &mut item.attrs,
        Item::Use(item) => &mut item.attrs,
        Item::Macro(item) => &mut item.attrs,
        _ => return item,
    };
    let mut merged = outer.to_vec();
    merged.append(attrs);
    *attrs = merged;
    item
}
