use std::collections::HashSet;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_tween::target::TransformProperty;
use acacia_tween::{
    TweenBinding, TweenBindings, TweenError, TweenTarget, TweenType, TweenValueKind,
};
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

type Bind = fn(
    &World,
    &mut TweenBindings,
    &str,
    &TweenPreviewTarget,
    Entity,
) -> Option<Result<(), TweenError>>;

/// The preview target bindings of each linked package editor.
#[linkme::distributed_slice]
pub static TWEEN_PREVIEW_ADAPTERS: [TweenPreviewAdapter];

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
        TweenPreviewTarget::Ui {
            element,
            property,
            kind,
        } => {
            let name = binding.name.as_str();
            let store = world
                .get_resource::<acacia_ui_mount::UiDocumentStore>()
                .ok_or(TweenError::MissingBinding)?;
            let document = store.get(entity).ok_or(TweenError::MissingBinding)?;
            let element = document
                .element_handle(element)
                .ok_or(TweenError::MissingBinding)?;
            let property =
                acacia_ui_style::longhand_id(property).ok_or(TweenError::MissingBinding)?;
            match kind {
                TweenValueKind::Scalar => {
                    bindings
                        .bind_target(name, TweenTarget::ui_float(entity, element, property)?)?;
                }
                TweenValueKind::Vector2 => {
                    bindings
                        .bind_target(name, TweenTarget::ui_vector2(entity, element, property)?)?;
                }
                TweenValueKind::Vector4 => {
                    bindings.bind_target(
                        name,
                        TweenTarget::<Vec4>::ui_color(entity, element, property)?,
                    )?;
                }
                TweenValueKind::Color => {
                    bindings.bind_target(
                        name,
                        TweenTarget::<acacia_tween::TweenColor>::ui_color(
                            entity, element, property,
                        )?,
                    )?;
                }
                _ => return Err(TweenError::TypeMismatch),
            }
        }
        target => TWEEN_PREVIEW_ADAPTERS
            .iter()
            .find_map(|adapter| (adapter.bind)(world, bindings, &binding.name, target, entity))
            .unwrap_or(Err(TweenError::MissingBinding))?,
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/tween_preview/bindings.rs"]
mod tests;
