use acacia_mesh::Mesh;
use glam::{Affine3A, Vec2, Vec3};

#[derive(Debug, Clone, Copy)]
pub(super) struct SurfaceTexel {
    pub position: Vec3,
    pub normal: Vec3,
    /// World displacement for one lightmap texel along U and V.
    pub world_step: [Vec3; 2],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightmapDensity {
    pub resolution: u32,
    pub requested_texels_per_unit: f32,
    pub actual_texels_per_unit: f32,
    pub capped: bool,
}

pub(super) fn resolution(
    mesh: &Mesh,
    transform: Affine3A,
    density: f32,
    limit: u32,
) -> Result<u32, &'static str> {
    lightmap_density(mesh, transform, density, limit).map(|report| report.resolution)
}

/// The same world/UV-area calculation used by the baker and editor inspection.
pub fn lightmap_density(
    mesh: &Mesh,
    transform: Affine3A,
    density: f32,
    limit: u32,
) -> Result<LightmapDensity, &'static str> {
    if !density.is_finite()
        || density <= 0.0
        || limit == 0
        || limit > acacia_light3d::MAX_LIGHTMAP_SIZE
    {
        return Err("lightmap density and size limit must be positive and supported");
    }
    let uvs = mesh
        .lightmap_uvs()
        .ok_or("requires a complete lightmap UV set")?;
    if uvs
        .iter()
        .flatten()
        .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
    {
        return Err("lightmap UVs must be finite and within [0, 1]");
    }
    let indices = indices(mesh);
    let mut world_area = 0.0;
    let mut uv_area = 0.0;
    for triangle in indices.as_chunks::<3>().0 {
        let [a, b, c] = *triangle;
        let at = |i: u32| transform.transform_point3(Vec3::from_array(mesh.positions[i as usize]));
        let uv = |i: u32| Vec2::from_array(uvs[i as usize]);
        let area = (at(b) - at(a)).cross(at(c) - at(a)).length();
        if area < 1e-12 {
            continue;
        }
        let parameter_area = (uv(b) - uv(a)).perp_dot(uv(c) - uv(a)).abs();
        if parameter_area < 1e-12 {
            return Err("lightmap UV triangles must have nonzero area");
        }
        world_area += area;
        uv_area += parameter_area;
    }
    if !world_area.is_finite() || world_area <= 0.0 || uv_area <= 0.0 {
        return Err("lightmap mesh must have a finite nonzero area");
    }
    let world_per_uv = (world_area / uv_area).sqrt();
    let requested_side = (world_per_uv * density).ceil();
    let resolution = requested_side.clamp(1.0, limit as f32) as u32;
    Ok(LightmapDensity {
        resolution,
        requested_texels_per_unit: density,
        actual_texels_per_unit: resolution as f32 / world_per_uv,
        capped: requested_side > limit as f32,
    })
}

pub(super) fn rasterize(
    mesh: &Mesh,
    transform: Affine3A,
    side: u32,
) -> Result<Vec<Option<SurfaceTexel>>, &'static str> {
    let uvs = mesh
        .lightmap_uvs()
        .ok_or("requires a complete lightmap UV set")?;
    let mut texels: Vec<Option<SurfaceTexel>> = vec![None; (side * side) as usize];
    let normal_transform = transform.matrix3.inverse().transpose();
    if !normal_transform.is_finite() {
        return Err("lightmap renderer transform must be invertible");
    }
    for triangle in indices(mesh).as_chunks::<3>().0 {
        let ids = [
            triangle[0] as usize,
            triangle[1] as usize,
            triangle[2] as usize,
        ];
        let positions =
            ids.map(|id| transform.transform_point3(Vec3::from_array(mesh.positions[id])));
        let uv = ids.map(|id| Vec2::from_array(uvs[id]));
        let Some(face) = (positions[1] - positions[0])
            .cross(positions[2] - positions[0])
            .try_normalize()
        else {
            continue;
        };
        let normals = ids.map(|id| {
            mesh.normals
                .get(id)
                .and_then(|n| (normal_transform * Vec3::from_array(*n)).try_normalize())
                .unwrap_or(face)
        });
        let edge1 = uv[1] - uv[0];
        let edge2 = uv[2] - uv[0];
        let denominator = edge1.perp_dot(edge2);
        if denominator.abs() < 1e-12 {
            continue;
        }
        let world_edge1 = positions[1] - positions[0];
        let world_edge2 = positions[2] - positions[0];
        let world_step = [
            (world_edge1 * edge2.y - world_edge2 * edge1.y) / denominator / side as f32,
            (world_edge2 * edge1.x - world_edge1 * edge2.x) / denominator / side as f32,
        ];
        if world_step.iter().any(|step| !step.is_finite()) {
            return Err("lightmap UV footprint must be finite");
        }
        let min = (uv[0].min(uv[1]).min(uv[2]) * side as f32)
            .floor()
            .max(Vec2::ZERO);
        let max = (uv[0].max(uv[1]).max(uv[2]) * side as f32)
            .ceil()
            .min(Vec2::splat(side as f32));
        for y in min.y as u32..max.y as u32 {
            for x in min.x as u32..max.x as u32 {
                let offset =
                    (Vec2::new(x as f32, y as f32) + Vec2::splat(0.5)) / side as f32 - uv[0];
                let b = offset.perp_dot(edge2) / denominator;
                let c = edge1.perp_dot(offset) / denominator;
                let a = 1.0 - b - c;
                if a.min(b).min(c) < -1e-5 {
                    continue;
                }
                let position = positions[0] * a + positions[1] * b + positions[2] * c;
                let normal = (normals[0] * a + normals[1] * b + normals[2] * c)
                    .try_normalize()
                    .unwrap_or(face);
                let texel = &mut texels[(y * side + x) as usize];
                if texel.is_some_and(|old| {
                    old.position.distance(position) > 1e-3 || old.normal.dot(normal) < 0.99
                }) {
                    return Err("lightmap UV charts overlap");
                }
                *texel = Some(SurfaceTexel {
                    position,
                    normal,
                    world_step,
                });
            }
        }
    }
    if texels.iter().all(Option::is_none) {
        return Err("lightmap resolution covers no surface texels");
    }
    Ok(texels)
}

fn indices(mesh: &Mesh) -> Vec<u32> {
    if mesh.indices.is_empty() {
        (0..mesh.positions.len() as u32).collect()
    } else {
        mesh.indices.clone()
    }
}
