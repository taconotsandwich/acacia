//! The workspace's compiled targets as one program: which items each item
//! names, resolved the way Rust would where the syntax tells, and every
//! candidate where it does not, so a reach over-approximates the calls a
//! test or command makes. A method call reaches every method of that name
//! whose type the run can hold a value of, and naming a type reaches its
//! trait implementations, since code outside the workspace calls those
//! wherever a value of the type goes.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use super::names::{Argument, Names};
#[path = "compiler_context.rs"]
mod compiler_context;
#[path = "program_reach.rs"]
mod program_reach;
pub(super) use compiler_context::{Compiler, Features, admitted as feature_admitted};
#[path = "argument_proof.rs"]
mod argument_proof;
#[path = "directory_proof.rs"]
mod directory_proof;
#[path = "method_proof.rs"]
mod method_proof;
#[path = "process_proof.rs"]
mod process_proof;
use super::source::{Item, Kind, Unit};

/// An item: its crate's index, then its index in the crate.
pub(super) type Id = (usize, usize);

/// One compiled target and the library crates it can name.
pub(super) struct Crate {
    pub(super) package: String,
    pub(super) target: String,
    /// Its Cargo target kinds, sorted and joined with `+`, as the inventory
    /// spells them.
    pub(super) kind: String,
    pub(super) unit: Arc<Unit>,
    /// The crates it names, by the identifier it names them with, its
    /// development dependencies among them.
    pub(super) deps: BTreeMap<String, usize>,
    /// Canonical Cargo metadata for non-workspace dependencies, by Rust name.
    pub(super) external_dependencies:
        BTreeMap<String, BTreeSet<super::workspace::ExternalDependency>>,
    /// The crates it links into whatever links it: its normal dependencies.
    pub(super) normal: BTreeSet<usize>,
}

/// A name looked up in a module: (crate, module, name).
type Lookup = (usize, Vec<String>, String);

/// A module path looked up in a module: (crate, module, path).
type ScopeKey = (usize, Vec<String>, Vec<String>);

/// The modules a path names, as (crate, module).
type Scopes = Rc<Vec<(usize, Vec<String>)>>;

/// An item and the words it keeps, which choose its arms.
type Choice = (Id, Vec<String>, Option<usize>, Option<Features>);
type ArgumentProofs = BTreeMap<(Id, Option<usize>), BTreeSet<Argument>>;

pub(super) struct Program {
    pub(super) crates: Vec<Crate>,
    /// Optional dependency aliases and the local features that activate them.
    pub(super) optional_dependencies: BTreeMap<(String, String), BTreeSet<String>>,
    /// Each crate's unassociated items, macros aside, by name.
    declared: Vec<BTreeMap<String, Vec<usize>>>,
    /// Every associated item, by name.
    associated: BTreeMap<String, Vec<Id>>,
    /// Every associated function that takes `self`, by name.
    methods: BTreeMap<String, Vec<Id>>,
    /// Every associated item, by (type or trait, name).
    owned: BTreeMap<(String, String), Vec<Id>>,
    /// Every member of a trait implementation, by the type it implements
    /// the trait for.
    implemented: BTreeMap<String, Vec<Id>>,
    /// Every `macro_rules!` definition, by name.
    macros: BTreeMap<String, Vec<Id>>,
    /// Each crate's modules: every module an item or `use` sits in, and its
    /// ancestors.
    modules: Vec<BTreeSet<Vec<String>>>,
    /// The crates a binary built from each crate links.
    links: Vec<BTreeSet<usize>>,
    lookups: RefCell<BTreeMap<Lookup, Rc<BTreeSet<Id>>>>,
    scope_cache: RefCell<BTreeMap<ScopeKey, Scopes>>,
    /// Each item's callees through the arms the words it keeps choose, once
    /// resolved.
    callees: RefCell<BTreeMap<Choice, Rc<BTreeSet<Id>>>>,
    argument_cache: RefCell<ArgumentProofs>,
    /// The literals the arms of each item's `match`es test, by crate and
    /// item.
    arms: Vec<Vec<BTreeSet<String>>>,
    /// The literals any arm tests: no other word chooses one.
    dispatching: BTreeSet<String>,
    /// The items whose bodies say each word: a path segment, a method or a
    /// macro, and for a segment a `use` renames, the name it renames.
    mentions: OnceCell<BTreeMap<String, Vec<Id>>>,
    /// Each item's callers, once looked for.
    callers: RefCell<BTreeMap<Id, Rc<Vec<Id>>>>,
    /// Every type the workspace defines, by name.
    types: BTreeMap<String, usize>,
    /// Each type's field types: a value of the type holds values of these.
    fields: Vec<Vec<usize>>,
    /// Each item's workspace types, by crate and item: its own type, those
    /// its signature spells and those its body names through every arm.
    typed: Vec<Vec<Vec<usize>>>,
}

impl Program {
    pub(super) fn clear_run_cache(&self) {
        self.callees.borrow_mut().clear();
        self.argument_cache
            .borrow_mut()
            .retain(|(_, test), _| test.is_none());
    }

    pub(super) fn new(crates: Vec<Crate>) -> Program {
        let mut declared = vec![BTreeMap::<String, Vec<usize>>::new(); crates.len()];
        let mut associated = BTreeMap::<String, Vec<Id>>::new();
        let mut methods = BTreeMap::<String, Vec<Id>>::new();
        let mut owned = BTreeMap::<(String, String), Vec<Id>>::new();
        let mut implemented = BTreeMap::<String, Vec<Id>>::new();
        let mut macros = BTreeMap::<String, Vec<Id>>::new();
        let mut modules = vec![BTreeSet::new(); crates.len()];
        for (krate, compiled) in crates.iter().enumerate() {
            for (at, item) in compiled.unit.items.iter().enumerate() {
                let id = (krate, at);
                if !item.owners.is_empty() {
                    associated.entry(item.name.clone()).or_default().push(id);
                    if item.receiver {
                        methods.entry(item.name.clone()).or_default().push(id);
                    }
                    for owner in &item.owners {
                        owned
                            .entry((owner.clone(), item.name.clone()))
                            .or_default()
                            .push(id);
                    }
                    if let [implementing, _] = item.owners.as_slice() {
                        implemented
                            .entry(implementing.clone())
                            .or_default()
                            .push(id);
                    }
                } else if item.kind == Kind::Macro {
                    macros.entry(item.name.clone()).or_default().push(id);
                } else {
                    declared[krate]
                        .entry(item.name.clone())
                        .or_default()
                        .push(at);
                }
            }
            for module in compiled.unit.uses.keys() {
                for end in 0..=module.len() {
                    modules[krate].insert(module[..end].to_vec());
                }
            }
            for item in &compiled.unit.items {
                for end in 0..=item.module.len() {
                    modules[krate].insert(item.module[..end].to_vec());
                }
            }
        }
        let mut types = BTreeMap::new();
        for compiled in &crates {
            for name in compiled.unit.types.keys() {
                let next = types.len();
                types.entry(name.clone()).or_insert(next);
            }
        }
        let mut fields = vec![BTreeSet::new(); types.len()];
        for compiled in &crates {
            for (name, spelled) in &compiled.unit.types {
                fields[types[name]].extend(spelled.iter().filter_map(|field| types.get(field)));
            }
        }
        let fields = fields
            .into_iter()
            .map(|fields| fields.into_iter().copied().collect())
            .collect();
        let typed = crates
            .iter()
            .map(|compiled| {
                compiled
                    .unit
                    .items
                    .iter()
                    .map(|item| {
                        item_types(
                            &types,
                            item,
                            &item.names.selected(&[], &BTreeSet::new(), None),
                        )
                    })
                    .collect()
            })
            .collect();
        let arms = crates
            .iter()
            .map(|compiled| {
                compiled
                    .unit
                    .items
                    .iter()
                    .map(|item| {
                        let mut literals = BTreeSet::new();
                        item.names.arm_literals(&mut literals);
                        literals
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let dispatching = arms.iter().flatten().flatten().cloned().collect();
        let links = (0..crates.len())
            .map(|krate| {
                let mut links = BTreeSet::from([krate]);
                let mut queue = crates[krate].deps.values().copied().collect::<Vec<_>>();
                while let Some(other) = queue.pop() {
                    if links.insert(other) {
                        queue.extend(crates[other].normal.iter().copied());
                    }
                }
                links
            })
            .collect();
        Program {
            crates,
            optional_dependencies: BTreeMap::new(),
            declared,
            associated,
            methods,
            owned,
            implemented,
            macros,
            modules,
            links,
            lookups: RefCell::default(),
            scope_cache: RefCell::default(),
            callees: RefCell::default(),
            argument_cache: RefCell::default(),
            arms,
            dispatching,
            mentions: OnceCell::new(),
            callers: RefCell::default(),
            types,
            fields,
            typed,
        }
    }

    /// The workspace types `id` names when `words` selects its arms.
    fn item_types(
        &self,
        id: Id,
        words: &[String],
        test: Option<usize>,
        features: Option<&Features>,
    ) -> Vec<usize> {
        let chosen = self.choosing(id, words);
        if chosen.is_empty() && self.feature_values(id, features).is_none() {
            return self.typed[id.0][id.1].clone();
        }
        let item = self.item(id);
        item_types(
            &self.types,
            item,
            &self.selected(id, &chosen, test, features),
        )
    }

    /// The workspace type whose value a call of `id` needs: its own, for an
    /// associated item of a type the workspace defines.
    fn needs(&self, id: Id) -> Option<usize> {
        self.item(id)
            .owners
            .first()
            .and_then(|owner| self.types.get(owner))
            .copied()
    }

    pub(super) fn item(&self, (krate, at): Id) -> &Item {
        &self.crates[krate].unit.items[at]
    }

    pub(super) fn ids(&self) -> impl Iterator<Item = Id> + '_ {
        self.crates
            .iter()
            .enumerate()
            .flat_map(|(krate, compiled)| (0..compiled.unit.items.len()).map(move |at| (krate, at)))
    }

    /// The crates a binary built from `krate` links: itself, the crates it
    /// names, and theirs, transitively.
    pub(super) fn links(&self, krate: usize) -> &BTreeSet<usize> {
        &self.links[krate]
    }

    /// The items `names`, read in `id`, can reach: what each path resolves
    /// to, every method its method calls name, every macro of a name it
    /// calls, and the trait implementations of every type it names, among
    /// the crates its own crate links.
    fn resolve(&self, id: Id, names: &[&Names]) -> BTreeSet<Id> {
        let item = self.item(id);
        let mut found = BTreeSet::new();
        for names in names {
            for path in &names.paths {
                found.extend(self.path(id.0, item, path));
                for segment in path {
                    let segment = match segment.as_str() {
                        "Self" => item.owners.first().unwrap_or(segment),
                        _ => segment,
                    };
                    found.extend(self.implemented.get(segment).into_iter().flatten());
                }
            }
            for (method, arities) in &names.methods {
                found.extend(
                    self.methods
                        .get(method)
                        .into_iter()
                        .flatten()
                        .copied()
                        .filter(|callee| self.method_arguments(id, *callee, arities)),
                );
            }
            for path in &names.macros {
                if let Some(last) = path.last() {
                    found.extend(self.macros.get(last).into_iter().flatten());
                }
            }
        }
        let links = &self.links[id.0];
        found.retain(|callee| {
            links.contains(&callee.0) && self.item(*callee).kind != Kind::Anonymous
        });
        found
    }

    /// The items `id` can call directly, through the arms of its
    /// literal-dispatching `match`es that `words` selects.
    pub(super) fn callees(
        &self,
        id: Id,
        words: &[String],
        test: Option<usize>,
        features: Option<&Features>,
    ) -> Rc<BTreeSet<Id>> {
        let features = features.filter(|facts| facts.package == self.crates[id.0].package);
        let words = self.choosing(id, words);
        // Test admission affects argument proofs only when an argument selects
        // an arm. The conservative union has the same edges for every root.
        let test = test.filter(|_| !words.is_empty());
        let key = (id, words, test, features.cloned());
        if let Some(found) = self.callees.borrow().get(&key) {
            return Rc::clone(found);
        }
        let found = Rc::new(self.resolve(id, &self.selected(id, &key.1, test, key.3.as_ref())));
        self.callees.borrow_mut().insert(key, Rc::clone(&found));
        found
    }

    /// Only a proven first-argument literal can select an arm. Never
    /// promote a later matching word into the first argument's position.
    fn choosing(&self, id: Id, words: &[String]) -> Vec<String> {
        words
            .first()
            .filter(|word| self.arms[id.0][id.1].contains(*word))
            .cloned()
            .into_iter()
            .collect()
    }

    /// Retain the first argument only when a proven dispatch tests it.
    /// Empty or unrecognized contexts keep the conservative union.
    pub(super) fn dispatching(&self, words: &[String]) -> Vec<String> {
        words
            .first()
            .filter(|word| self.dispatching.contains(*word))
            .cloned()
            .into_iter()
            .collect()
    }

    /// Every item that says each word. A path reaches an item only through
    /// a segment spelling its name, a `use` that renames it, or, for a trait
    /// implementation's member, its type's name, so these are every item
    /// that can call one.
    fn mentions(&self) -> &BTreeMap<String, Vec<Id>> {
        self.mentions.get_or_init(|| {
            let mut renamed = BTreeMap::<&str, BTreeSet<&str>>::new();
            for compiled in &self.crates {
                for (local, full) in compiled.unit.uses.values().flatten() {
                    if let Some(last) = full.last().filter(|last| *last != local) {
                        renamed
                            .entry(local.as_str())
                            .or_default()
                            .insert(last.as_str());
                    }
                }
            }
            let mut mentions = BTreeMap::<String, Vec<Id>>::new();
            for id in self.ids() {
                let item = self.item(id);
                let mut words = BTreeSet::new();
                for names in item.names.selected(&[], &BTreeSet::new(), None) {
                    for segment in names.paths.iter().flatten() {
                        if segment == "Self" {
                            words.extend(item.owners.iter().map(String::as_str));
                        } else {
                            words.insert(segment.as_str());
                        }
                    }
                    words.extend(names.methods.keys().map(String::as_str));
                    words.extend(
                        names
                            .macros
                            .iter()
                            .filter_map(|path| path.last())
                            .map(String::as_str),
                    );
                }
                let originals = words
                    .iter()
                    .filter_map(|word| renamed.get(word))
                    .flatten()
                    .copied()
                    .collect::<Vec<_>>();
                words.extend(originals);
                for word in words {
                    mentions.entry(word.to_owned()).or_default().push(id);
                }
            }
            mentions
        })
    }

    /// The items that can call `id` directly: those that say its name, or
    /// its type's for a trait implementation's member, and resolve to it.
    pub(super) fn callers(&self, id: Id) -> Rc<Vec<Id>> {
        if let Some(found) = self.callers.borrow().get(&id) {
            return Rc::clone(found);
        }
        let item = self.item(id);
        let mentions = self.mentions();
        let mut candidates = BTreeSet::new();
        candidates.extend(mentions.get(&item.name).into_iter().flatten().copied());
        if let [implementing, _] = item.owners.as_slice() {
            candidates.extend(mentions.get(implementing).into_iter().flatten().copied());
        }
        let found = Rc::new(
            candidates
                .into_iter()
                .filter(|&caller| self.callees(caller, &[], None, None).contains(&id))
                .collect::<Vec<_>>(),
        );
        self.callers.borrow_mut().insert(id, Rc::clone(&found));
        found
    }

    /// The items `path`, named in `item`, resolves to: the item it names in
    /// the modules its qualifier resolves to, and every associated item of
    /// that name whose type or trait the qualifier ends with, or any type
    /// when that is a type parameter.
    fn path(&self, krate: usize, item: &Item, path: &[String]) -> BTreeSet<Id> {
        let Some((name, qualifier)) = path.split_last() else {
            return BTreeSet::new();
        };
        let Some(last) = qualifier.last() else {
            return (*self.lookup(krate, &item.module, name)).clone();
        };
        let mut found = BTreeSet::new();
        for (other, module) in self.scopes(krate, &item.module, qualifier).iter() {
            found.extend(self.lookup(*other, module, name).iter());
        }
        if item.generics.contains(last) {
            found.extend(self.associated.get(name).into_iter().flatten());
        } else {
            let owner = match last.as_str() {
                "Self" => item.owners.first(),
                _ => Some(last),
            };
            if let Some(owner) = owner {
                let key = (owner.clone(), name.clone());
                found.extend(self.owned.get(&key).into_iter().flatten());
            }
        }
        found
    }

    /// The modules `qualifier`, written in `module`, names, as (crate,
    /// module): its first segment found among the module's children, its
    /// `use` declarations, the modules its globs bring in and the crates it
    /// names, and the rest found inside each. None for a type or an external
    /// crate. Each step consumes a segment or follows a `use`, so every key
    /// is a suffix of a path the source writes.
    fn scopes(&self, krate: usize, module: &[String], qualifier: &[String]) -> Scopes {
        let key = (krate, module.to_vec(), qualifier.to_vec());
        if let Some(found) = self.scope_cache.borrow().get(&key) {
            return Rc::clone(found);
        }
        // A cycle of `use` declarations finds nothing more the second time.
        self.scope_cache
            .borrow_mut()
            .insert(key.clone(), Rc::new(Vec::new()));
        let found = Rc::new(self.resolve_scopes(krate, module, qualifier));
        self.scope_cache.borrow_mut().insert(key, Rc::clone(&found));
        found
    }

    fn resolve_scopes(
        &self,
        krate: usize,
        module: &[String],
        qualifier: &[String],
    ) -> Vec<(usize, Vec<String>)> {
        let Some((first, rest)) = qualifier.split_first() else {
            return vec![(krate, module.to_vec())];
        };
        match first.as_str() {
            "crate" => return self.scopes(krate, &[], rest).to_vec(),
            "self" => return self.scopes(krate, module, rest).to_vec(),
            "super" => {
                let parent = &module[..module.len().saturating_sub(1)];
                return self.scopes(krate, parent, rest).to_vec();
            }
            "Self" => return Vec::new(),
            _ => {}
        }
        let mut heads = Vec::new();
        let mut child = module.to_vec();
        child.push(first.clone());
        if self.modules[krate].contains(&child) {
            heads.push((krate, child));
        }
        for (local, full) in self.crates[krate]
            .unit
            .uses
            .get(module)
            .into_iter()
            .flatten()
        {
            if local == first {
                heads.extend(self.scopes(krate, module, full).iter().cloned());
            } else if local == "*" {
                for (other, glob) in self.scopes(krate, module, full).iter() {
                    heads.extend(self.scopes(*other, glob, &qualifier[..1]).iter().cloned());
                }
            }
        }
        if let Some(&other) = self.crates[krate].deps.get(first) {
            heads.push((other, Vec::new()));
        }
        let mut scopes = Vec::new();
        for (other, head) in heads {
            scopes.extend(self.scopes(other, &head, rest).iter().cloned());
        }
        scopes
    }

    /// The unassociated items `name` names inside `module`: those declared
    /// there, and those its `use` declarations and globs bring in.
    fn lookup(&self, krate: usize, module: &[String], name: &str) -> Rc<BTreeSet<Id>> {
        let key = (krate, module.to_vec(), name.to_owned());
        if let Some(found) = self.lookups.borrow().get(&key) {
            return Rc::clone(found);
        }
        // A cycle of `use` declarations finds nothing more the second time.
        self.lookups
            .borrow_mut()
            .insert(key.clone(), Rc::new(BTreeSet::new()));
        let mut found = BTreeSet::new();
        for &at in self.declared[krate].get(name).into_iter().flatten() {
            if self.crates[krate].unit.items[at].module == module {
                found.insert((krate, at));
            }
        }
        for (local, full) in self.crates[krate]
            .unit
            .uses
            .get(module)
            .into_iter()
            .flatten()
        {
            let (qualifier, imported) = if local == "*" {
                (&full[..], name)
            } else if local == name {
                match full.split_last() {
                    Some((last, qualifier)) => (qualifier, last.as_str()),
                    None => continue,
                }
            } else {
                continue;
            };
            for (other, scope) in self.scopes(krate, module, qualifier).iter() {
                found.extend(self.lookup(*other, scope, imported).iter());
            }
        }
        let found = Rc::new(found);
        self.lookups.borrow_mut().insert(key, Rc::clone(&found));
        found
    }
}

/// The workspace types among those `item` names: its own type, those its
/// signature spells and the path segments of `names`.
fn item_types(types: &BTreeMap<String, usize>, item: &Item, names: &[&Names]) -> Vec<usize> {
    let mut found = BTreeSet::new();
    let spelled = names.iter().flat_map(|names| names.paths.iter().flatten());
    for name in item.owners.iter().chain(&item.signature).chain(spelled) {
        found.extend(types.get(name.as_str()));
    }
    found.into_iter().collect()
}
