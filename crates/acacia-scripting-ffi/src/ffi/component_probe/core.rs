pub(super) fn exists(
    _world: &acacia_ecs::world::World,
    _entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        33 => gated_component_exists!(
            33,
            feature = "dimension-3d",
            _world,
            _entity,
            acacia_ecs::transform3d::LocalTransform3D
        ),
        53 => gated_component_exists!(
            53,
            feature = "dimension-2d",
            _world,
            _entity,
            acacia_ecs::transform2d::LocalTransform2D
        ),
        71 => gated_component_exists!(71, feature = "dimension-3d", _world, _entity, acacia_zone::Zone3D),
        72 => gated_component_exists!(72, feature = "dimension-2d", _world, _entity, acacia_zone::Zone2D),
        _ => None,
    }
}
