use std::collections::HashSet;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_tween::target::TransformProperty;
use acacia_tween::{TweenBindings, TweenError, TweenTarget, TweenType};
use acacia_value::ValueShape;
use glam::{Quat, Vec2, Vec3, Vec4};

use super::{TweenPreviewBinding, TweenPreviewTarget};

/// A package's binding of the preview targets whose values its engine crate
/// owns: a camera's projection, an audio voice, a renderer's material.
pub struct TweenPreviewAdapter {
    /// The package whose editor registers the adapter.
    pub package: &'static str,
    /// Bind `target` on `entity` under `name`, or `None` when the target is
    /// not one this package owns.
    pub bind: Bind,
}

type Bind = fn(&World, &mut TweenBindings, &str, &TweenPreviewTarget, Entity) -> Option<Result<(), TweenError>>;

/// Failure resolving tween preview target descriptions against a world.
#[derive(Debug)]
pub enum TweenPreviewBindingError {
    DuplicateBinding { name: String },
    NodeUnavailable { name: String },
    Bind { name: String, source: TweenError },
}

impl std::fmt::Display for TweenPreviewBindingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DuplicateBinding { name } => write!(f, "Duplicate tween binding '{name}'"),
            Self::NodeUnavailable { name } => write!(f, "Tween binding '{name}': node is unavailable"),
            Self::Bind { name, source } => write!(f, "Tween binding '{name}': {source}"),
        }
    }
}

impl std::error::Error for TweenPreviewBindingError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Bind { source, .. } => Some(source),
            Self::DuplicateBinding { .. } | Self::NodeUnavailable { .. } => None,
        }
    }
}

pub fn resolve_bindings(
    world: &World,
    descriptions: &[TweenPreviewBinding],
    node_entity: impl Fn(&str) -> Option<Entity>,
) -> Result<TweenBindings, TweenPreviewBindingError> {
    let mut bindings = TweenBindings::new();
    let mut names = HashSet::new();
    for binding in descriptions {
        if !names.insert(binding.name.as_str()) {
            return Err(TweenPreviewBindingError::DuplicateBinding {
                name: binding.name.clone(),
            });
        }
        let entity = node_entity(&binding.node_id)
            .filter(|entity| world.is_alive(*entity))
            .ok_or_else(|| TweenPreviewBindingError::NodeUnavailable {
                name: binding.name.clone(),
            })?;
        bind(world, &mut bindings, binding, entity).map_err(|source| TweenPreviewBindingError::Bind {
            name: binding.name.clone(),
            source,
        })?;
    }
    Ok(bindings)
}

fn bind(
    world: &World,
    bindings: &mut TweenBindings,
    binding: &TweenPreviewBinding,
    entity: Entity,
) -> Result<(), TweenError> {
    macro_rules! transform {
        ($method:ident) => {
            bindings.bind_target(binding.name.as_str(), TweenTarget::$method(entity)?)?
        };
    }
    match &binding.target {
        TweenPreviewTarget::Transform(property) => {
            use TransformProperty::*;
            match property {
                LocalPosition2D => transform!(local_position_2d),
                LocalPosition3D => transform!(local_position_3d),
                LocalRotation2D => transform!(local_rotation_2d),
                LocalRotation3D => transform!(local_rotation_3d),
                LocalScale2D => transform!(local_scale_2d),
                LocalScale3D => transform!(local_scale_3d),
                WorldPosition2D => transform!(world_position_2d),
                WorldPosition3D => transform!(world_position_3d),
                WorldRotation2D => transform!(world_rotation_2d),
                WorldRotation3D => transform!(world_rotation_3d),
                WorldScale2D => transform!(world_scale_2d),
                WorldScale3D => transform!(world_scale_3d),
            };
        }
        TweenPreviewTarget::Component { component, field, kind } => {
            let mut infos = world.component_registry().iter().filter(|info| info.name == component);
            let info = infos.next().ok_or(TweenError::MissingBinding)?;
            if infos.next().is_some() || !world.has_component_by_id(entity, info.type_id) {
                return Err(TweenError::MissingBinding);
            }
            let id = info.type_id;
            fn target<T: TweenType>(
                world: &World,
                entity: Entity,
                id: acacia_core::ComponentTypeId,
                field: &str,
            ) -> Result<TweenTarget<T>, TweenError> {
                TweenTarget::component(entity, acacia_tween::engine::binding_resolve::<T>(world, id, field)?)
            }
            macro_rules! component {
                ($ty:ty) => {
                    bindings.bind_target(
                        binding.name.as_str(),
                        target::<$ty>(world, entity, id, field)?,
                    )?
                };
            }
            match kind {
                ValueShape::Float => component!(f32),
                ValueShape::Vec2 => component!(Vec2),
                ValueShape::Vec3 => component!(Vec3),
                ValueShape::Vec4 => component!(Vec4),
                ValueShape::Quat => component!(Quat),
                ValueShape::Color => component!(acacia_core::Color),
                _ => return Err(TweenError::TypeMismatch),
            };
        }
        target => acacia_editor_protocol::editor_registry()
            .entries::<TweenPreviewAdapter>()
            .iter()
            .find_map(|adapter| (adapter.bind)(world, bindings, &binding.name, target, entity))
            .unwrap_or(Err(TweenError::MissingBinding))?,
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/tween_preview/bindings.rs"]
mod tests;
