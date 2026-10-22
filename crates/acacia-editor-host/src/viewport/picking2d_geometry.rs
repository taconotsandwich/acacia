use acacia_ecs::GlobalTransform2D;
use glam::Vec2;

/// Test whether `world_pt` lands inside a world-space UI canvas using the same
/// affine shape as the 2D guide path: local XY rectangle of `world_size`,
/// scaled and rotated by the node transform, centered at the node origin.
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn canvas2d_world_hit(
    world_pt: Vec2,
    transform: &GlobalTransform2D,
    world_size: [f32; 2],
) -> bool {
    let half = Vec2::new(world_size[0], world_size[1]) * 0.5;
    if half.x <= f32::EPSILON || half.y <= f32::EPSILON {
        return false;
    }
    if transform.scale.x.abs() <= f32::EPSILON || transform.scale.y.abs() <= f32::EPSILON {
        return false;
    }

    let rel = world_pt - transform.position;
    let cos_r = transform.rotation.cos();
    let sin_r = transform.rotation.sin();
    let local_scaled = Vec2::new(
        cos_r * rel.x + sin_r * rel.y,
        -sin_r * rel.x + cos_r * rel.y,
    );
    let local = local_scaled / transform.scale;
    (-half.x..=half.x).contains(&local.x) && (-half.y..=half.y).contains(&local.y)
}

/// Test whether world-space point `world_pt` lands inside a sprite quad placed
/// by the render path's affine `M = T(position) * R(rotation) * S(scale *
/// sprite_size_world)`, with the pivot subtracted in the unit-quad space
/// (`world = M * (corner - pivot)`, corners in `[0, 1]^2`).
///
/// Inverts the affine to recover the sprite-local `[0, 1]^2` coordinate of the
/// point and reports a hit when it falls in the unit square. Negative scale
/// (flips) is handled by the same inverse - the sign cancels in `det`.
/// Degenerate scale (`|det| < EPSILON`) is a miss.
pub(super) fn sprite_world_hit(
    world_pt: Vec2,
    position: Vec2,
    rotation: f32,
    scale: Vec2,
    sprite_size_world: Vec2,
    pivot: Vec2,
) -> bool {
    let cos_r = rotation.cos();
    let sin_r = rotation.sin();
    let sx = scale.x * sprite_size_world.x;
    let sy = scale.y * sprite_size_world.y;
    let det = sx * sy;
    if det.abs() < f32::EPSILON {
        return false;
    }
    let rel = world_pt - position;
    // Inverse of M's linear part applied to `rel`, plus the pivot, recovers the
    // unit-quad coordinate `q`. M = [[cos*sx, -sin*sy], [sin*sx, cos*sy]].
    let q_x = (cos_r * sy * rel.x + sin_r * sy * rel.y) / det + pivot.x;
    let q_y = (-sin_r * sx * rel.x + cos_r * sx * rel.y) / det + pivot.y;
    (0.0..=1.0).contains(&q_x) && (0.0..=1.0).contains(&q_y)
}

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

/// A sprite quad as the render path places it: `transform` scales
/// `size`, the quad's world size, and `pivot` is the point of the unit quad
/// at the transform's position.
#[derive(Clone, Copy, Debug)]
pub(super) struct SpriteQuad {
    pub(super) transform: GlobalTransform2D,
    pub(super) size: Vec2,
    pub(super) pivot: Vec2,
}

impl SpriteQuad {
    pub(super) fn contains(&self, world_pt: Vec2) -> bool {
        sprite_world_hit(
            world_pt,
            self.transform.position,
            self.transform.rotation,
            self.transform.scale,
            self.size,
            self.pivot,
        )
    }

    /// The quad's world corners, counter-clockwise from the unit quad's
    /// origin.
    pub(super) fn corners(&self) -> [Vec2; 4] {
        let rotation = Vec2::from_angle(self.transform.rotation);
        let scale = self.transform.scale * self.size;
        [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y]
            .map(|corner| self.transform.position + rotation.rotate((corner - self.pivot) * scale))
    }
}

/// Map a world-space point to the in-bounds grid cell that owns it, for either
/// tilemap projection. This is the single inverse of the render path's
/// cell-to-world placement, shared by every world-to-cell consumer.
#[cfg(feature = "editor-package-acacia-tilemap")]
pub(super) fn world_to_cell(
    world_pt: Vec2,
    origin: Vec2,
    size: glam::UVec2,
    tile_size_px: glam::UVec2,
    ppu: f32,
    projection: acacia_tilemap::Projection,
) -> Option<glam::UVec2> {
    if size.x == 0 || size.y == 0 || tile_size_px.x == 0 || tile_size_px.y == 0 {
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
    let (cx, cy) = (cell.x as i64, cell.y as i64);

    // Bounds-check in `i64`: a negative grid coordinate is rejected here and can
    // never wrap into a spurious in-range cell during the `u32` cast below.
    if cx < 0 || cy < 0 || cx >= size.x as i64 || cy >= size.y as i64 {
        return None;
    }
    Some(glam::UVec2::new(cx as u32, cy as u32))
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
        tilemap.size(),
        tile_size_px,
        ppu,
        tilemap.projection(),
    ) {
        Some(cell) => !tilemap.get_tile(cell.as_ivec2()).is_empty(),
        None => false,
    }
}
