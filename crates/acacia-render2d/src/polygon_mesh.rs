//! Polygon [`SpriteMesh`] validation, unit-quad-compatible vertex conversion,
//! and per-`AssetId` GPU vertex/index buffer caching.

use std::collections::{HashMap, HashSet};

use acacia_core::{AssetId, Rect, Resource};
use acacia_ecs::World;
use acacia_gpu::{GpuDevice, GpuDeviceId, GpuError};
use acacia_loader::{AssetEvent, AssetServer};
use acacia_rhi::BufferUsages;
use bytemuck::cast_slice;
use glam::Vec2;

use crate::gpu_table::SpriteGpuTable;
use crate::pipeline::SpriteQuadVertex;
use crate::render_feature::resolve_sprite_asset;
use crate::sprite_asset::{Sprite, SpriteMesh};

/// Validate that `sprite` holds a renderable polygon [`SpriteMesh`]: positive
/// finite sprite rect, matching non-empty `vertices`/`uvs`, non-empty
/// triangle-list `indices` within bounds, and finite coordinates.
pub(crate) fn valid_sprite_mesh(sprite: &Sprite) -> Option<&SpriteMesh> {
    if !sprite.rect.width().is_finite()
        || !sprite.rect.height().is_finite()
        || sprite.rect.width() <= 0.0
        || sprite.rect.height() <= 0.0
    {
        return None;
    }
    let mesh = sprite.mesh.as_ref()?;
    if mesh.vertices.is_empty()
        || mesh.vertices.len() != mesh.uvs.len()
        || mesh.indices.is_empty()
        || !mesh.indices.len().is_multiple_of(3)
    {
        return None;
    }
    let vertex_count = mesh.vertices.len();
    if mesh.vertices.iter().any(|v| !v.is_finite())
        || mesh.uvs.iter().any(|uv| !uv.is_finite())
        || mesh.indices.iter().any(|&idx| usize::from(idx) >= vertex_count)
    {
        return None;
    }
    Some(mesh)
}

/// Convert pixel-space `SpriteMesh` vertices (`[rect.min .. rect.max]`, +Y down)
/// and top-to-bottom UVs into [`SpriteQuadVertex`] records matching the unit
/// quad convention (`corner.y = 0` at world bottom, `corner.y = 1` at world top,
/// `uv.y = 1` mapped to `region_min.y` at image top by `sprite_flip_uv`).
pub(crate) fn build_polygon_vertices(rect: Rect, mesh: &SpriteMesh) -> Vec<SpriteQuadVertex> {
    let min = rect.min();
    let inv_w = 1.0 / rect.width();
    let inv_h = 1.0 / rect.height();
    mesh.vertices
        .iter()
        .zip(mesh.uvs.iter())
        .map(|(&v, &uv)| SpriteQuadVertex {
            corner: [(v.x - min.x) * inv_w, 1.0 - (v.y - min.y) * inv_h],
            uv: [uv.x, 1.0 - uv.y],
        })
        .collect()
}

/// Adjust scale and normalized pivot for a polygon mesh so `flip_x` / `flip_y`
/// mirror the polygon's geometric silhouette AND UVs together around the
/// sprite's box while keeping the world anchor fixed at `pivot`.
///
/// The instance's `flags_atlas` flip bits stay clear because the negative scale
/// already mirrors both geometry and the texture axes.
#[inline]
pub(crate) fn polygon_flip_transform(scale: Vec2, pivot: Vec2, flip_x: bool, flip_y: bool) -> (Vec2, Vec2) {
    let sx = if flip_x { -scale.x } else { scale.x };
    let sy = if flip_y { -scale.y } else { scale.y };
    let px = if flip_x { 1.0 - pivot.x } else { pivot.x };
    let py = if flip_y { 1.0 - pivot.y } else { pivot.y };
    (Vec2::new(sx, sy), Vec2::new(px, py))
}

/// Cached GPU vertex and index buffers for one polygon [`Sprite`] asset.
#[derive(Clone)]
pub(crate) struct CachedPolygonMesh {
    pub vertex_buffer: acacia_gpu::api::Buffer,
    pub index_buffer: acacia_gpu::api::Buffer,
    pub index_count: u32,
}

/// Persistent GPU cache of polygon sprite meshes keyed by `AssetId(Sprite)`.
///
/// Built during `PreRender` (`prepare_sprite_frame`), invalidated on
/// [`AssetEvent`] reload/unload/remove, and swept of entries no longer
/// referenced by any live polygon sprite so steady-state frames perform zero
/// mesh allocations or uploads.
#[derive(Default)]
pub(crate) struct SpritePolygonMeshCache {
    device: Option<GpuDeviceId>,
    meshes: HashMap<AssetId, CachedPolygonMesh>,
    #[cfg(test)]
    upload_count: usize,
}

impl Resource for SpritePolygonMeshCache {}

impl SpritePolygonMeshCache {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn get(&self, sprite_id: AssetId) -> Option<&CachedPolygonMesh> {
        self.meshes.get(&sprite_id)
    }

    #[cfg(all(test, feature = "shader-authoring"))]
    pub(crate) fn upload_count(&self) -> usize {
        self.upload_count
    }

    #[cfg(all(test, feature = "shader-authoring"))]
    pub(crate) fn len(&self) -> usize {
        self.meshes.len()
    }

    /// Synchronize cached GPU mesh buffers with `table` and `AssetEvent`s.
    pub(crate) fn sync_gpu(&mut self, gpu: &GpuDevice, world: &World, table: &SpriteGpuTable) -> Result<(), GpuError> {
        if self.device != Some(gpu.id()) {
            self.meshes.clear();
            self.device = Some(gpu.id());
        }
        if let Some(events) = world.read_events::<AssetEvent>() {
            for event in events.iter() {
                if let AssetEvent::Reloaded { id } | AssetEvent::Unloaded { id } | AssetEvent::Removed { id } = event {
                    self.meshes.remove(id);
                }
            }
        }
        let has_mask_polys = crate::sprite_mask::world_has_sprite_masks(world);
        if !table.has_polygon_records() && !has_mask_polys {
            self.meshes.clear();
            return Ok(());
        }

        let mut live_handles = table.collect_polygon_sprite_handles();
        if has_mask_polys {
            crate::sprite_mask::collect_mask_polygon_handles(world, &mut live_handles);
        }
        if live_handles.is_empty() {
            self.meshes.clear();
            return Ok(());
        }
        let live_ids: HashSet<AssetId> = live_handles.keys().copied().collect();
        self.meshes.retain(|id, _| live_ids.contains(id));

        let asset_server = world.get_resource::<AssetServer>();
        for (sprite_id, handle) in live_handles {
            if self.meshes.contains_key(&sprite_id) {
                continue;
            }
            let Some(sprite) = resolve_sprite_asset(&handle, asset_server.as_deref()) else {
                continue;
            };
            let Some(mesh) = valid_sprite_mesh(&sprite) else {
                continue;
            };
            let vertices = build_polygon_vertices(sprite.rect, mesh);
            let vertex_buffer = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                label: Some("acacia.render2d.polygon_sprite_vb"),
                contents: cast_slice(&vertices),
                usage: BufferUsages::VERTEX,
            })?;
            // Pad odd `u16` index counts to an even number so the upload size
            // satisfies the 4-byte `COPY_BUFFER_ALIGNMENT` requirement.
            let padded_indices;
            let index_slice: &[u16] = if mesh.indices.len().is_multiple_of(2) {
                &mesh.indices
            } else {
                padded_indices = [mesh.indices.as_slice(), &[0u16]].concat();
                &padded_indices
            };
            let index_buffer = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                label: Some("acacia.render2d.polygon_sprite_ib"),
                contents: cast_slice(index_slice),
                usage: BufferUsages::INDEX,
            })?;
            self.meshes.insert(
                sprite_id,
                CachedPolygonMesh {
                    vertex_buffer,
                    index_buffer,
                    index_count: mesh.indices.len() as u32,
                },
            );
            #[cfg(test)]
            {
                self.upload_count += 1;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/polygon_mesh/mod.rs"]
mod tests;
