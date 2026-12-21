pub fn node_rect_count(world: &World, entity: acacia_core::Entity, idx: Entity) -> usize {
    canvas(world, entity)
        .geometry_cache
        .get(idx)
        .map_or(0, |geo| geo.rects.len())
}
