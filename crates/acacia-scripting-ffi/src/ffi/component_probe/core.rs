pub(super) fn exists(
    _world: &acacia_ecs::world::World,
    _entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        #[cfg(feature = "dimension-3d")]
        33 => Some((
            acacia_core::ComponentTypeId::of::<acacia_ecs::transform3d::LocalTransform3D>(),
            _world
                .get_component::<acacia_ecs::transform3d::LocalTransform3D>(_entity)
                .is_some(),
        )),
        #[cfg(feature = "dimension-2d")]
        53 => Some((
            acacia_core::ComponentTypeId::of::<acacia_ecs::transform2d::LocalTransform2D>(),
            _world
                .get_component::<acacia_ecs::transform2d::LocalTransform2D>(_entity)
                .is_some(),
        )),
        _ => None,
    }
}
