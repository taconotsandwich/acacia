use std::collections::HashSet;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_tween::target::TransformProperty;
use acacia_tween::{
    TweenBinding, TweenBindings, TweenError, TweenTarget, TweenType, TweenValueKind,
};
use glam::{Quat, Vec2, Vec3, Vec4};

/// Session-owned symbolic binding. Node identities are resolved again whenever
/// a preview starts; entity handles never become part of the reusable asset.
#[derive(Clone, Debug)]
pub struct TweenPreviewBinding {
    pub name: String,
    pub node_id: String,
    pub target: TweenPreviewTarget,
}

#[derive(Clone, Debug)]
pub enum TweenPreviewTarget {
    Transform(TransformProperty),
    Component {
        component: String,
        field: String,
        kind: TweenValueKind,
    },
}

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
            };
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_tween::{TweenClip, TweenPreview};

    #[test]
    fn registered_component_bindings_use_typed_native_access_and_restore() {
        struct Color {
            value: Vec4,
        }
        let mut world = World::new();
        world.register_component::<Color>("Color");
        let entity = world.spawn();
        world.add_component(entity, Color { value: Vec4::ONE });
        TweenBinding::<Vec4>::register_native::<Color>(
            &mut world,
            "value",
            0,
            |c| c.value,
            |c, v| c.value = v,
        )
        .unwrap();
        let binding = TweenPreviewBinding {
            name: "color".into(),
            node_id: "node".into(),
            target: TweenPreviewTarget::Component {
                component: "Color".into(),
                field: "value".into(),
                kind: TweenValueKind::Vector4,
            },
        };
        let bindings =
            resolve_bindings(&world, std::slice::from_ref(&binding), |_| Some(entity)).unwrap();
        let clip = TweenClip::to(
            TweenTarget::<Vec4>::named("color").unwrap(),
            Vec4::ZERO,
            1.,
            Default::default(),
        )
        .unwrap();
        {
            let mut preview = TweenPreview::begin(&mut world, &clip, &bindings).unwrap();
            preview.seek(0.5).unwrap();
            assert_eq!(
                preview
                    .world()
                    .get_component::<Color>(entity)
                    .unwrap()
                    .value,
                Vec4::splat(0.5)
            );
        }
        assert_eq!(
            world.get_component::<Color>(entity).unwrap().value,
            Vec4::ONE
        );
        assert!(
            resolve_bindings(&world, &[binding.clone(), binding.clone()], |_| Some(
                entity
            ))
            .is_err()
        );
        assert!(resolve_bindings(&world, std::slice::from_ref(&binding), |_| None).is_err());
        let bad = TweenPreviewBinding {
            target: TweenPreviewTarget::Component {
                component: "Color".into(),
                field: "value".into(),
                kind: TweenValueKind::Quaternion,
            },
            ..binding
        };
        assert!(resolve_bindings(&world, &[bad], |_| Some(entity)).is_err());
    }
}
