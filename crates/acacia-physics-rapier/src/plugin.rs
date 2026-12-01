//! Shared plugin utilities across 2D and 3D Rapier physics plugins.

use std::fmt;

use acacia_app::App;
use acacia_ecs::Resource;

/// Error returned when node component descriptor registration cannot locate or
/// create a `NodeComponentRegistry` resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissingNodeComponentRegistryError {
    TwoD,
    ThreeD,
}

impl fmt::Display for MissingNodeComponentRegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TwoD => f.write_str(
                "NodeComponentRegistry is missing; add NodePlugin before PhysicsPlugin2D \
                 to enable physics2d component serialization",
            ),
            Self::ThreeD => f.write_str(
                "NodeComponentRegistry is missing; add NodePlugin before PhysicsPlugin \
                 to enable physics component serialization",
            ),
        }
    }
}

impl std::error::Error for MissingNodeComponentRegistryError {}

/// Ensure resource `R` exists on `app.world`, mutably borrowing it for node
/// descriptor registration.
pub fn with_node_registry_or_insert<R: Resource + Default>(
    app: &mut App,
    err: MissingNodeComponentRegistryError,
    register: impl FnOnce(&mut R),
) -> Result<(), MissingNodeComponentRegistryError> {
    if app.world.get_resource::<R>().is_none() {
        app.world.insert_resource(R::default());
    }
    let registry = app.world.get_resource_mut::<R>().ok_or(err)?;
    register(registry);
    Ok(())
}
