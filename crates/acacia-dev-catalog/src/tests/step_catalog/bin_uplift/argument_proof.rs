use super::super::names::{Argument, logical_name};
use super::super::source::Kind;
use super::{Id, Program};
use std::collections::BTreeSet;

impl Program {
    pub(in super::super) fn admitted(&self, id: Id, test: Option<usize>) -> bool {
        !self.item(id).test_only || test == Some(id.0)
    }

    pub(in super::super) fn selected(
        &self,
        id: Id,
        words: &[String],
        test: Option<usize>,
        features: Option<&super::Features>,
    ) -> Vec<&super::super::names::Names> {
        let proven = if words.is_empty() {
            BTreeSet::new()
        } else {
            self.argument_inputs(id, test)
        };
        self.item(id)
            .names
            .selected(words, &proven, self.feature_values(id, features))
    }

    /// A private helper's first snapshot is the process argument only when
    /// every reference admitted by this compiler context passes that vector.
    pub(super) fn argument_inputs(&self, id: Id, test: Option<usize>) -> BTreeSet<Argument> {
        let key = (id, test);
        if let Some(found) = self.argument_cache.borrow().get(&key) {
            return found.clone();
        }
        let mut origins = BTreeSet::new();
        self.item(id).names.argument_origins(&mut origins);
        if origins.is_empty() {
            return origins;
        }
        let found = origins
            .into_iter()
            .filter(|origin| self.proven_argument(id, origin, test))
            .collect::<BTreeSet<_>>();
        self.argument_cache.borrow_mut().insert(key, found.clone());
        found
    }

    fn proven_argument(&self, id: Id, origin: &Argument, test: Option<usize>) -> bool {
        match origin {
            Argument::Process(path) => self.process_args(id, path),
            Argument::Parameter(at) => {
                let item = self.item(id);
                if !item.private || !item.owners.is_empty() {
                    return false;
                }
                let callers = self.callers(id);
                let admitted = callers
                    .iter()
                    .copied()
                    .filter(|caller| self.admitted(*caller, test))
                    .collect::<Vec<_>>();
                !admitted.is_empty()
                    && admitted
                        .into_iter()
                        .all(|caller| self.passes_process_args(caller, id, *at))
            }
            Argument::StringAsStr { value, owner } => {
                self.canonical_string(id, owner) && self.proven_argument(id, value, test)
            }
        }
    }

    /// Standard conversions and directory APIs share this import proof.
    fn canonical_string(&self, id: Id, owner: &[String]) -> bool {
        if self.crates[id.0].unit.types.contains_key("String")
            || !self.external_root(id, "std")
            || !self.external_root(id, "alloc")
            || self.crates[id.0].external_dependencies.contains_key("std")
            || self.crates[id.0]
                .external_dependencies
                .contains_key("alloc")
        {
            return false;
        }
        if self.standard_api(id, owner, &["std", "string", "String"])
            || self.standard_api(id, owner, &["alloc", "string", "String"])
        {
            return true;
        }
        self.imported_path(id, owner)
            .is_some_and(|path| path == ["String"])
            && self.external_root(id, "std")
            && self.external_root(id, "alloc")
            && !self.crates[id.0].external_dependencies.contains_key("std")
            && !self.crates[id.0]
                .external_dependencies
                .contains_key("alloc")
    }

    pub(super) fn standard_api(&self, id: Id, path: &[String], expected: &[&str]) -> bool {
        self.imported_path(id, path)
            .is_some_and(|resolved| resolved.as_slice() == expected)
            && expected.first().is_some_and(|root| {
                self.external_root(id, root)
                    && !self.crates[id.0].external_dependencies.contains_key(*root)
            })
    }

    pub(super) fn registry_api(
        &self,
        id: Id,
        path: &[String],
        package: &str,
        item: &[&str],
    ) -> bool {
        let Some(path) = self.imported_path(id, path) else {
            return false;
        };
        let Some((root, rest)) = path.split_first() else {
            return false;
        };
        let Some(declarations) = self.crates[id.0].external_dependencies.get(root) else {
            return false;
        };
        rest == item
            && declarations.len() == 1
            && declarations
                .iter()
                .all(|dependency| dependency.registry && dependency.package == package)
            && self.external_root(id, root)
    }

    /// A declaration can shadow even an otherwise canonical imported root.
    fn external_root(&self, id: Id, root: &str) -> bool {
        let item = self.item(id);
        let unit = &self.crates[id.0].unit;
        !item.generics.iter().any(|name| logical_name(name) == root)
            && !unit.types.keys().any(|name| logical_name(name) == root)
            && !unit
                .declarations
                .values()
                .flatten()
                .any(|name| logical_name(name) == root)
            && !self.crates[id.0].deps.contains_key(root)
            && !self.modules[id.0]
                .iter()
                .any(|module| module.last().is_some_and(|name| logical_name(name) == root))
            && (0..=item.module.len()).all(|end| {
                !unit
                    .uses
                    .get(&item.module[..end])
                    .into_iter()
                    .flatten()
                    .any(|(name, target)| {
                        name == "*"
                            || (logical_name(name) == root
                                && (name != root || target.len() != 1 || target[0] != root))
                    })
            })
    }

    pub(super) fn lexically_unshadowed(&self, id: Id, path: &[String]) -> bool {
        let Some(first) = path.first() else {
            return false;
        };
        let item = self.item(id);
        !path.iter().any(|name| name.starts_with("r#"))
            && !item.module.iter().any(|name| name.starts_with("r#"))
            && !item.generics.iter().any(|name| logical_name(name) == first)
            && !self.crates[id.0].unit.items.iter().any(|declared| {
                declared.name.starts_with("r#")
                    && path.iter().any(|name| logical_name(&declared.name) == name)
            })
            && item
                .names
                .selected(&[], &BTreeSet::new(), None)
                .iter()
                .all(|names| {
                    !names.local_items
                        && !names.binding_patterns_unknown
                        && !names.local_bindings.contains(first)
                })
    }

    /// Reuse the existing explicit import path owner. Unknown imports, local
    /// items, generic owners, globs and module shadows cannot prove an API.
    pub(super) fn imported_path(&self, id: Id, path: &[String]) -> Option<Vec<String>> {
        let first = path.first()?;
        let item = self.item(id);
        let unit = &self.crates[id.0].unit;
        if !self.lexically_unshadowed(id, path)
            || unit
                .declarations
                .get(&item.module)
                .into_iter()
                .flatten()
                .any(|name| logical_name(name) == first)
            || unit
                .opaque_imports
                .iter()
                .any(|module| item.module.starts_with(module))
        {
            return None;
        }
        // Unknown ancestor imports still prevent proof; an explicit `use`
        // itself is visible only in the module that declares it.
        for end in 0..=item.module.len() {
            if unit
                .uses
                .get(&item.module[..end])
                .into_iter()
                .flatten()
                .any(|(name, _)| {
                    name == "*" || (name.starts_with("r#") && logical_name(name) == first)
                })
            {
                return None;
            }
        }
        let bindings = unit
            .uses
            .get(&item.module)
            .into_iter()
            .flatten()
            .filter(|(name, _)| name == first)
            .collect::<Vec<_>>();
        match bindings.as_slice() {
            [] => Some(path.to_vec()),
            [(_, target)] => {
                let mut resolved = target.clone();
                resolved.extend_from_slice(&path[1..]);
                Some(resolved)
            }
            _ => None,
        }
    }

    fn passes_process_args(&self, caller: Id, callee: Id, parameter: usize) -> bool {
        if caller.0 != callee.0 {
            return false;
        }
        let mut references = 0;
        let mut calls = 0;
        let item = self.item(caller);
        for names in item.names.selected(&[], &BTreeSet::new(), None) {
            for (path, count) in &names.references {
                if self.path(caller.0, item, path).contains(&callee) {
                    references += count;
                }
            }
            for call in &names.calls {
                let resolved = self.path(caller.0, item, &call.path);
                if !resolved.contains(&callee) {
                    continue;
                }
                if resolved.len() != 1 {
                    return false;
                }
                let Some(path) = call.process_arguments.get(&parameter) else {
                    return false;
                };
                if !self.process_args(caller, path) {
                    return false;
                }
                calls += 1;
            }
        }
        references == calls && calls > 0
    }

    /// Preserve the canonical Vec import requirement as well as the process
    /// API proof. A custom FromIterator can change the collected first value.
    fn process_args(&self, id: Id, path: &[String]) -> bool {
        !self.crates[id.0]
            .unit
            .types
            .keys()
            .any(|name| logical_name(name) == "Vec")
            && self.lexically_unshadowed(id, &["Vec".to_owned()])
            && self.imports_only(id, "Vec", &["std", "vec", "Vec"])
            && self.standard_api(id, path, &["std", "env", "args"])
    }

    fn imports_only(&self, id: Id, name: &str, canonical: &[&str]) -> bool {
        let item = self.item(id);
        let unit = &self.crates[id.0].unit;
        (0..=item.module.len()).all(|end| {
            unit.uses
                .get(&item.module[..end])
                .into_iter()
                .flatten()
                .all(|(local, target)| {
                    logical_name(local) != name || target.as_slice() == canonical
                })
        })
    }
}

impl Program {
    /// Resolve only an unshadowed standard macro through the existing owner.
    pub(super) fn standard_macro(&self, id: Id, path: &[String], name: &str) -> bool {
        if path.len() == 1
            && self.crates[id.0]
                .unit
                .items
                .iter()
                .any(|item| item.kind == Kind::Macro && logical_name(&item.name) == path[0])
        {
            return false;
        }
        let standard = ["std".to_owned(), name.to_owned()];
        self.standard_api(id, path, &["std", name])
            || (self
                .imported_path(id, path)
                .is_some_and(|resolved| resolved == [name])
                && self.standard_api(id, &standard, &["std", name]))
    }
}
