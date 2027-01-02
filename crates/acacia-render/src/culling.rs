//! Script-facing scene culling parameters and visible entity results.

use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Matrix4x4};
use std::collections::HashSet;

use acacia_app::RenderLayerMask;
use acacia_ecs::World;

use crate::camera_source::CameraSourceKind;

/// Domain-specific culling callback registered on [`crate::CameraRenderers`]
/// for a [`CameraSourceKind`].
pub type KindCuller = fn(&World, &CullingParams) -> Vec<Entity>;

/// Input parameters for scene frustum and layer-mask culling through
/// [`crate::AcaciaRenderPipelineFrame::cull`].
#[derive(Debug, Clone, PartialEq)]
pub struct CullingParams {
    view_matrix: Matrix4x4,
    projection_matrix: Matrix4x4,
    culling_mask: RenderLayerMask,
    kind: Option<CameraSourceKind>,
    camera_entity: Option<Entity>,
}

impl CullingParams {
    /// Construct culling parameters for `view_matrix` and `projection_matrix`
    /// with all render layers enabled ([`RenderLayerMask::ALL`]) and all registered camera
    /// kinds included.
    pub const fn new(view_matrix: Matrix4x4, projection_matrix: Matrix4x4) -> Self {
        Self {
            view_matrix,
            projection_matrix,
            culling_mask: RenderLayerMask::ALL,
            kind: None,
            camera_entity: None,
        }
    }

    /// Restrict culling to entities whose [`acacia_ecs::RenderLayers`] intersect `culling_mask`.
    #[must_use]
    pub const fn with_culling_mask(mut self, culling_mask: RenderLayerMask) -> Self {
        self.culling_mask = culling_mask;
        self
    }

    /// Restrict culling to a single camera domain (`Camera3D` or `Camera2D`).
    #[must_use]
    pub const fn with_kind(mut self, kind: CameraSourceKind) -> Self {
        self.kind = Some(kind);
        self
    }

    /// Associate a camera entity with this culling request.
    #[must_use]
    pub const fn with_camera_entity(mut self, camera_entity: Entity) -> Self {
        self.camera_entity = Some(camera_entity);
        self
    }

    /// World-to-view transform matrix used to extract the frustum.
    pub const fn view_matrix(&self) -> Matrix4x4 {
        self.view_matrix
    }

    /// View-to-clip projection matrix used to extract the frustum.
    pub const fn projection_matrix(&self) -> Matrix4x4 {
        self.projection_matrix
    }

    /// Render layer bitmask tested against each entity's `RenderLayers`.
    pub const fn culling_mask(&self) -> RenderLayerMask {
        self.culling_mask
    }

    /// Optional camera kind restriction (`None` runs every registered culler).
    pub const fn kind(&self) -> Option<CameraSourceKind> {
        self.kind
    }

    /// Optional camera entity associated with this culling request.
    pub const fn camera_entity(&self) -> Option<Entity> {
        self.camera_entity
    }
}

/// Visible entity set produced by [`crate::AcaciaRenderPipelineFrame::cull`].
///
/// Can be inspected directly in script code or attached to a
/// [`crate::RendererListDesc`] via [`crate::RendererListDesc::with_culling_results`].
#[derive(Debug, Clone)]
pub struct CullingResults {
    visible_entities: Vec<Entity>,
    visible_set: HashSet<Entity>,
    visible_indices: HashSet<u32>,
    culling_mask: RenderLayerMask,
    view_matrix: Matrix4x4,
    projection_matrix: Matrix4x4,
}

impl PartialEq for CullingResults {
    fn eq(&self, other: &Self) -> bool {
        self.visible_entities == other.visible_entities
            && self.culling_mask == other.culling_mask
            && self.view_matrix == other.view_matrix
            && self.projection_matrix == other.projection_matrix
    }
}

impl CullingResults {
    /// Whether `entity` survived culling.
    pub fn is_visible(&self, entity: Entity) -> bool {
        self.visible_set.contains(&entity)
    }

    /// Number of visible entities in this result set.
    pub fn visible_count(&self) -> usize {
        self.visible_entities.len()
    }

    /// Visible entities in deterministic `(index, generation)` order.
    pub fn visible_entities(&self) -> &[Entity] {
        &self.visible_entities
    }

    /// Layer mask used when these results were produced.
    pub const fn culling_mask(&self) -> RenderLayerMask {
        self.culling_mask
    }

    /// View matrix used when these results were produced.
    pub const fn view_matrix(&self) -> Matrix4x4 {
        self.view_matrix
    }

    /// Projection matrix used when these results were produced.
    pub const fn projection_matrix(&self) -> Matrix4x4 {
        self.projection_matrix
    }
}

/// Build deduplicated, deterministically ordered [`CullingResults`] from
/// `entities` and `params`.
pub fn culling_results_from_visible(entities: Vec<Entity>, params: &CullingParams) -> CullingResults {
    culling_results_from_raw(
        entities,
        params.culling_mask,
        params.view_matrix,
        params.projection_matrix,
    )
}

/// Build deduplicated, deterministically ordered [`CullingResults`] from raw
/// fields (used by engine cullers and FFI marshaling).
pub fn culling_results_from_raw(
    mut entities: Vec<Entity>,
    culling_mask: RenderLayerMask,
    view_matrix: Matrix4x4,
    projection_matrix: Matrix4x4,
) -> CullingResults {
    entities.sort_unstable_by_key(|entity| (entity.index(), entity.generation()));
    entities.dedup();
    let mut visible_set = HashSet::with_capacity(entities.len());
    let mut visible_indices = HashSet::with_capacity(entities.len());
    for &entity in &entities {
        visible_set.insert(entity);
        visible_indices.insert(entity.index());
    }
    CullingResults {
        visible_entities: entities,
        visible_set,
        visible_indices,
        culling_mask,
        view_matrix,
        projection_matrix,
    }
}

/// Fast entity-index visibility lookup for draw-list filtering in render graph
/// executors.
pub fn culling_results_contains_index(results: &CullingResults, entity_index: u32) -> bool {
    results.visible_indices.contains(&entity_index)
}

#[cfg(test)]
#[path = "tests/culling/mod.rs"]
mod tests;
