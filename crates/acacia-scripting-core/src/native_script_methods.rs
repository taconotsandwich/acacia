//! Rust script method tables, published for the managed timeline binder.
//!
//! The managed FFI crate cannot depend on a script backend, so the Rust
//! backend publishes its tables and one invoke function here. Lookup follows
//! the managed `ScriptRuntime.RegisterScriptMethods` rules: a full name always
//! resolves, and a simple name resolves only while one script type owns it.

use alloc::{collections::BTreeMap, string::String, sync::Arc, vec::Vec};

use acacia_ecs::{Entity, Resource, World};

use crate::ScriptTypeId;

/// How a script type name matched a method table. The values are the managed
/// `ScriptMethodMatch` values, so the binder can compare both languages.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScriptMethodMatch {
    None = 0,
    FullName = 1,
    SimpleName = 2,
    /// The simple name belongs to more than one script type; only their full
    /// names resolve.
    SharedSimpleName = 3,
}

/// Why a native method call did not run to completion.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeMethodFailure {
    /// No registered script type has this id.
    UnknownScript,
    /// The script type has no method of this name.
    UnknownMethod,
    /// The entity has no instance of the script type.
    MissingScript,
    /// The method panicked or the instance could not be borrowed.
    Faulted,
}

pub type NativeMethodInvokeFn =
    dyn Fn(&mut World, Entity, ScriptTypeId, &str) -> Result<(), NativeMethodFailure> + Send + Sync;

/// The result of looking a `(type name, method)` pair up.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeMethodLookup {
    pub matched: ScriptMethodMatch,
    /// The matched script type, for a full or simple name match.
    pub script_type: Option<ScriptTypeId>,
    /// Whether the matched script type has the method.
    pub has_method: bool,
}

#[derive(Clone)]
struct MethodTable {
    script_type: ScriptTypeId,
    /// Method names, sorted for binary search.
    methods: Vec<String>,
}

/// Every Rust script type that declares methods, by full and simple name.
#[derive(Clone)]
pub struct NativeScriptMethods {
    by_full_name: BTreeMap<String, MethodTable>,
    /// Simple name to full name; `None` marks a simple name two types share.
    by_simple_name: BTreeMap<String, Option<String>>,
    invoke: Arc<NativeMethodInvokeFn>,
}

impl Resource for NativeScriptMethods {}

impl NativeScriptMethods {
    pub fn new(invoke: Arc<NativeMethodInvokeFn>) -> Self {
        Self {
            by_full_name: BTreeMap::new(),
            by_simple_name: BTreeMap::new(),
            invoke,
        }
    }

    /// Register a script type's methods under its `<crate>::<Type>` name.
    pub fn register(
        &mut self,
        full_name: &str,
        script_type: ScriptTypeId,
        mut methods: Vec<String>,
    ) {
        methods.sort_unstable();
        methods.dedup();
        self.by_full_name.insert(
            full_name.into(),
            MethodTable {
                script_type,
                methods,
            },
        );
        let simple = full_name.rsplit("::").next().unwrap_or(full_name);
        let shared = self
            .by_simple_name
            .get(simple)
            .is_some_and(|existing| existing.as_deref() != Some(full_name));
        self.by_simple_name
            .insert(simple.into(), (!shared).then(|| full_name.into()));
    }

    pub fn lookup(&self, type_name: &str, method: &str) -> NativeMethodLookup {
        let (matched, table) = match self.by_full_name.get(type_name) {
            Some(table) => (ScriptMethodMatch::FullName, Some(table)),
            None => match self.by_simple_name.get(type_name) {
                Some(Some(full_name)) => (
                    ScriptMethodMatch::SimpleName,
                    self.by_full_name.get(full_name),
                ),
                Some(None) => (ScriptMethodMatch::SharedSimpleName, None),
                None => (ScriptMethodMatch::None, None),
            },
        };
        NativeMethodLookup {
            matched,
            script_type: table.map(|table| table.script_type),
            has_method: table.is_some_and(|table| {
                table
                    .methods
                    .binary_search_by(|name| name.as_str().cmp(method))
                    .is_ok()
            }),
        }
    }

    /// The invoke function, cloned out so the caller can lend it the world.
    pub fn invoker(&self) -> Arc<NativeMethodInvokeFn> {
        Arc::clone(&self.invoke)
    }
}

#[cfg(test)]
#[path = "tests/native_script_methods/mod.rs"]
mod tests;
