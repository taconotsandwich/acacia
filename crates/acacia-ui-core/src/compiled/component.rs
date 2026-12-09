//! Component expansion: which instance a compiled node came out of.
//!
//! A component definition is an authoring construct; it never mounts. What
//! survives compilation is the expansion: the nodes the definition's body was
//! copied into, and the instance each copy belongs to. That instance chain is
//! the projection path an element identity extends, so two copies of the same
//! authored element are distinct without anyone hashing a name or counting a
//! position in a child array.

use serde::{Deserialize, Serialize};

use crate::compiled::strings::CompiledStringId;

/// One component expansion in a compiled document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CompiledInstanceId(u32);

impl CompiledInstanceId {
    /// The id at `index`.
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// This id's index into the instance table.
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// One expanded component instance.
///
/// Instances are recorded in expansion order and an instance's `parent` is
/// always an earlier one, so following the chain terminates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledComponentInstance {
    /// The name of the component that was expanded.
    pub component: CompiledStringId,
    /// The instance this one was expanded inside, or `None` when the use site
    /// was written at document scope.
    pub parent: Option<CompiledInstanceId>,
    /// The file and line of the custom element that made this instance.
    pub source: super::source::CompiledSourceLocation,
}
