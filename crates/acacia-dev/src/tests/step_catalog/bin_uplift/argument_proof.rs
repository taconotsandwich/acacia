use super::super::names::Argument;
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
    ) -> Vec<&super::super::names::Names> {
        let proven = if words.is_empty() {
            BTreeSet::new()
        } else {
            self.argument_inputs(id, test)
        };
        self.item(id).names.selected(words, &proven)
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

    /// Only the standard String conversion preserves an already-proven argv
    /// value. Unknown aliases, globs and locally declared owners keep union.
    fn canonical_string(&self, id: Id, owner: &[String]) -> bool {
        let Some(first) = owner.first() else {
            return false;
        };
        let item = self.item(id);
        let unit = &self.crates[id.0].unit;
        if item.generics.contains(first)
            || unit.types.contains_key(first)
            || unit.types.contains_key("String")
            || item
                .names
                .selected(&[], &BTreeSet::new())
                .iter()
                .any(|names| names.local_items)
            || self.modules[id.0].iter().any(|module| {
                module
                    .last()
                    .is_some_and(|name| name == "std" || name == "alloc")
            })
        {
            return false;
        }
        let canonical = |path: &[String]| {
            path == ["std", "string", "String"] || path == ["alloc", "string", "String"]
        };
        let mut resolved = None;
        for end in (0..=item.module.len()).rev() {
            let imports = unit
                .uses
                .get(&item.module[..end])
                .into_iter()
                .flatten()
                .collect::<Vec<_>>();
            if imports
                .iter()
                .any(|(name, _)| name == "*" || name == "std" || name == "alloc")
            {
                return false;
            }
            if resolved.is_some() {
                continue;
            }
            let bindings = imports
                .iter()
                .filter(|(name, _)| name == first)
                .collect::<Vec<_>>();
            if !bindings.is_empty() {
                if bindings.len() != 1 {
                    return false;
                }
                let mut path = bindings[0].1.clone();
                path.extend_from_slice(&owner[1..]);
                resolved = Some(path);
            } else if self.modules[id.0].contains(
                &item.module[..end]
                    .iter()
                    .cloned()
                    .chain(owner.first().cloned())
                    .collect::<Vec<_>>(),
            ) {
                return false;
            }
        }
        resolved
            .as_deref()
            .map_or_else(|| owner == ["String"] || canonical(owner), canonical)
    }

    fn passes_process_args(&self, caller: Id, callee: Id, parameter: usize) -> bool {
        if caller.0 != callee.0 {
            return false;
        }
        let mut references = 0;
        let mut calls = 0;
        let item = self.item(caller);
        for names in item.names.selected(&[], &BTreeSet::new()) {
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

    /// Resolve the canonical process API through explicit module imports.
    /// Unknown imports, local item shadowing and a nonstandard Vec keep union.
    fn process_args(&self, id: Id, path: &[String]) -> bool {
        let item = self.item(id);
        let unit = &self.crates[id.0].unit;
        if item
            .names
            .selected(&[], &BTreeSet::new())
            .iter()
            .any(|names| names.local_items)
            || unit.types.contains_key("Vec")
            || self.modules[id.0].contains(&vec!["std".to_owned()])
        {
            return false;
        }
        for end in (0..=item.module.len()).rev() {
            let imports = unit
                .uses
                .get(&item.module[..end])
                .into_iter()
                .flatten()
                .collect::<Vec<_>>();
            if imports.iter().any(|(name, target)| {
                name == "*" || (name == "Vec" && target != &["std", "vec", "Vec"])
            }) {
                return false;
            }
            let Some(first) = path.first() else {
                return false;
            };
            let bindings = imports
                .iter()
                .filter(|(name, _)| name == first)
                .collect::<Vec<_>>();
            if !bindings.is_empty() {
                if bindings.len() != 1 {
                    return false;
                }
                let mut resolved = bindings[0].1.clone();
                resolved.extend_from_slice(&path[1..]);
                return resolved == ["std", "env", "args"];
            }
            if self.modules[id.0].contains(
                &item.module[..end]
                    .iter()
                    .cloned()
                    .chain(path.first().cloned())
                    .collect::<Vec<_>>(),
            ) {
                return false;
            }
        }
        path == ["std", "env", "args"]
    }
}
