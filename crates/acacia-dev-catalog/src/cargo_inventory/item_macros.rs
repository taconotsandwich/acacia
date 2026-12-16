//! The `macro_rules!` definitions an item macro of a test target names. The
//! test walk cannot expand macros, so it refuses an item macro that may add
//! tests or modules. One whose every rule, and every rule of each macro those
//! rules invoke, holds no test attribute, test generator, module or module
//! wiring adds neither, and the walk passes it.

use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    path::{Path, PathBuf},
};

use acacia_module_files::{DeclaredModule, ModuleContext, hidden_wiring, included_file, is_ident, macro_attributes};
use cargo_metadata::Metadata;
use syn::{
    Item, Macro,
    buffer::{Cursor, TokenBuffer},
    ext::IdentExt,
};

use super::super::ItemMacroRuleError;
use super::{parse_source, path_name};

/// The standard macros that expand to an expression, a statement or, for
/// `thread_local!`, a `static`, none of which holds a test or a module.
const STANDARD_MACROS: &[&str] = &[
    "assert",
    "assert_eq",
    "assert_ne",
    "cfg",
    "column",
    "compile_error",
    "concat",
    "dbg",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "env",
    "eprint",
    "eprintln",
    "file",
    "format",
    "format_args",
    "include_bytes",
    "include_str",
    "line",
    "matches",
    "module_path",
    "option_env",
    "panic",
    "print",
    "println",
    "stringify",
    "thread_local",
    "todo",
    "unimplemented",
    "unreachable",
    "vec",
    "write",
    "writeln",
];

/// The library roots of the workspace's crates, by the name paths give them.
#[derive(Clone, Debug, Default)]
pub struct MacroLibraries(pub(super) BTreeMap<String, PathBuf>);

impl MacroLibraries {
    pub fn from_metadata(metadata: &Metadata) -> Self {
        Self(
            metadata
                .packages
                .iter()
                .filter(|package| metadata.workspace_members.contains(&package.id))
                .flat_map(|package| &package.targets)
                .filter(|target| target.kind.iter().any(super::super::is_library_kind))
                .map(|target| {
                    (
                        target.name.replace('-', "_"),
                        target.src_path.as_std_path().to_path_buf(),
                    )
                })
                .collect(),
        )
    }
}

/// The item-level `macro_rules!` definitions of one crate by name. A name
/// defined more than once keeps every definition, since an invocation may
/// expand any of them.
type Definitions = BTreeMap<String, Vec<Macro>>;

/// The crate a definition was read from: `None` for the test target, else
/// the workspace library of that name.
type Origin = Option<String>;

/// Why an item macro may add tests or modules.
pub(super) enum Refusal {
    /// The macro names no definition the walk can read.
    Unresolved,
    /// A rule it can expand to holds what the walk cannot model.
    Holds(ItemMacroRuleError),
}

/// The definitions the item macros of one test target can name, read from
/// each crate the first time an invocation needs it.
pub(super) struct ItemMacros<'a> {
    root: PathBuf,
    libraries: &'a MacroLibraries,
    read: RefCell<BTreeMap<Origin, Definitions>>,
}

impl<'a> ItemMacros<'a> {
    /// The definitions of the test target rooted at `root` and of the
    /// workspace libraries in `libraries`.
    pub(super) fn new(root: &Path, libraries: &'a MacroLibraries) -> Self {
        Self {
            root: root.to_path_buf(),
            libraries,
            read: RefCell::default(),
        }
    }

    /// Whether every rule the item macro `path` names expands to items that
    /// hold no test, test generator, module or module wiring.
    pub(super) fn check(&self, path: &syn::Path) -> Result<(), Refusal> {
        let segments = path
            .segments
            .iter()
            .map(|segment| segment.ident.unraw().to_string())
            .collect::<Vec<_>>();
        self.check_rules(&None, &segments, &mut BTreeSet::new())
    }

    /// [`Self::check`] for the macro `segments` names in code read from
    /// `origin`; `visited` holds the definitions already checked.
    fn check_rules(
        &self,
        origin: &Origin,
        segments: &[String],
        visited: &mut BTreeSet<(Origin, String)>,
    ) -> Result<(), Refusal> {
        if is_standard_macro(segments) {
            return Ok(());
        }
        let name = segments.join("::");
        let resolved = self
            .resolve(origin, segments)
            .map_err(|error| Refusal::Holds(ItemMacroRuleError::MacroDefinition(Box::new(error))))?;
        if resolved.is_empty() {
            return Err(Refusal::Unresolved);
        }
        for (from, definition) in resolved {
            let rules = definition.tokens.to_string();
            if !visited.insert((from.clone(), rules)) {
                continue;
            }
            if let Some(found) = holds(&name, &definition) {
                return Err(Refusal::Holds(found));
            }
            for invoked in invocations(&definition) {
                match self.check_rules(&from, &invoked, visited) {
                    Err(Refusal::Unresolved) => {
                        return Err(Refusal::Holds(ItemMacroRuleError::UnresolvedInvocation {
                            macro_name: name,
                            invoked: invoked.join("::"),
                        }));
                    }
                    checked => checked?,
                }
            }
        }
        Ok(())
    }

    /// The definitions `segments` names in code read from `origin`, each
    /// with the crate it was read from. An unqualified name in a library's
    /// rule resolves where the expansion lands or in the library, so both
    /// count; `crate` names the invoking crate and `$crate` the defining one.
    fn resolve(
        &self,
        origin: &Origin,
        segments: &[String],
    ) -> Result<Vec<(Origin, Macro)>, super::super::CargoInventoryError> {
        let (crates, name) = match segments {
            [name] => {
                let mut crates = vec![None];
                crates.extend(origin.iter().cloned().map(Some));
                (crates, name)
            }
            [first, name] if first == "crate" => (vec![None], name),
            [first, name] if first == "$crate" => (vec![origin.clone()], name),
            [first, name] if self.libraries.0.contains_key(first) => (vec![Some(first.clone())], name),
            _ => return Ok(Vec::new()),
        };
        let mut resolved = Vec::new();
        for from in crates {
            for definition in self.definitions(&from, name)? {
                resolved.push((from.clone(), definition));
            }
        }
        Ok(resolved)
    }

    /// The definitions named `name` in the crate `from`.
    fn definitions(&self, from: &Origin, name: &str) -> Result<Vec<Macro>, super::super::CargoInventoryError> {
        let mut read = self.read.borrow_mut();
        let definitions = match read.entry(from.clone()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let root = match from {
                    None => &self.root,
                    Some(library) => &self.libraries.0[library],
                };
                entry.insert(crate_definitions(root)?)
            }
        };
        Ok(definitions.get(name).cloned().unwrap_or_default())
    }
}

/// The item-level `macro_rules!` definitions of the crate rooted at `root`,
/// in every module and `include!` rustc loads for it, whatever their `cfg`s.
fn crate_definitions(root: &Path) -> Result<Definitions, super::super::CargoInventoryError> {
    let mut found = Definitions::new();
    let source = parse_source(root)?;
    collect(root, &ModuleContext::mod_rs(root), &source.items, &mut found)?;
    Ok(found)
}

fn collect(
    file: &Path,
    context: &ModuleContext,
    items: &[Item],
    found: &mut Definitions,
) -> Result<(), super::super::CargoInventoryError> {
    for item in items {
        match item {
            Item::Macro(item) if is_ident(&item.mac.path, "macro_rules") => {
                if let Some(name) = &item.ident {
                    found
                        .entry(name.unraw().to_string())
                        .or_default()
                        .push(item.mac.clone());
                }
            }
            Item::Macro(item) => {
                if let Some((_, included)) = included_file(file, &item.mac) {
                    let source = parse_source(&included)?;
                    collect(&included, &ModuleContext::mod_rs(&included), &source.items, found)?;
                }
            }
            Item::Mod(module) => {
                // The walk reports a module it cannot resolve; a definition
                // in one is out of reach either way.
                let Ok(declaration) = context.declare(module, Path::is_file) else {
                    continue;
                };
                match declaration.module {
                    DeclaredModule::Inline(inner) => {
                        let items = &module.content.as_ref().expect("an inline module").1;
                        collect(file, &inner, items, found)?;
                    }
                    DeclaredModule::File(path, inner) => {
                        let source = parse_source(&path)?;
                        collect(&path, &inner, &source.items, found)?;
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn is_standard_macro(segments: &[String]) -> bool {
    match segments {
        [name] => STANDARD_MACROS.contains(&name.as_str()),
        [root, name] => matches!(root.as_str(), "std" | "core" | "alloc") && STANDARD_MACROS.contains(&name.as_str()),
        _ => false,
    }
}

/// What a definition's rules hold that can add a test or a module: a test
/// attribute or generator, module wiring, or a module, inline or not.
fn holds(macro_name: &str, definition: &Macro) -> Option<ItemMacroRuleError> {
    let test = macro_attributes(definition).into_iter().find(|meta| {
        meta.path().segments.last().is_some_and(|segment| {
            let name = segment.ident.unraw().to_string();
            name.contains("test") || name == "bench"
        })
    });
    if let Some(meta) = test {
        return Some(ItemMacroRuleError::HoldsAttribute {
            macro_name: macro_name.to_owned(),
            attribute: path_name(meta.path()),
        });
    }
    if let Some(wiring) = hidden_wiring(definition) {
        return Some(ItemMacroRuleError::HoldsHiddenWiring {
            macro_name: macro_name.to_owned(),
            wiring,
        });
    }
    let buffer = TokenBuffer::new2(definition.tokens.clone());
    declares_module(buffer.begin()).then(|| ItemMacroRuleError::HoldsModule {
        macro_name: macro_name.to_owned(),
    })
}

/// Whether the tokens declare a module: `mod` before a name or a
/// metavariable, at any depth.
fn declares_module(mut cursor: Cursor<'_>) -> bool {
    while let Some((_, next)) = cursor.token_tree() {
        if let Some((inside, ..)) = cursor.any_group()
            && declares_module(inside)
        {
            return true;
        }
        if let Some((ident, after)) = cursor.ident()
            && ident == "mod"
            && (after.ident().is_some() || after.punct().is_some_and(|(punct, _)| punct.as_char() == '$'))
        {
            return true;
        }
        cursor = next;
    }
    false
}

/// The paths of the macros a definition's rules invoke: a path before `!`
/// and a delimited group, at any depth.
fn invocations(definition: &Macro) -> Vec<Vec<String>> {
    let buffer = TokenBuffer::new2(definition.tokens.clone());
    let mut found = Vec::new();
    invocations_in(buffer.begin(), &mut found);
    found
}

fn invocations_in(mut cursor: Cursor<'_>, found: &mut Vec<Vec<String>>) {
    let mut path = Vec::new();
    while let Some((_, mut next)) = cursor.token_tree() {
        if let Some((inside, ..)) = cursor.any_group() {
            invocations_in(inside, found);
            path.clear();
        } else if let Some(rest) = separator(cursor) {
            // A leading `::` roots the path that follows.
            next = rest;
        } else if let Some((segment, after)) = path_segment(cursor) {
            path.push(segment);
            next = after;
            if let Some(rest) = separator(after) {
                next = rest;
            } else {
                if let Some((bang, rest)) = after.punct()
                    && bang.as_char() == '!'
                    && rest.any_group().is_some()
                {
                    found.push(path.clone());
                    next = rest;
                }
                path.clear();
            }
        } else {
            path.clear();
        }
        cursor = next;
    }
}

/// An identifier, or `$crate`, and the cursor after it.
fn path_segment(cursor: Cursor<'_>) -> Option<(String, Cursor<'_>)> {
    if let Some((ident, after)) = cursor.ident() {
        return Some((ident.unraw().to_string(), after));
    }
    let (dollar, after) = cursor.punct()?;
    let (ident, after) = after.ident()?;
    (dollar.as_char() == '$' && ident == "crate").then(|| ("$crate".to_owned(), after))
}

/// The cursor after `::`.
fn separator(cursor: Cursor<'_>) -> Option<Cursor<'_>> {
    let (_, after) = cursor.punct().filter(|(punct, _)| punct.as_char() == ':')?;
    let (_, rest) = after.punct().filter(|(punct, _)| punct.as_char() == ':')?;
    Some(rest)
}

#[cfg(test)]
#[path = "../tests/cargo_inventory/item_macros/mod.rs"]
mod tests;
