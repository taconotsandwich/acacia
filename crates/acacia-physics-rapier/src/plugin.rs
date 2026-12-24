//! Shared plugin utilities across 2D and 3D Rapier physics plugins.

use acacia_app::App;
use acacia_ecs::Resource;

/// Error returned when node component descriptor registration cannot locate or
/// create a `NodeComponentRegistry` resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MissingNodeComponentRegistryError {
    #[error(
        "NodeComponentRegistry is missing; add NodePlugin before PhysicsPlugin2D \
         to enable physics2d component serialization"
    )]
    TwoD,
    #[error(
        "NodeComponentRegistry is missing; add NodePlugin before PhysicsPlugin \
         to enable physics component serialization"
    )]
    ThreeD,
}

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
    let mut registry = app.world.get_resource_mut::<R>().ok_or(err)?;
    register(&mut registry);
    Ok(())
}
