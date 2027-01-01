//! Stored and resolved static 2D skeletal attachment definitions built on
//! [`acacia_core::SkinInfluences`] and [`acacia_core::Color`].

use acacia_core::{AssetId, Color, SkinInfluences, Vector2};
use acacia_loader::Handle;
use acacia_render2d::sprite_asset::Sprite;
use serde::{Deserialize, Serialize};

use super::types::{
    MAX_ATTACHMENT_INDICES_2D, MAX_ATTACHMENT_VERTICES_2D, MAX_BONE_INFLUENCES_PER_VERTEX_2D, MAX_CLIPPING_VERTICES_2D,
    MAX_SEQUENCE_FRAMES_2D, SkeletonValidationError, is_valid_unit_color,
};

/// Canonical `(slot, entry_name)` address inside a [`super::Skin2D`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkinEntryKey {
    pub slot: u16,
    pub name: String,
}

/// Deformable 2D vertex geometry: either unweighted in the slot bone's local
/// space, or multi-bone weighted through [`acacia_core::SkinInfluences`] paired
/// 1-to-1 with each influence's bone-local bind position.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VertexVertices2D {
    Local(Vec<Vector2>),
    Weighted {
        influences: SkinInfluences,
        bind_positions: Vec<Vector2>,
    },
}

impl VertexVertices2D {
    pub fn vertex_count(&self) -> usize {
        match self {
            Self::Local(points) => points.len(),
            Self::Weighted { influences, .. } => influences.vertex_count(),
        }
    }

    pub fn bind_entry_count(&self) -> usize {
        match self {
            Self::Local(points) => points.len(),
            Self::Weighted { bind_positions, .. } => bind_positions.len(),
        }
    }

    pub fn validate(&self, bone_count: u16) -> Result<usize, &'static str> {
        match self {
            Self::Local(points) => {
                if points.is_empty() || points.len() > MAX_ATTACHMENT_VERTICES_2D {
                    return Err("vertex count is empty or exceeds MAX_ATTACHMENT_VERTICES_2D");
                }
                if points.iter().any(|p| !p.is_finite()) {
                    return Err("local vertex coordinates must be finite");
                }
                Ok(points.len())
            }
            Self::Weighted {
                influences,
                bind_positions,
            } => {
                let count = influences.vertex_count();
                if count == 0 || count > MAX_ATTACHMENT_VERTICES_2D {
                    return Err("weighted vertex count is zero or exceeds MAX_ATTACHMENT_VERTICES_2D");
                }
                if usize::from(influences.max_per_vertex()) > MAX_BONE_INFLUENCES_PER_VERTEX_2D {
                    return Err("vertex exceeds MAX_BONE_INFLUENCES_PER_VERTEX_2D");
                }
                let mut total_influences = 0usize;
                for v in 0..count {
                    let slice = influences.vertex(v).ok_or("missing vertex slice in SkinInfluences")?;
                    if slice.is_empty() {
                        return Err("each weighted vertex must have at least one bone influence");
                    }
                    if slice.iter().any(|inf| inf.joint >= bone_count) {
                        return Err("weighted influence references out-of-range bone");
                    }
                    total_influences += slice.len();
                }
                if bind_positions.len() != total_influences {
                    return Err("weighted bind_positions length must match total SkinInfluences entries");
                }
                if bind_positions.iter().any(|p| !p.is_finite()) {
                    return Err("weighted bind_positions must be finite");
                }
                Ok(count)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegionAttachment2D {
    pub sprite: AssetId,
    pub offset: Vector2,
    pub rotation: f32,
    pub scale: Vector2,
    pub size: Vector2,
    pub color: Color,
    pub sequence_frames: Vec<AssetId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeshAttachment2D {
    pub sprite: AssetId,
    pub uvs: Vec<Vector2>,
    pub vertices: VertexVertices2D,
    pub indices: Vec<u16>,
    pub hull_vertex_count: u16,
    pub color: Color,
    pub parent_mesh: Option<SkinEntryKey>,
    pub deform_inherit: bool,
    pub sequence_frames: Vec<AssetId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClippingAttachment2D {
    pub end_slot: Option<u16>,
    pub vertices: VertexVertices2D,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoundingBoxAttachment2D {
    pub vertices: VertexVertices2D,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathAttachment2D {
    pub vertices: VertexVertices2D,
    pub lengths: Vec<f32>,
    pub closed: bool,
    pub constant_speed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointAttachment2D {
    pub position: Vector2,
    pub rotation: f32,
}

/// Stored on-disk union of static 2D skeletal attachment definitions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Attachment2D {
    Region(RegionAttachment2D),
    Mesh(MeshAttachment2D),
    Clipping(ClippingAttachment2D),
    BoundingBox(BoundingBoxAttachment2D),
    Path(PathAttachment2D),
    Point(PointAttachment2D),
}

/// Runtime attachment with sprite references bound to [`Handle<Sprite>`].
#[derive(Debug, Clone)]
pub enum ResolvedAttachment2D {
    Region {
        sprite: Handle<Sprite>,
        offset: Vector2,
        rotation: f32,
        scale: Vector2,
        size: Vector2,
        color: Color,
        sequence_frames: Vec<Handle<Sprite>>,
    },
    Mesh {
        sprite: Handle<Sprite>,
        uvs: Vec<Vector2>,
        vertices: VertexVertices2D,
        indices: Vec<u16>,
        hull_vertex_count: u16,
        color: Color,
        parent_mesh: Option<SkinEntryKey>,
        deform_inherit: bool,
        sequence_frames: Vec<Handle<Sprite>>,
    },
    Clipping(ClippingAttachment2D),
    BoundingBox(BoundingBoxAttachment2D),
    Path(PathAttachment2D),
    Point(PointAttachment2D),
}

impl Attachment2D {
    pub(crate) fn validate_and_resolve(
        &self,
        slot: u16,
        name: &str,
        bone_count: u16,
        slot_count: u16,
        mut register_sprite: impl FnMut(AssetId) -> Handle<Sprite>,
    ) -> Result<ResolvedAttachment2D, SkeletonValidationError> {
        let bad = |reason: &'static str| SkeletonValidationError::InvalidAttachmentGeometry {
            slot,
            name: name.to_owned(),
            reason,
        };
        match self {
            Self::Region(region) => {
                if region.sequence_frames.len() > MAX_SEQUENCE_FRAMES_2D {
                    return Err(bad("region sequence_frames exceeds MAX_SEQUENCE_FRAMES_2D"));
                }
                if region.sprite == AssetId::NIL || region.sequence_frames.contains(&AssetId::NIL) {
                    return Err(bad("region or sequence sprite AssetId must not be nil"));
                }
                if !region.offset.is_finite()
                    || !region.rotation.is_finite()
                    || !region.scale.is_finite()
                    || !region.size.is_finite()
                    || region.size.x < 0.0
                    || region.size.y < 0.0
                {
                    return Err(bad("region transform and non-negative size must be finite"));
                }
                if !is_valid_unit_color(region.color) {
                    return Err(bad("region color channels must be finite in 0..=1"));
                }
                let sprite = register_sprite(region.sprite);
                let sequence_frames = region
                    .sequence_frames
                    .iter()
                    .copied()
                    .map(&mut register_sprite)
                    .collect();
                Ok(ResolvedAttachment2D::Region {
                    sprite,
                    offset: region.offset,
                    rotation: region.rotation,
                    scale: region.scale,
                    size: region.size,
                    color: region.color,
                    sequence_frames,
                })
            }
            Self::Mesh(mesh) => {
                if mesh.sequence_frames.len() > MAX_SEQUENCE_FRAMES_2D {
                    return Err(bad("mesh sequence_frames exceeds MAX_SEQUENCE_FRAMES_2D"));
                }
                if mesh.sprite == AssetId::NIL || mesh.sequence_frames.contains(&AssetId::NIL) {
                    return Err(bad("mesh or sequence sprite AssetId must not be nil"));
                }
                let vcount = mesh.vertices.validate(bone_count).map_err(bad)?;
                if vcount < 3 {
                    return Err(bad("mesh must contain at least 3 vertices"));
                }
                if mesh.uvs.len() != vcount || mesh.uvs.iter().any(|uv| !uv.is_finite()) {
                    return Err(bad("mesh UVs must be finite and match vertex count"));
                }
                if mesh.indices.is_empty()
                    || mesh.indices.len() > MAX_ATTACHMENT_INDICES_2D
                    || !mesh.indices.len().is_multiple_of(3)
                {
                    return Err(bad("mesh indices must be a non-empty multiple of 3 within cap"));
                }
                if mesh.indices.iter().any(|&idx| usize::from(idx) >= vcount) {
                    return Err(bad("mesh triangle index exceeds vertex count"));
                }
                if usize::from(mesh.hull_vertex_count) > vcount {
                    return Err(bad("mesh hull_vertex_count exceeds vertex count"));
                }
                if !is_valid_unit_color(mesh.color) {
                    return Err(bad("mesh color channels must be finite in 0..=1"));
                }
                if let Some(parent) = &mesh.parent_mesh
                    && (parent.slot >= slot_count || parent.name.is_empty())
                {
                    return Err(bad("mesh parent_mesh references invalid slot or empty key"));
                }
                let sprite = register_sprite(mesh.sprite);
                let sequence_frames = mesh.sequence_frames.iter().copied().map(&mut register_sprite).collect();
                Ok(ResolvedAttachment2D::Mesh {
                    sprite,
                    uvs: mesh.uvs.clone(),
                    vertices: mesh.vertices.clone(),
                    indices: mesh.indices.clone(),
                    hull_vertex_count: mesh.hull_vertex_count,
                    color: mesh.color,
                    parent_mesh: mesh.parent_mesh.clone(),
                    deform_inherit: mesh.deform_inherit,
                    sequence_frames,
                })
            }
            Self::Clipping(clip) => {
                let vcount = clip.vertices.validate(bone_count).map_err(bad)?;
                if vcount < 3 {
                    return Err(bad("clipping polygon must have at least 3 vertices"));
                }
                if vcount > MAX_CLIPPING_VERTICES_2D {
                    return Err(bad("clipping polygon exceeds MAX_CLIPPING_VERTICES_2D"));
                }
                if let Some(end_slot) = clip.end_slot
                    && end_slot >= slot_count
                {
                    return Err(bad("clipping end_slot exceeds skeleton slot count"));
                }
                Ok(ResolvedAttachment2D::Clipping(clip.clone()))
            }
            Self::BoundingBox(bbox) => {
                let vcount = bbox.vertices.validate(bone_count).map_err(bad)?;
                if vcount < 3 {
                    return Err(bad("bounding box polygon must have at least 3 vertices"));
                }
                Ok(ResolvedAttachment2D::BoundingBox(bbox.clone()))
            }
            Self::Path(path) => {
                let vcount = path.vertices.validate(bone_count).map_err(bad)?;
                if vcount < 6 || !vcount.is_multiple_of(3) {
                    return Err(bad(
                        "path attachment must hold at least 2 knots (6 control vertices, multiple of 3)",
                    ));
                }
                let knot_count = vcount / 3;
                let segment_count = if path.closed { knot_count } else { knot_count - 1 };
                if path.lengths.len() != segment_count || path.lengths.iter().any(|&len| !len.is_finite() || len < 0.0)
                {
                    return Err(bad("path segment lengths must match segment count and be finite >= 0"));
                }
                Ok(ResolvedAttachment2D::Path(path.clone()))
            }
            Self::Point(point) => {
                if !point.position.is_finite() || !point.rotation.is_finite() {
                    return Err(bad("point attachment position and rotation must be finite"));
                }
                Ok(ResolvedAttachment2D::Point(*point))
            }
        }
    }
}
