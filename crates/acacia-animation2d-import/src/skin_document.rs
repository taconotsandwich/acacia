//! Shared authored `.acaciadata` document types, enum tables, reference
//! collectors, and validators for `Skeleton2D` and `Skin2D` importers.

use acacia_core::engine::ToScript;
use std::collections::BTreeSet;
use std::path::Path;

use acacia_animation2d::skeleton::{
    Attachment2D, BoneInheritMode, BonePose2D, BoundingBoxAttachment2D, ClippingAttachment2D,
    MAX_ATTACHMENT_INDICES_2D, MAX_ATTACHMENT_VERTICES_2D, MAX_BONE_INFLUENCES_PER_VERTEX_2D, MAX_CLIPPING_VERTICES_2D,
    MAX_SEQUENCE_FRAMES_2D, MAX_SKIN_ENTRIES_2D, MeshAttachment2D, PathAttachment2D, PointAttachment2D,
    RegionAttachment2D, SkinEntryKey, SlotBlendMode, StoredSkinEntry2D, VertexVertices2D,
};
use acacia_asset::{AssetRegistryError, ImportExecuteRequest};
use acacia_core::{AssetId, Color, NodePose2D, SkinInfluence, SkinInfluences};
use acacia_import_core::authored_enum::{Variant, deserialize};
use acacia_import_core::typed_data::{FieldReference, field_error, resolved_reference};
use glam::Vec2;
use serde::Deserialize;

#[derive(Debug, Default, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BonePoseDocument {
    #[serde(default)]
    pub position: [f32; 2],
    #[serde(default)]
    pub rotation: f32,
    #[serde(default = "default_scale_one")]
    pub scale: [f32; 2],
    #[serde(default)]
    pub shear: [f32; 2],
}

impl BonePoseDocument {
    pub(crate) const fn identity() -> Self {
        Self {
            position: [0.0, 0.0],
            rotation: 0.0,
            scale: [1.0, 1.0],
            shear: [0.0, 0.0],
        }
    }
}

fn default_scale_one() -> [f32; 2] {
    [1.0, 1.0]
}

fn default_white_color() -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SkinEntryKeyDocument {
    pub slot: u16,
    pub name: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VertexInfluenceDocument {
    pub bone: u16,
    pub position: [f32; 2],
    pub weight: f32,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum VertexVerticesDocument {
    Local {
        points: Vec<[f32; 2]>,
    },
    Weighted {
        vertices: Vec<Vec<VertexInfluenceDocument>>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum AttachmentDocument {
    Region {
        sprite: String,
        #[serde(default)]
        offset: [f32; 2],
        #[serde(default)]
        rotation: f32,
        #[serde(default = "default_scale_one")]
        scale: [f32; 2],
        size: [f32; 2],
        #[serde(default = "default_white_color")]
        color: [f32; 4],
        #[serde(default)]
        sequence_frames: Vec<String>,
    },
    Mesh {
        sprite: String,
        uvs: Vec<[f32; 2]>,
        vertices: VertexVerticesDocument,
        indices: Vec<u16>,
        #[serde(default)]
        hull_vertex_count: u16,
        #[serde(default = "default_white_color")]
        color: [f32; 4],
        #[serde(default)]
        parent_mesh: Option<SkinEntryKeyDocument>,
        #[serde(default)]
        deform_inherit: bool,
        #[serde(default)]
        sequence_frames: Vec<String>,
    },
    Clipping {
        #[serde(default)]
        end_slot: Option<u16>,
        vertices: VertexVerticesDocument,
    },
    BoundingBox {
        vertices: VertexVerticesDocument,
    },
    Path {
        vertices: VertexVerticesDocument,
        lengths: Vec<f32>,
        #[serde(default)]
        closed: bool,
        #[serde(default = "default_true")]
        constant_speed: bool,
    },
    Point {
        #[serde(default)]
        position: [f32; 2],
        #[serde(default)]
        rotation: f32,
    },
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SkinEntryDocument {
    pub slot: u16,
    pub name: String,
    pub attachment: AttachmentDocument,
}

pub(crate) fn bone_inherit_mode<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BoneInheritMode, D::Error> {
    use BoneInheritMode::{NoRotationOrReflection, NoScale, NoScaleOrReflection, Normal, OnlyTranslation};
    let variants: &[Variant<BoneInheritMode>] = &[
        ("Normal", Normal as i64, Normal),
        ("OnlyTranslation", OnlyTranslation as i64, OnlyTranslation),
        (
            "NoRotationOrReflection",
            NoRotationOrReflection as i64,
            NoRotationOrReflection,
        ),
        ("NoScale", NoScale as i64, NoScale),
        ("NoScaleOrReflection", NoScaleOrReflection as i64, NoScaleOrReflection),
    ];
    deserialize(deserializer, "BoneInheritMode", variants)
}

pub(crate) fn slot_blend_mode<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<SlotBlendMode, D::Error> {
    use SlotBlendMode::{Additive, Multiply, Normal, Screen};
    let variants: &[Variant<SlotBlendMode>] = &[
        ("Normal", Normal as i64, Normal),
        ("Additive", Additive as i64, Additive),
        ("Multiply", Multiply as i64, Multiply),
        ("Screen", Screen as i64, Screen),
    ];
    deserialize(deserializer, "SlotBlendMode", variants)
}

pub(crate) fn ensure_finite(value: f32, field: &str) -> Result<f32, AssetRegistryError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(field_error(field, "must be finite"))
    }
}

pub(crate) fn vec2_from_array(values: [f32; 2], field: &str) -> Result<Vec2, AssetRegistryError> {
    let x = ensure_finite(values[0], &format!("{field}[0]"))?;
    let y = ensure_finite(values[1], &format!("{field}[1]"))?;
    Ok(Vec2::new(x, y))
}

pub(crate) fn unit_color_from_array(values: [f32; 4], field: &str) -> Result<Color, AssetRegistryError> {
    for (idx, value) in values.iter().enumerate() {
        if !value.is_finite() || !(0.0..=1.0).contains(value) {
            return Err(field_error(
                format!("{field}[{idx}]"),
                "must be finite and within 0..=1",
            ));
        }
    }
    Ok(acacia_core::engine::color(values[0], values[1], values[2], values[3]))
}

pub(crate) fn parse_bone_pose(doc: BonePoseDocument, field: &str) -> Result<BonePose2D, AssetRegistryError> {
    let position = vec2_from_array(doc.position, &format!("{field}.position"))?;
    let rotation = ensure_finite(doc.rotation, &format!("{field}.rotation"))?;
    let scale = vec2_from_array(doc.scale, &format!("{field}.scale"))?;
    let shear = vec2_from_array(doc.shear, &format!("{field}.shear"))?;
    Ok(BonePose2D::new(
        NodePose2D::new(position.to_script(), rotation, scale.to_script()),
        shear.to_script(),
    ))
}

pub(crate) fn resolve_document_name(
    explicit: Option<String>,
    source_path: &str,
    fallback: &str,
) -> Result<String, AssetRegistryError> {
    match explicit {
        Some(name) if name.trim().is_empty() => Err(field_error("name", "must not be empty")),
        Some(name) => Ok(name),
        None => Ok(Path::new(source_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(fallback)
            .to_owned()),
    }
}

pub(crate) fn collect_skin_entry_references(
    entries: &[SkinEntryDocument],
    prefix: &str,
    out: &mut Vec<FieldReference>,
) {
    for (index, entry) in entries.iter().enumerate() {
        let base = format!("{prefix}[{index}].attachment");
        match &entry.attachment {
            AttachmentDocument::Region {
                sprite,
                sequence_frames,
                ..
            }
            | AttachmentDocument::Mesh {
                sprite,
                sequence_frames,
                ..
            } => {
                out.push(FieldReference::new(format!("{base}.sprite"), sprite.clone()));
                for (seq_idx, frame) in sequence_frames.iter().enumerate() {
                    out.push(FieldReference::new(
                        format!("{base}.sequence_frames[{seq_idx}]"),
                        frame.clone(),
                    ));
                }
            }
            AttachmentDocument::Clipping { .. }
            | AttachmentDocument::BoundingBox { .. }
            | AttachmentDocument::Path { .. }
            | AttachmentDocument::Point { .. } => {}
        }
    }
}

pub(crate) fn build_stored_skin_entries(
    ctx: &ImportExecuteRequest,
    entries: Vec<SkinEntryDocument>,
    prefix: &str,
    bone_count: u16,
    slot_count: u16,
) -> Result<Vec<StoredSkinEntry2D>, AssetRegistryError> {
    if entries.len() > MAX_SKIN_ENTRIES_2D {
        return Err(field_error(
            prefix,
            format!("count {} exceeds maximum {MAX_SKIN_ENTRIES_2D}", entries.len()),
        ));
    }
    let mut seen = BTreeSet::new();
    let mut stored = Vec::with_capacity(entries.len());
    for (index, entry) in entries.into_iter().enumerate() {
        let entry_field = format!("{prefix}[{index}]");
        if entry.slot >= slot_count {
            return Err(field_error(
                format!("{entry_field}.slot"),
                format!("slot {} is out of range (slot count {slot_count})", entry.slot),
            ));
        }
        if entry.name.is_empty() {
            return Err(field_error(format!("{entry_field}.name"), "must not be empty"));
        }
        if !seen.insert((entry.slot, entry.name.clone())) {
            return Err(field_error(
                format!("{entry_field}.name"),
                format!("duplicate attachment '{}' on slot {}", entry.name, entry.slot),
            ));
        }
        let attachment = build_attachment(
            ctx,
            entry.attachment,
            &format!("{entry_field}.attachment"),
            bone_count,
            slot_count,
        )?;
        stored.push(StoredSkinEntry2D {
            slot: entry.slot,
            name: entry.name,
            attachment,
        });
    }
    Ok(stored)
}

fn build_attachment(
    ctx: &ImportExecuteRequest,
    doc: AttachmentDocument,
    field: &str,
    bone_count: u16,
    slot_count: u16,
) -> Result<Attachment2D, AssetRegistryError> {
    match doc {
        AttachmentDocument::Region {
            sprite,
            offset,
            rotation,
            scale,
            size,
            color,
            sequence_frames,
        } => build_region_attachment(
            ctx,
            field,
            sprite,
            offset,
            rotation,
            scale,
            size,
            color,
            sequence_frames,
        ),
        AttachmentDocument::Mesh {
            sprite,
            uvs,
            vertices,
            indices,
            hull_vertex_count,
            color,
            parent_mesh,
            deform_inherit,
            sequence_frames,
        } => build_mesh_attachment(
            ctx,
            field,
            bone_count,
            slot_count,
            sprite,
            uvs,
            vertices,
            indices,
            hull_vertex_count,
            color,
            parent_mesh,
            deform_inherit,
            sequence_frames,
        ),
        AttachmentDocument::Clipping { end_slot, vertices } => {
            if let Some(end) = end_slot
                && end >= slot_count
            {
                return Err(field_error(
                    format!("{field}.end_slot"),
                    format!("end_slot {end} exceeds slot count {slot_count}"),
                ));
            }
            let vertices = build_vertices(vertices, &format!("{field}.vertices"), bone_count)?;
            let vcount = vertices.vertex_count();
            if !(3..=MAX_CLIPPING_VERTICES_2D).contains(&vcount) {
                return Err(field_error(
                    format!("{field}.vertices"),
                    format!("clipping polygon must have 3..={MAX_CLIPPING_VERTICES_2D} vertices"),
                ));
            }
            Ok(Attachment2D::Clipping(ClippingAttachment2D { end_slot, vertices }))
        }
        AttachmentDocument::BoundingBox { vertices } => {
            let vertices = build_vertices(vertices, &format!("{field}.vertices"), bone_count)?;
            if vertices.vertex_count() < 3 {
                return Err(field_error(
                    format!("{field}.vertices"),
                    "bounding box polygon must have at least 3 vertices",
                ));
            }
            Ok(Attachment2D::BoundingBox(BoundingBoxAttachment2D { vertices }))
        }
        AttachmentDocument::Path {
            vertices,
            lengths,
            closed,
            constant_speed,
        } => {
            let vertices = build_vertices(vertices, &format!("{field}.vertices"), bone_count)?;
            let vcount = vertices.vertex_count();
            if vcount < 6 || !vcount.is_multiple_of(3) {
                return Err(field_error(
                    format!("{field}.vertices"),
                    "path must hold at least 6 control vertices in multiples of 3",
                ));
            }
            let knots = vcount / 3;
            let segments = if closed { knots } else { knots - 1 };
            if lengths.len() != segments {
                return Err(field_error(
                    format!("{field}.lengths"),
                    format!("expected {segments} segment lengths, got {}", lengths.len()),
                ));
            }
            for (idx, len) in lengths.iter().enumerate() {
                if !len.is_finite() || *len < 0.0 {
                    return Err(field_error(
                        format!("{field}.lengths[{idx}]"),
                        "must be finite and >= 0",
                    ));
                }
            }
            Ok(Attachment2D::Path(PathAttachment2D {
                vertices,
                lengths,
                closed,
                constant_speed,
            }))
        }
        AttachmentDocument::Point { position, rotation } => Ok(Attachment2D::Point(PointAttachment2D {
            position: vec2_from_array(position, &format!("{field}.position"))?.to_script(),
            rotation: ensure_finite(rotation, &format!("{field}.rotation"))?,
        })),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_region_attachment(
    ctx: &ImportExecuteRequest,
    field: &str,
    sprite: String,
    offset: [f32; 2],
    rotation: f32,
    scale: [f32; 2],
    size: [f32; 2],
    color: [f32; 4],
    sequence_frames: Vec<String>,
) -> Result<Attachment2D, AssetRegistryError> {
    let sprite_id = resolve_non_nil_sprite(ctx, &format!("{field}.sprite"), &sprite)?;
    let sequence_ids = resolve_sequence_frames(ctx, field, &sequence_frames)?;
    let offset = vec2_from_array(offset, &format!("{field}.offset"))?;
    let rotation = ensure_finite(rotation, &format!("{field}.rotation"))?;
    let scale = vec2_from_array(scale, &format!("{field}.scale"))?;
    let size = vec2_from_array(size, &format!("{field}.size"))?;
    if size.x < 0.0 || size.y < 0.0 {
        return Err(field_error(format!("{field}.size"), "must be non-negative"));
    }
    let color = unit_color_from_array(color, &format!("{field}.color"))?;
    Ok(Attachment2D::Region(RegionAttachment2D {
        sprite: sprite_id,
        offset: offset.to_script(),
        rotation,
        scale: scale.to_script(),
        size: size.to_script(),
        color,
        sequence_frames: sequence_ids,
    }))
}

#[allow(clippy::too_many_arguments)]
fn build_mesh_attachment(
    ctx: &ImportExecuteRequest,
    field: &str,
    bone_count: u16,
    slot_count: u16,
    sprite: String,
    raw_uvs: Vec<[f32; 2]>,
    raw_vertices: VertexVerticesDocument,
    indices: Vec<u16>,
    hull_vertex_count: u16,
    color: [f32; 4],
    parent_mesh: Option<SkinEntryKeyDocument>,
    deform_inherit: bool,
    sequence_frames: Vec<String>,
) -> Result<Attachment2D, AssetRegistryError> {
    let sprite_id = resolve_non_nil_sprite(ctx, &format!("{field}.sprite"), &sprite)?;
    let sequence_ids = resolve_sequence_frames(ctx, field, &sequence_frames)?;
    let vertices = build_vertices(raw_vertices, &format!("{field}.vertices"), bone_count)?;
    let vcount = vertices.vertex_count();
    if vcount < 3 {
        return Err(field_error(
            format!("{field}.vertices"),
            "mesh must contain at least 3 vertices",
        ));
    }
    if raw_uvs.len() != vcount {
        return Err(field_error(
            format!("{field}.uvs"),
            format!("expected {vcount} UVs matching vertex count, got {}", raw_uvs.len()),
        ));
    }
    let mut uvs = Vec::with_capacity(vcount);
    for (idx, uv) in raw_uvs.into_iter().enumerate() {
        uvs.push(vec2_from_array(uv, &format!("{field}.uvs[{idx}]"))?);
    }
    if indices.is_empty() || indices.len() > MAX_ATTACHMENT_INDICES_2D || !indices.len().is_multiple_of(3) {
        return Err(field_error(
            format!("{field}.indices"),
            "must be a non-empty multiple of 3 within MAX_ATTACHMENT_INDICES_2D",
        ));
    }
    for (idx, &vertex_idx) in indices.iter().enumerate() {
        if usize::from(vertex_idx) >= vcount {
            return Err(field_error(
                format!("{field}.indices[{idx}]"),
                format!("vertex index {vertex_idx} exceeds vertex count {vcount}"),
            ));
        }
    }
    if usize::from(hull_vertex_count) > vcount {
        return Err(field_error(
            format!("{field}.hull_vertex_count"),
            format!("hull_vertex_count {hull_vertex_count} exceeds vertex count {vcount}"),
        ));
    }
    let color = unit_color_from_array(color, &format!("{field}.color"))?;
    let parent_mesh = match parent_mesh {
        Some(parent) => {
            if parent.slot >= slot_count {
                return Err(field_error(
                    format!("{field}.parent_mesh.slot"),
                    format!("slot {} exceeds slot count {slot_count}", parent.slot),
                ));
            }
            if parent.name.is_empty() {
                return Err(field_error(format!("{field}.parent_mesh.name"), "must not be empty"));
            }
            Some(SkinEntryKey {
                slot: parent.slot,
                name: parent.name,
            })
        }
        None => None,
    };
    Ok(Attachment2D::Mesh(MeshAttachment2D {
        sprite: sprite_id,
        uvs: uvs.to_script(),
        vertices,
        indices,
        hull_vertex_count,
        color,
        parent_mesh,
        deform_inherit,
        sequence_frames: sequence_ids,
    }))
}

fn resolve_non_nil_sprite(
    ctx: &ImportExecuteRequest,
    field: &str,
    reference: &str,
) -> Result<AssetId, AssetRegistryError> {
    let id = resolved_reference(ctx, field, reference)?;
    if id == AssetId::NIL {
        return Err(field_error(field, "sprite reference must not resolve to nil"));
    }
    Ok(id)
}

fn resolve_sequence_frames(
    ctx: &ImportExecuteRequest,
    field: &str,
    frames: &[String],
) -> Result<Vec<AssetId>, AssetRegistryError> {
    if frames.len() > MAX_SEQUENCE_FRAMES_2D {
        return Err(field_error(
            format!("{field}.sequence_frames"),
            format!("count {} exceeds maximum {MAX_SEQUENCE_FRAMES_2D}", frames.len()),
        ));
    }
    let mut out = Vec::with_capacity(frames.len());
    for (idx, frame) in frames.iter().enumerate() {
        out.push(resolve_non_nil_sprite(
            ctx,
            &format!("{field}.sequence_frames[{idx}]"),
            frame,
        )?);
    }
    Ok(out)
}

fn build_vertices(
    doc: VertexVerticesDocument,
    field: &str,
    bone_count: u16,
) -> Result<VertexVertices2D, AssetRegistryError> {
    match doc {
        VertexVerticesDocument::Local { points } => {
            if points.is_empty() || points.len() > MAX_ATTACHMENT_VERTICES_2D {
                return Err(field_error(
                    format!("{field}.points"),
                    format!("must contain 1..={MAX_ATTACHMENT_VERTICES_2D} points"),
                ));
            }
            let mut out = Vec::with_capacity(points.len());
            for (idx, point) in points.into_iter().enumerate() {
                out.push(vec2_from_array(point, &format!("{field}.points[{idx}]"))?);
            }
            Ok(VertexVertices2D::Local(out.to_script()))
        }
        VertexVerticesDocument::Weighted { vertices } => {
            if vertices.is_empty() || vertices.len() > MAX_ATTACHMENT_VERTICES_2D {
                return Err(field_error(
                    format!("{field}.vertices"),
                    format!("must contain 1..={MAX_ATTACHMENT_VERTICES_2D} vertices"),
                ));
            }
            let mut counts = Vec::with_capacity(vertices.len());
            let mut influences = Vec::new();
            let mut bind_positions = Vec::new();
            for (v_idx, list) in vertices.into_iter().enumerate() {
                let v_field = format!("{field}.vertices[{v_idx}]");
                if list.is_empty() || list.len() > MAX_BONE_INFLUENCES_PER_VERTEX_2D {
                    return Err(field_error(
                        &v_field,
                        format!("must contain 1..={MAX_BONE_INFLUENCES_PER_VERTEX_2D} influences"),
                    ));
                }
                let mut pairs = Vec::with_capacity(list.len());
                let mut weight_sum = 0.0_f32;
                for (i_idx, inf) in list.into_iter().enumerate() {
                    let i_field = format!("{v_field}[{i_idx}]");
                    if inf.bone >= bone_count {
                        return Err(field_error(
                            format!("{i_field}.bone"),
                            format!("bone {} exceeds bone count {bone_count}", inf.bone),
                        ));
                    }
                    let pos = vec2_from_array(inf.position, &format!("{i_field}.position"))?;
                    if !inf.weight.is_finite() || inf.weight < 0.0 {
                        return Err(field_error(format!("{i_field}.weight"), "must be finite and >= 0"));
                    }
                    weight_sum += inf.weight;
                    pairs.push((
                        SkinInfluence {
                            joint: inf.bone,
                            weight: inf.weight,
                        },
                        pos,
                    ));
                }
                if !weight_sum.is_finite() || weight_sum <= 0.0 {
                    return Err(field_error(&v_field, "influence weights must sum to a positive value"));
                }
                // Sort strongest-first in lockstep so `bind_positions` matches
                // `SkinInfluences::new`'s internal sort order 1-to-1.
                pairs.sort_by(|a, b| b.0.weight.total_cmp(&a.0.weight));
                counts.push(pairs.len() as u8);
                for (inf, pos) in pairs {
                    influences.push(inf);
                    bind_positions.push(pos);
                }
            }
            let influences = SkinInfluences::new(counts, influences)
                .map_err(|err| field_error(field, format!("invalid skin influences: {err}")))?;
            Ok(VertexVertices2D::Weighted {
                influences,
                bind_positions: bind_positions.to_script(),
            })
        }
    }
}
