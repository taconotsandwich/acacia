mod info;
mod lifecycle;
mod registry;
mod type_id;

pub use info::{
    ComponentInfo, EnableableComponent, RemovalPolicy, RequiredComponent, RequiredDefaultFn,
};
pub use lifecycle::{CloneFn, DropFn};
pub use registry::ComponentRegistry;
pub use type_id::{ComponentTypeId, TypedComponentTypeId};

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/component/mod.rs"]
mod tests;
