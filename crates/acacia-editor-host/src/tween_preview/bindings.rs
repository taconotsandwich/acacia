use std::collections::HashSet;

use acacia_core::Entity;
use acacia_ecs::World;
pub use acacia_editor::tween_preview::{TweenPreviewBinding, TweenPreviewTarget};
use acacia_tween::target::TransformProperty;
use acacia_tween::{
    TweenBinding, TweenBindings, TweenError, TweenTarget, TweenType, TweenValueKind,
};
use glam::{Quat, Vec2, Vec3, Vec4};

mod adapters;

pub fn resolve_bindings(
    world: &World,
    descriptions: &[TweenPreviewBinding],
    node_entity: impl Fn(&str) -> Option<Entity>,
) -> Result<TweenBindings, String> {
    let mut bindings = TweenBindings::new();
    let mut names = HashSet::new();
    for binding in descriptions {
        if !names.insert(binding.name.as_str()) {
            return Err(format!("Duplicate tween binding '{}'", binding.name));
        }
        let entity = node_entity(&binding.node_id)
            .filter(|entity| world.is_alive(*entity))
            .ok_or_else(|| format!("Tween binding '{}': node is unavailable", binding.name))?;
        bind(world, &mut bindings, binding, entity)
            .map_err(|error| format!("Tween binding '{}': {error}", binding.name))?;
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
        TweenPreviewTarget::Component {
            component,
            field,
            kind,
        } => {
            let mut infos = world
                .component_registry()
                .iter()
                .filter(|info| info.name == component);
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
                TweenTarget::component(entity, TweenBinding::<T>::resolve(world, id, field)?)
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
                TweenValueKind::Scalar => component!(f32),
                TweenValueKind::Vector2 => component!(Vec2),
                TweenValueKind::Vector3 => component!(Vec3),
                TweenValueKind::Vector4 => component!(Vec4),
                TweenValueKind::Quaternion => component!(Quat),
                TweenValueKind::Color => component!(acacia_tween::TweenColor),
            };
        }
        target => adapters::bind(world, bindings, &binding.name, target, entity)?,
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/tween_preview/bindings.rs"]
mod tests;
