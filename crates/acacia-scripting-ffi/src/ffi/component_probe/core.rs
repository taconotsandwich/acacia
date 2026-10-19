pub(super) fn exists(
    _world: &acacia_ecs::world::World,
    _entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        33 => gated_component_exists!(
            33,
            feature = "dimension-3d",
            acacia_ecs::transform3d::LocalTransform3D,
            _world
                .get_component::<acacia_ecs::transform3d::LocalTransform3D>(_entity)
                .is_some()
        ),
        53 => gated_component_exists!(
            53,
            feature = "dimension-2d",
            acacia_ecs::transform2d::LocalTransform2D,
            _world
                .get_component::<acacia_ecs::transform2d::LocalTransform2D>(_entity)
                .is_some()
        ),
        68 => gated_component_exists!(
            68,
            feature = "dimension-3d",
            acacia_zone::Zone3D,
            _world
                .get_component::<acacia_zone::Zone3D>(_entity)
                .is_some()
        ),
        69 => gated_component_exists!(
            69,
            feature = "dimension-2d",
            acacia_zone::Zone2D,
            _world
                .get_component::<acacia_zone::Zone2D>(_entity)
                .is_some()
        ),
        _ => None,
    }
}
