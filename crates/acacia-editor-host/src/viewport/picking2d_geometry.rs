#[cfg(feature = "editor-package-acacia-terrain2d")]
use acacia_ecs::GlobalTransform2D;
use glam::Vec2;

/// Test whether `world_pt` lands in a triangle of a Terrain2D's `mesh`, its
/// fill or any edge or corner batch, placed by `transform` as the render
/// path places it. A degenerate transform is a miss.
#[cfg(feature = "editor-package-acacia-terrain2d")]
pub(super) fn terrain2d_world_hit(
    world_pt: Vec2,
    transform: &GlobalTransform2D,
    mesh: &acacia_terrain::terrain2d::ShapeMesh,
) -> bool {
    let affine = transform.affine();
    if affine.matrix2.determinant().abs() < f32::EPSILON {
        return false;
    }
    let local = affine.inverse().transform_point2(world_pt);
    let hits = |vertices: &[acacia_terrain::terrain2d::ShapeVertex], indices: &[u32]| {
        let corner = |index: u32| vertices.get(index as usize).map(|vertex| vertex.position);
        indices.as_chunks::<3>().0.iter().any(|&[a, b, c]| {
            match (corner(a), corner(b), corner(c)) {
                (Some(a), Some(b), Some(c)) => triangle_contains(local, a, b, c),
                _ => false,
            }
        })
    };
    hits(&mesh.fill_vertices, &mesh.fill_indices)
        || mesh
            .edge_batches
            .iter()
            .any(|batch| hits(&batch.vertices, &batch.indices))
}

/// Whether `point` lies in triangle `a b c` of either winding, edges
/// included.
#[cfg(feature = "editor-package-acacia-terrain2d")]
fn triangle_contains(point: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let sides = [
        (b - a).perp_dot(point - a),
        (c - b).perp_dot(point - b),
        (a - c).perp_dot(point - c),
    ];
    sides.iter().all(|side| *side >= 0.0) || sides.iter().all(|side| *side <= 0.0)
}

/// Map a world-space point to the grid cell inside `bounds` that owns it, for
/// either tilemap projection. This is the single inverse of the render path's
/// cell-to-world placement, shared by every world-to-cell consumer.
#[cfg(feature = "editor-package-acacia-tilemap")]
pub(super) fn world_to_cell(
    world_pt: Vec2,
    origin: Vec2,
    bounds: acacia_tilemap::RectInt,
    tile_size_px: glam::UVec2,
    ppu: f32,
    projection: acacia_tilemap::Projection,
) -> Option<glam::IVec2> {
    if bounds.is_empty() || tile_size_px.x == 0 || tile_size_px.y == 0 {
        return None;
    }
    let tw = tile_size_px.x as f32 / ppu;
    let th = tile_size_px.y as f32 / ppu;
    if tw <= 0.0 || th <= 0.0 {
        return None;
    }
    let local = world_pt - origin;

    // Delegate to the shared projection inverse (`Projection::cell_from_local`)
    // so the editor picker uses the exact cell-to-world math the tilemap
    // renderer and collider placement use.
    let cell = projection.cell_from_local(local, Vec2::new(tw, th));
    bounds.contains(cell).then_some(cell)
}

/// Test whether world-space point `world_pt` lands on an occupied tile of a
/// tilemap layer. The clicked cell is resolved by [`world_to_cell`] and the
/// test reports a hit only when that cell is in bounds and occupied.
#[cfg(feature = "editor-package-acacia-tilemap")]
pub(super) fn tilemap_world_hit(
    world_pt: Vec2,
    origin: Vec2,
    tilemap: &acacia_tilemap::Tilemap2D,
    tile_size_px: glam::UVec2,
    ppu: f32,
) -> bool {
    match world_to_cell(
        world_pt,
        origin,
        tilemap.cell_bounds(),
        tile_size_px,
        ppu,
        tilemap.projection(),
    ) {
        Some(cell) => !tilemap.get_tile(cell).is_empty(),
        None => false,
    }
}
