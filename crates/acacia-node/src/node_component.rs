//! Derived component descriptors: the trait `#[derive(NodeComponent)]`
//! implements, and the registration glue that turns it into the registry's
//! `NodeComponentDescriptor`.
//!
//! A component registration is three things — a `ComponentDescriptor` carrying
//! the stable ids and the field schema, a decoder, and (in authoring and test
//! builds) an encoder plus a default-value factory. Written by hand each one
//! restates the field list, so the three drift apart independently. The derive
//! reads the field list once and emits all three from it.

use alloc::sync::Arc;
use alloc::vec::Vec;

use acacia_api_desc::ComponentDescriptor;
use acacia_core::ComponentTypeId;

use crate::error::NodeError;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use crate::registry::{DefaultFn, SerializeFn};
use crate::registry::{DeserializeFn, NodeComponentDescriptor};

mod curve;
mod entity_ref;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub mod equivalence;
mod field;
mod group;

pub use curve::OptionalCurveField;
pub use entity_ref::{OptionalEntityRefField, with_entity_ref_list, with_entity_ref_rows, with_optional_entity_ref};
pub use field::{DescriptorField, asset_reference_is_none, expect_table, field_error, reject_legacy_casts_shadows};
pub use group::{DescriptorFieldGroup, encode_group_default, group_key};

/// The descriptor and codecs `#[derive(NodeComponent)]` generates.
pub trait NodeComponent: Send + Sync + Sized + 'static {
    /// The registry's schema name; the name the ECS registers the component
    /// under and the name decode diagnostics quote.
    const COMPONENT_NAME: &'static str;

    /// The stable descriptor key. It seeds the UUIDv5 `DescriptorId` and every
    /// `FieldId`, so it is a cross-process contract: baked assets and the
    /// managed side address fields by ids derived from it.
    const DESCRIPTOR_KEY: &'static str;

    fn component_descriptor() -> ComponentDescriptor;

    fn decode_component(value: &acacia_binary::Value) -> Result<Self, NodeError>;

    fn encode_component(&self) -> acacia_binary::Value;

    /// The authored table a freshly added component starts from. It is built
    /// from the per-field defaults, not from `Default::default()`, because a
    /// component's runtime default may not be its authored default.
    fn default_component_value() -> acacia_binary::Value;
}

/// The registration every derived component shares: descriptor plus decoder.
///
/// The encoder and the default factory are attached separately by
/// [`with_authoring_codecs`] so the derive can gate them on the *component
/// crate's* `authoring` feature, exactly as the hand-written registrations did.
pub fn registration<T: NodeComponent>() -> NodeComponentDescriptor {
    let deserialize_fn: DeserializeFn = Arc::new(|world, entity, value| {
        let component = T::decode_component(value)?;
        world.add_component(entity, component);
        Ok(())
    });
    NodeComponentDescriptor::with_component_descriptor(
        T::COMPONENT_NAME,
        T::component_descriptor(),
        ComponentTypeId::of::<T>(),
        deserialize_fn,
        Vec::new(),
    )
}

/// Attach the saving half of a derived registration.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn with_authoring_codecs<T: NodeComponent>(registration: NodeComponentDescriptor) -> NodeComponentDescriptor {
    let serialize_fn: SerializeFn = Arc::new(|world, entity| {
        Ok(world
            .get_component::<T>(entity)
            .map(|component| T::encode_component(&*component)))
    });
    let default_fn: DefaultFn = Arc::new(|| Ok(T::default_component_value()));
    registration.with_authoring(serialize_fn, Some(default_fn))
}

/// Paths the generated code resolves through, so a component crate needs no
/// direct dependency on the descriptor or value crates beyond `acacia-node`.
#[doc(hidden)]
pub mod __derive {
    pub use acacia_api_desc as desc;
    pub use acacia_api_desc::{component_descriptor, field_descriptor};
    pub use acacia_binary as binary;
}

#[cfg(all(test, feature = "std"))]
#[path = "tests/node_component/group_tests/mod.rs"]
mod group_tests;

#[cfg(all(test, feature = "std"))]
#[path = "tests/node_component/mod.rs"]
mod tests;
