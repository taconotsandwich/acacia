//! Converts parsed Spine 4.2 [`SpineData`] and optional [`SpineAtlas`] into
//! Acacia native `StoredSkeleton2D`, `StoredSkin2D`, and `StoredAnimationClip2D`.

use acacia_core::engine::{ToGlam, ToScript};
mod timelines;

use std::collections::BTreeMap;

use acacia_animation2d::skeleton::{
    Attachment2D, BoneData2D, BonePose2D, BoundingBoxAttachment2D, ClippingAttachment2D, IKConstraintData2D,
    MeshAttachment2D, PathAttachment2D, PathConstraintData2D, PathPositionMode, PathSpacingMode,
    PhysicsConstraintData2D, PointAttachment2D, RegionAttachment2D, SKELETON2D_FORMAT_VERSION, SkeletonCounts2D,
    SkeletonValidationError, SkinEntryKey, SlotData2D, StoredSkeleton2D, StoredSkin2D, StoredSkinEntry2D,
    TransformConstraintData2D, VertexVertices2D,
};
use acacia_animation2d::tracks::{AnimationClip2DValidationError, StoredAnimationClip2D};
use acacia_core::{AssetId, Color, NodePose2D, SkinInfluence, SkinInfluences, Vector2};
use glam::Vec2;

use crate::atlas::SpineAtlas;
use crate::model::{SpineAttachment, SpineData, SpineSequence, SpineSkin, SpineVertices};

/// Failure while converting Spine 4.2 IR into native Acacia 2D skeletal assets.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum SpineConvertError {
    #[error("invalid conversion scale {scale}; must be finite and > 0")]
    InvalidScale { scale: f32 },
    #[error("missing sprite asset for region '{region}'")]
    MissingSprite { region: String },
    #[error("sequence '{attachment}' has differing trim or rotation between '{first_frame}' and '{other_frame}'")]
    InconsistentSequenceRegions {
        attachment: String,
        first_frame: String,
        other_frame: String,
    },
    #[error("linked mesh '{name}' on slot {slot} could not resolve parent '{parent}' in skin '{skin}'")]
    UnresolvedLinkedMesh {
        slot: usize,
        name: String,
        skin: String,
        parent: String,
    },
    #[error("deform timeline for '{attachment}' on slot {slot} references unknown deformable attachment")]
    UnresolvedDeformTarget { slot: usize, attachment: String },
    #[error("invalid draw order offset for slot {slot} with offset {offset}")]
    InvalidDrawOrder { slot: usize, offset: i32 },
    #[error("invalid curve in timeline '{context}': {detail}")]
    InvalidCurve { context: &'static str, detail: String },
    #[error("skin influence normalization failed: {detail}")]
    SkinInfluence { detail: String },
    #[error("skeleton validation rejected converted rig: {0}")]
    SkeletonValidation(#[from] SkeletonValidationError),
    #[error("animation clip '{name}' validation rejected converted clip: {reason}")]
    ClipValidation {
        name: String,
        reason: AnimationClip2DValidationError,
    },
}

/// Caller-supplied IDs and sprite lookup for [`convert_spine_data`].
pub struct SpineConvertContext<'a> {
    pub skeleton_name: String,
    pub skeleton_id: AssetId,
    pub scale: f32,
    pub skin_ids: &'a BTreeMap<String, AssetId>,
    pub clip_ids: &'a BTreeMap<String, AssetId>,
    pub resolve_sprite: &'a dyn Fn(&str) -> Option<AssetId>,
}

/// Complete converted Acacia 2D skeletal asset set for one Spine rig.
#[derive(Debug, Clone)]
pub struct SpineConvertedAssets {
    pub skeleton: StoredSkeleton2D,
    pub skins: Vec<StoredSkin2D>,
    pub clips: Vec<StoredAnimationClip2D>,
}

/// Converts [`SpineData`] and an optional [`SpineAtlas`] into validated Acacia
/// `StoredSkeleton2D`, standalone `StoredSkin2D`s, and `StoredAnimationClip2D`s.
pub fn convert_spine_data(
    data: &SpineData,
    atlas: Option<&SpineAtlas>,
    ctx: &SpineConvertContext<'_>,
) -> Result<SpineConvertedAssets, SpineConvertError> {
    if !ctx.scale.is_finite() || ctx.scale <= 0.0 {
        return Err(SpineConvertError::InvalidScale { scale: ctx.scale });
    }
    let scale = ctx.scale;

    let bones: Vec<BoneData2D> = data
        .bones
        .iter()
        .map(|b| BoneData2D {
            name: b.name.clone(),
            parent: b.parent.map(|p| p as u16),
            length: b.length * scale,
            setup: BonePose2D::new(
                NodePose2D::new(
                    Vector2::new(b.x * scale, b.y * scale),
                    b.rotation.to_radians(),
                    Vector2::new(b.scale_x, b.scale_y),
                ),
                Vector2::new(b.shear_x.to_radians(), b.shear_y.to_radians()),
            ),
            inherit: b.inherit,
            skin_required: b.skin_required,
        })
        .collect();

    let slots: Vec<SlotData2D> = data
        .slots
        .iter()
        .map(|s| SlotData2D {
            name: s.name.clone(),
            bone: s.bone as u16,
            attachment: s.attachment.clone(),
            color: acacia_core::engine::color(s.color[0], s.color[1], s.color[2], s.color[3]),
            dark_color: s.dark_color.map(|d| acacia_core::engine::color(d[0], d[1], d[2], 1.0)),
            blend_mode: s.blend_mode,
        })
        .collect();

    let ik_constraints = convert_ik_constraints(data, scale);
    let transform_constraints = convert_transform_constraints(data, scale);
    let path_constraints = convert_path_constraints(data, scale);
    let physics_constraints = convert_physics_constraints(data, scale);

    let mut default_skin = empty_skin("default", AssetId::NIL);
    let mut extra_skins = Vec::new();
    let mut deform_counts: BTreeMap<(String, usize, String), usize> = BTreeMap::new();

    for skin in &data.skins {
        let is_default = skin.name == "default";
        let converted = convert_skin(
            skin,
            &data.skins,
            atlas,
            ctx,
            if is_default { AssetId::NIL } else { ctx.skeleton_id },
            &mut deform_counts,
        )?;
        if is_default {
            default_skin = converted;
        } else {
            extra_skins.push(converted);
        }
    }

    let mut named_skins: Vec<(String, AssetId)> = extra_skins
        .iter()
        .filter_map(|s| ctx.skin_ids.get(&s.name).map(|&id| (s.name.clone(), id)))
        .collect();
    named_skins.sort_by(|a, b| a.0.cmp(&b.0));

    let mut clips = Vec::with_capacity(data.animations.len());
    for anim in &data.animations {
        clips.push(timelines::convert_animation(
            anim,
            data,
            ctx,
            &deform_counts,
            slots.len(),
            &path_constraints,
        )?);
    }

    let mut named_clips: Vec<(String, AssetId)> = clips
        .iter()
        .filter_map(|c| ctx.clip_ids.get(&c.name).map(|&id| (c.name.clone(), id)))
        .collect();
    named_clips.sort_by(|a, b| a.0.cmp(&b.0));

    let counts = SkeletonCounts2D {
        bones: bones.len() as u16,
        slots: slots.len() as u16,
        ik_constraints: ik_constraints.len() as u16,
        transform_constraints: transform_constraints.len() as u16,
        path_constraints: path_constraints.len() as u16,
        physics_constraints: physics_constraints.len() as u16,
    };

    let skeleton = StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: if ctx.skeleton_name.is_empty() {
            "skeleton".to_owned()
        } else {
            ctx.skeleton_name.clone()
        },
        bones,
        slots,
        default_skin,
        ik_constraints,
        transform_constraints,
        path_constraints,
        physics_constraints,
        named_skins,
        named_clips,
    };

    acacia_animation2d::engine::skeleton_from_stored(skeleton.clone())?;
    for skin in &extra_skins {
        acacia_animation2d::engine::skin_from_stored(skin, Some(counts))?;
    }
    for clip in &clips {
        acacia_animation2d::engine::clip_2d_from_stored(clip.clone()).map_err(|reason| {
            SpineConvertError::ClipValidation {
                name: clip.name.clone(),
                reason,
            }
        })?;
    }

    Ok(SpineConvertedAssets {
        skeleton,
        skins: extra_skins,
        clips,
    })
}

fn convert_ik_constraints(data: &SpineData, scale: f32) -> Vec<IKConstraintData2D> {
    data.ik_constraints
        .iter()
        .map(|c| IKConstraintData2D {
            name: c.name.clone(),
            order: c.order,
            skin_required: c.skin_required,
            bones: c.bones.iter().map(|&b| b as u16).collect(),
            target: c.target as u16,
            bend_direction: c.bend_direction,
            compress: c.compress,
            stretch: c.stretch,
            uniform: c.uniform,
            softness: c.softness * scale,
            mix: c.mix,
        })
        .collect()
}

fn convert_transform_constraints(data: &SpineData, scale: f32) -> Vec<TransformConstraintData2D> {
    data.transform_constraints
        .iter()
        .map(|c| TransformConstraintData2D {
            name: c.name.clone(),
            order: c.order,
            skin_required: c.skin_required,
            bones: c.bones.iter().map(|&b| b as u16).collect(),
            target: c.target as u16,
            offset: BonePose2D::new(
                NodePose2D::new(
                    Vector2::new(c.x * scale, c.y * scale),
                    c.rotation.to_radians(),
                    Vector2::new(c.scale_x, c.scale_y),
                ),
                Vector2::new(0.0, c.shear_y.to_radians()),
            ),
            local: c.local,
            relative: c.relative,
            mix_rotate: c.mix_rotate,
            mix_x: c.mix_x,
            mix_y: c.mix_y,
            mix_scale_x: c.mix_scale_x,
            mix_scale_y: c.mix_scale_y,
            mix_shear_y: c.mix_shear_y,
        })
        .collect()
}

fn convert_path_constraints(data: &SpineData, scale: f32) -> Vec<PathConstraintData2D> {
    data.path_constraints
        .iter()
        .map(|c| PathConstraintData2D {
            name: c.name.clone(),
            order: c.order,
            skin_required: c.skin_required,
            bones: c.bones.iter().map(|&b| b as u16).collect(),
            target_slot: c.target_slot as u16,
            position_mode: c.position_mode,
            spacing_mode: c.spacing_mode,
            rotate_mode: c.rotate_mode,
            offset_rotation: c.offset_rotation.to_radians(),
            position: if c.position_mode == PathPositionMode::Fixed {
                c.position * scale
            } else {
                c.position
            },
            spacing: match c.spacing_mode {
                PathSpacingMode::Fixed | PathSpacingMode::Length => c.spacing * scale,
                PathSpacingMode::Percent | PathSpacingMode::Proportional => c.spacing,
            },
            mix_rotate: c.mix_rotate,
            mix_x: c.mix_x,
            mix_y: c.mix_y,
        })
        .collect()
}

fn convert_physics_constraints(data: &SpineData, scale: f32) -> Vec<PhysicsConstraintData2D> {
    data.physics_constraints
        .iter()
        .map(|c| PhysicsConstraintData2D {
            name: c.name.clone(),
            order: c.order,
            skin_required: c.skin_required,
            bone: c.bone as u16,
            inertia: c.inertia,
            strength: c.strength,
            damping: c.damping,
            mass_inverse: c.mass_inverse,
            wind: c.wind,
            gravity: c.gravity,
            mix: c.mix,
            limit: c.limit * scale,
            x: c.x,
            y: c.y,
            rotate: c.rotate,
            scale_x: c.scale_x,
            shear_x: c.shear_x,
            tx_global: c.x_global,
            ty_global: c.y_global,
            rotate_global: c.rotate_global,
            scale_x_global: c.scale_x_global,
            shear_x_global: c.shear_x_global,
            wind_global: c.wind_global,
            gravity_global: c.gravity_global,
            mix_global: c.mix_global,
        })
        .collect()
}

fn empty_skin(name: &str, skeleton: AssetId) -> StoredSkin2D {
    StoredSkin2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: name.to_owned(),
        skeleton,
        bones: Vec::new(),
        ik_constraints: Vec::new(),
        transform_constraints: Vec::new(),
        path_constraints: Vec::new(),
        physics_constraints: Vec::new(),
        entries: Vec::new(),
    }
}

fn convert_skin(
    skin: &SpineSkin,
    all_skins: &[SpineSkin],
    atlas: Option<&SpineAtlas>,
    ctx: &SpineConvertContext<'_>,
    skeleton_id: AssetId,
    deform_counts: &mut BTreeMap<(String, usize, String), usize>,
) -> Result<StoredSkin2D, SpineConvertError> {
    let mut entries = Vec::with_capacity(skin.attachments.len());
    for item in &skin.attachments {
        let converted = convert_attachment(
            item.slot,
            &item.name,
            &item.attachment,
            all_skins,
            atlas,
            ctx,
            deform_counts,
            &skin.name,
        )?;
        entries.push(StoredSkinEntry2D {
            slot: item.slot as u16,
            name: item.name.clone(),
            attachment: converted,
        });
    }
    Ok(StoredSkin2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: skin.name.clone(),
        skeleton: skeleton_id,
        bones: skin.bones.iter().map(|&b| b as u16).collect(),
        ik_constraints: skin.ik_constraints.iter().map(|&i| i as u16).collect(),
        transform_constraints: skin.transform_constraints.iter().map(|&i| i as u16).collect(),
        path_constraints: skin.path_constraints.iter().map(|&i| i as u16).collect(),
        physics_constraints: skin.physics_constraints.iter().map(|&i| i as u16).collect(),
        entries,
    })
}

#[allow(clippy::too_many_arguments)]
fn convert_attachment(
    slot: usize,
    name: &str,
    attachment: &SpineAttachment,
    all_skins: &[SpineSkin],
    atlas: Option<&SpineAtlas>,
    ctx: &SpineConvertContext<'_>,
    deform_counts: &mut BTreeMap<(String, usize, String), usize>,
    skin_name: &str,
) -> Result<Attachment2D, SpineConvertError> {
    let scale = ctx.scale;
    match attachment {
        SpineAttachment::Region {
            path,
            x,
            y,
            scale_x,
            scale_y,
            rotation,
            width,
            height,
            color,
            sequence,
        } => {
            let (sprite, sequence_frames) = resolve_attachment_sprites(path, sequence.as_ref(), ctx)?;
            let att_color = acacia_core::engine::color(color[0], color[1], color[2], color[3]);
            if let Some(region) = resolve_attachment_atlas_region(atlas, name, path, sequence.as_ref())?
                && region.is_rotated_or_trimmed()
            {
                let local_pose = NodePose2D::new(
                    Vector2::new(x * scale, y * scale),
                    rotation.to_radians(),
                    Vector2::new(*scale_x, *scale_y),
                );
                return Ok(build_rotated_or_trimmed_region_mesh(
                    region,
                    sprite,
                    sequence_frames,
                    local_pose,
                    Vec2::new(width * scale, height * scale),
                    att_color,
                ));
            }
            Ok(Attachment2D::Region(RegionAttachment2D {
                sprite,
                offset: Vector2::new(x * scale, y * scale),
                rotation: rotation.to_radians(),
                scale: Vector2::new(*scale_x, *scale_y),
                size: Vector2::new(width * scale, height * scale),
                color: att_color,
                sequence_frames,
            }))
        }
        SpineAttachment::Mesh {
            path,
            uvs,
            vertices,
            triangles,
            hull_length,
            color,
            sequence,
        } => {
            let (sprite, sequence_frames) = resolve_attachment_sprites(path, sequence.as_ref(), ctx)?;
            let resolved_region = resolve_attachment_atlas_region(atlas, name, path, sequence.as_ref())?;
            let mapped_uvs = remap_mesh_uvs(uvs, resolved_region);
            let converted_verts = convert_vertices(vertices, scale)?;
            deform_counts.insert(
                (skin_name.to_owned(), slot, name.to_owned()),
                converted_verts.bind_entry_count(),
            );
            Ok(Attachment2D::Mesh(MeshAttachment2D {
                sprite,
                uvs: mapped_uvs.to_script(),
                vertices: converted_verts,
                indices: triangles.clone(),
                hull_vertex_count: *hull_length,
                color: acacia_core::engine::color(color[0], color[1], color[2], color[3]),
                parent_mesh: None,
                deform_inherit: false,
                sequence_frames,
            }))
        }
        SpineAttachment::LinkedMesh {
            path,
            skin: parent_skin_opt,
            parent,
            timelines,
            color,
            sequence,
        } => {
            let parent_skin_name = parent_skin_opt.as_deref().unwrap_or("default");
            let (parent_uvs, parent_verts, parent_tris, parent_hull) =
                resolve_parent_mesh(all_skins, parent_skin_name, slot, parent, name)?;
            let (sprite, sequence_frames) = resolve_attachment_sprites(path, sequence.as_ref(), ctx)?;
            let resolved_region = resolve_attachment_atlas_region(atlas, name, path, sequence.as_ref())?;
            let mapped_uvs = remap_mesh_uvs(parent_uvs, resolved_region);
            let converted_verts = convert_vertices(parent_verts, scale)?;
            deform_counts.insert(
                (skin_name.to_owned(), slot, name.to_owned()),
                converted_verts.bind_entry_count(),
            );
            Ok(Attachment2D::Mesh(MeshAttachment2D {
                sprite,
                uvs: mapped_uvs.to_script(),
                vertices: converted_verts,
                indices: parent_tris.to_vec(),
                hull_vertex_count: parent_hull,
                color: acacia_core::engine::color(color[0], color[1], color[2], color[3]),
                parent_mesh: Some(SkinEntryKey {
                    slot: slot as u16,
                    name: parent.clone(),
                }),
                deform_inherit: *timelines,
                sequence_frames,
            }))
        }
        SpineAttachment::BoundingBox { vertices } => {
            let converted_verts = convert_vertices(vertices, scale)?;
            deform_counts.insert(
                (skin_name.to_owned(), slot, name.to_owned()),
                converted_verts.bind_entry_count(),
            );
            Ok(Attachment2D::BoundingBox(BoundingBoxAttachment2D {
                vertices: converted_verts,
            }))
        }
        SpineAttachment::Path {
            vertices,
            lengths,
            closed,
            constant_speed,
        } => {
            let converted_verts = convert_vertices(vertices, scale)?;
            deform_counts.insert(
                (skin_name.to_owned(), slot, name.to_owned()),
                converted_verts.bind_entry_count(),
            );
            let knot_count = vertices.vertex_count() / 3;
            let seg_count = if *closed {
                knot_count
            } else {
                knot_count.saturating_sub(1)
            };
            let scaled_lengths = lengths.iter().take(seg_count).map(|&l| l * scale).collect();
            Ok(Attachment2D::Path(PathAttachment2D {
                vertices: converted_verts,
                lengths: scaled_lengths,
                closed: *closed,
                constant_speed: *constant_speed,
            }))
        }
        SpineAttachment::Point { x, y, rotation } => Ok(Attachment2D::Point(PointAttachment2D {
            position: Vector2::new(x * scale, y * scale),
            rotation: rotation.to_radians(),
        })),
        SpineAttachment::Clipping { end_slot, vertices } => {
            let converted_verts = convert_vertices(vertices, scale)?;
            deform_counts.insert(
                (skin_name.to_owned(), slot, name.to_owned()),
                converted_verts.bind_entry_count(),
            );
            Ok(Attachment2D::Clipping(ClippingAttachment2D {
                end_slot: end_slot.map(|s| s as u16),
                vertices: converted_verts,
            }))
        }
    }
}

type ParentMeshGeometry<'a> = (&'a [[f32; 2]], &'a SpineVertices, &'a [u16], u16);

fn resolve_parent_mesh<'a>(
    all_skins: &'a [SpineSkin],
    skin_name: &str,
    slot: usize,
    parent_name: &str,
    child_name: &str,
) -> Result<ParentMeshGeometry<'a>, SpineConvertError> {
    let mut cur_skin = skin_name;
    let mut cur_parent = parent_name;
    for _ in 0..8 {
        let Some(skin) = all_skins.iter().find(|s| s.name == cur_skin) else {
            break;
        };
        let Some(entry) = skin.attachments.iter().find(|a| a.slot == slot && a.name == cur_parent) else {
            break;
        };
        match &entry.attachment {
            SpineAttachment::Mesh {
                uvs,
                vertices,
                triangles,
                hull_length,
                ..
            } => return Ok((uvs, vertices, triangles, *hull_length)),
            SpineAttachment::LinkedMesh {
                skin: next_skin,
                parent,
                ..
            } => {
                cur_skin = next_skin.as_deref().unwrap_or("default");
                cur_parent = parent.as_str();
            }
            _ => break,
        }
    }
    Err(SpineConvertError::UnresolvedLinkedMesh {
        slot,
        name: child_name.to_owned(),
        skin: skin_name.to_owned(),
        parent: parent_name.to_owned(),
    })
}

fn resolve_attachment_sprites(
    path: &str,
    sequence: Option<&SpineSequence>,
    ctx: &SpineConvertContext<'_>,
) -> Result<(AssetId, Vec<AssetId>), SpineConvertError> {
    let Some(seq) = sequence else {
        let id = (ctx.resolve_sprite)(path).ok_or_else(|| SpineConvertError::MissingSprite {
            region: path.to_owned(),
        })?;
        return Ok((id, Vec::new()));
    };
    let mut frames = Vec::with_capacity(seq.count as usize);
    for i in 0..seq.count {
        let frame_name = seq.frame_path(path, i);
        let id = (ctx.resolve_sprite)(&frame_name).ok_or(SpineConvertError::MissingSprite { region: frame_name })?;
        frames.push(id);
    }
    let setup_idx = (seq.setup_index as usize).min(frames.len().saturating_sub(1));
    let sprite = frames
        .get(setup_idx)
        .copied()
        .or_else(|| (ctx.resolve_sprite)(path))
        .ok_or_else(|| SpineConvertError::MissingSprite {
            region: path.to_owned(),
        })?;
    Ok((sprite, frames))
}

fn build_rotated_or_trimmed_region_mesh(
    region: &crate::atlas::SpineAtlasRegion,
    sprite: AssetId,
    sequence_frames: Vec<AssetId>,
    local_pose: NodePose2D,
    size: Vec2,
    color: Color,
) -> Attachment2D {
    let orig_w = region.original_width.max(region.width).max(1) as f32;
    let orig_h = region.original_height.max(region.height).max(1) as f32;
    let x0 = (-0.5 + region.offset_x as f32 / orig_w) * size.x;
    let y0 = (-0.5 + region.offset_y as f32 / orig_h) * size.y;
    let x1 = x0 + (region.width as f32 / orig_w) * size.x;
    let y1 = y0 + (region.height as f32 / orig_h) * size.y;

    let local_affine = local_pose.to_matrix().to_glam();
    let corners = [
        local_affine.transform_point2(Vec2::new(x0, y0)),
        local_affine.transform_point2(Vec2::new(x1, y0)),
        local_affine.transform_point2(Vec2::new(x1, y1)),
        local_affine.transform_point2(Vec2::new(x0, y1)),
    ];
    let uvs = match region.degrees {
        90 => vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(0.0, 1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 0.0),
        ],
        180 => vec![
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 0.0),
            Vec2::new(0.0, 1.0),
            Vec2::new(1.0, 1.0),
        ],
        270 => vec![
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 0.0),
            Vec2::new(0.0, 1.0),
        ],
        _ => vec![
            Vec2::new(0.0, 1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 0.0),
        ],
    };
    Attachment2D::Mesh(MeshAttachment2D {
        sprite,
        uvs: uvs.to_script(),
        vertices: VertexVertices2D::Local(corners.to_script().to_vec()),
        indices: vec![0, 1, 2, 0, 2, 3],
        hull_vertex_count: 4,
        color,
        parent_mesh: None,
        deform_inherit: false,
        sequence_frames,
    })
}

fn remap_mesh_uvs(uvs: &[[f32; 2]], region: Option<&crate::atlas::SpineAtlasRegion>) -> Vec<Vec2> {
    let Some(region) = region else {
        return uvs.iter().map(|&[u, v]| Vec2::new(u, v)).collect();
    };
    uvs.iter().map(|&[u, v]| region.map_packed_region_uv(u, v)).collect()
}

pub(crate) fn find_sequence_frame_region<'a>(
    atlas: &'a SpineAtlas,
    path: &str,
    seq: &SpineSequence,
    frame_offset: u32,
) -> Option<&'a crate::atlas::SpineAtlasRegion> {
    let frame_name = seq.frame_path(path, frame_offset);
    let number = seq.start.saturating_add(frame_offset) as i32;
    atlas
        .find_region(&frame_name)
        .or_else(|| atlas.find_region_indexed(path, number))
}

pub(crate) fn region_trim_rotation_key(region: &crate::atlas::SpineAtlasRegion) -> (u16, i32, i32, u32, u32, u32, u32) {
    let orig_w = region.original_width.max(region.width);
    let orig_h = region.original_height.max(region.height);
    (
        region.degrees,
        region.offset_x,
        region.offset_y,
        region.width,
        region.height,
        orig_w,
        orig_h,
    )
}

fn resolve_attachment_atlas_region<'a>(
    atlas: Option<&'a SpineAtlas>,
    attachment_name: &str,
    path: &str,
    sequence: Option<&SpineSequence>,
) -> Result<Option<&'a crate::atlas::SpineAtlasRegion>, SpineConvertError> {
    let Some(atlas) = atlas else {
        return Ok(None);
    };
    let Some(seq) = sequence else {
        return Ok(atlas.find_region(path));
    };
    let mut first: Option<(String, &crate::atlas::SpineAtlasRegion)> = None;
    let mut setup_region: Option<&crate::atlas::SpineAtlasRegion> = None;
    let setup_idx = seq.setup_index.min(seq.count.saturating_sub(1));
    for i in 0..seq.count {
        let frame_name = seq.frame_path(path, i);
        if let Some(region) = find_sequence_frame_region(atlas, path, seq, i) {
            if i == setup_idx {
                setup_region = Some(region);
            }
            if let Some((ref first_name, first_region)) = first {
                if region_trim_rotation_key(first_region) != region_trim_rotation_key(region) {
                    return Err(SpineConvertError::InconsistentSequenceRegions {
                        attachment: attachment_name.to_owned(),
                        first_frame: first_name.clone(),
                        other_frame: frame_name,
                    });
                }
            } else {
                first = Some((frame_name, region));
            }
        }
    }
    Ok(setup_region.or_else(|| first.map(|(_, r)| r)))
}

fn convert_vertices(vertices: &SpineVertices, scale: f32) -> Result<VertexVertices2D, SpineConvertError> {
    match vertices {
        SpineVertices::Unweighted(points) => Ok(VertexVertices2D::Local(
            points
                .iter()
                .map(|&[x, y]| Vector2::new(x * scale, y * scale))
                .collect(),
        )),
        SpineVertices::Weighted(verts) => {
            let mut counts = Vec::with_capacity(verts.len());
            let mut influences = Vec::new();
            let mut bind_positions = Vec::new();
            for list in verts {
                let mut pairs: Vec<(SkinInfluence, Vec2)> = list
                    .iter()
                    .map(|w| {
                        let weight = if (-0.05..0.0).contains(&w.weight) {
                            0.0
                        } else {
                            w.weight
                        };
                        (
                            SkinInfluence {
                                joint: w.bone as u16,
                                weight,
                            },
                            Vec2::new(w.x * scale, w.y * scale),
                        )
                    })
                    .collect();
                pairs.sort_by(|a, b| b.0.weight.total_cmp(&a.0.weight));
                counts.push(pairs.len() as u8);
                for (inf, pos) in pairs {
                    influences.push(inf);
                    bind_positions.push(pos);
                }
            }
            let influences =
                SkinInfluences::new(counts, influences).map_err(|err| SpineConvertError::SkinInfluence {
                    detail: err.to_string(),
                })?;
            Ok(VertexVertices2D::Weighted {
                influences,
                bind_positions: bind_positions.to_script(),
            })
        }
    }
}

#[cfg(test)]
#[path = "tests/convert/mod.rs"]
mod tests;
