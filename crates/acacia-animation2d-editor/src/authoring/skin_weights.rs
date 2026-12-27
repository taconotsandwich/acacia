//! Mesh-bake writing, stroke-coalesced vertex weight painting, parent-local
//! bone setup dragging, and FFD vertex stroke keying on `Skin2D`,
//! `Skeleton2D`, and `AnimationClip2D` documents.

use std::sync::Arc;

use acacia_animation2d::skeleton::{MAX_BONE_INFLUENCES_PER_VERTEX_2D, Skeleton2D, SkeletonPose2D, VertexVertices2D};
use acacia_animation2d::tracks::Timeline2D;
use acacia_animation2d_import::BakedSpriteMesh2D;
use acacia_core::{AssetId, SkinInfluences};
use acacia_editor::project::EditorProjectError;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use glam::{Affine2, Vec2};
use serde_json::Value as Json;
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, Value};

use super::clip_keys::SkeletalClipPreview2D;
use super::imported::{
    current_influence_layout_of_skin_attachment, find_conflicting_deform_clip, parse_asset_id,
    read_imported_skeleton_2d, reject_if_deform_layout_changed, resolve_ffd_target_context,
    resolve_skeleton_for_skin_target,
};
use super::rig::{BoneSetupPatch2D, set_skeleton_2d_bone_setup};
use super::{
    ANIMATION_CLIP_2D_TYPE, SKELETON_2D_TYPE, SKIN_2D_TYPE, commit_authoring_operation, invalid_edit,
    rewrite_toml_asset_journaled,
};

const DET_EPSILON: f32 = 1e-8;

/// One brush dab inside a coalesced weight-painting stroke (in 2D world units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeightStrokeDab2D {
    pub position: Vec2,
    pub radius: f32,
    pub strength: f32,
}

impl WeightStrokeDab2D {
    pub fn parse_list(json: &Json) -> Result<Vec<Self>, String> {
        let arr = json
            .as_array()
            .ok_or_else(|| "samples must be a JSON array".to_string())?;
        if arr.is_empty() {
            return Err("weight brush stroke must contain at least one sample".into());
        }
        let mut out = Vec::with_capacity(arr.len());
        for item in arr {
            let pos = item
                .get("position")
                .and_then(Json::as_array)
                .ok_or_else(|| "sample.position must be [x, y]".to_string())?;
            if pos.len() != 2 {
                return Err("sample.position must contain 2 numbers".into());
            }
            let x = pos[0]
                .as_f64()
                .ok_or_else(|| "sample.position[0] must be numeric".to_string())? as f32;
            let y = pos[1]
                .as_f64()
                .ok_or_else(|| "sample.position[1] must be numeric".to_string())? as f32;
            let radius = item
                .get("radius")
                .and_then(Json::as_f64)
                .ok_or_else(|| "sample.radius must be numeric".to_string())? as f32;
            let strength = item
                .get("strength")
                .and_then(Json::as_f64)
                .ok_or_else(|| "sample.strength must be numeric".to_string())? as f32;
            if !x.is_finite() || !y.is_finite() || !radius.is_finite() || radius <= 0.0 || !strength.is_finite() {
                return Err("sample coordinates and positive radius/strength must be finite".into());
            }
            out.push(Self {
                position: Vec2::new(x, y),
                radius,
                strength: strength.clamp(-1.0, 1.0),
            });
        }
        Ok(out)
    }
}

fn read_toml_value_f64(val: &Value) -> Option<f64> {
    val.as_float().or_else(|| val.as_integer().map(|n| n as f64))
}

fn read_toml_item_f64(item: &Item) -> Option<f64> {
    item.as_float().or_else(|| item.as_integer().map(|n| n as f64))
}

fn float_pair_value(v: Vec2) -> Value {
    let mut arr = Array::new();
    arr.push(f64::from(v.x));
    arr.push(f64::from(v.y));
    Value::Array(arr)
}

fn normalize_asset_reference(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with("project://") || trimmed.parse::<AssetId>().is_ok() {
        return trimmed.to_owned();
    }
    format!("project://{}", trimmed.trim_start_matches('/'))
}

fn skin_entries_mut<'a>(header: &str, doc: &'a mut DocumentMut) -> Result<&'a mut ArrayOfTables, EditorProjectError> {
    if header == SKELETON_2D_TYPE {
        if doc.get("default_skin").is_none() {
            doc["default_skin"] = Item::Table(Table::new());
        }
        let default_skin = doc["default_skin"]
            .as_table_mut()
            .ok_or_else(|| invalid_edit("Skeleton2D.default_skin must be a table"))?;
        if default_skin.get("entries").is_none() {
            default_skin["entries"] = Item::ArrayOfTables(ArrayOfTables::new());
        }
        default_skin["entries"]
            .as_array_of_tables_mut()
            .ok_or_else(|| invalid_edit("Skeleton2D.default_skin.entries must be an array of tables"))
    } else {
        if doc.get("entries").is_none() {
            doc["entries"] = Item::ArrayOfTables(ArrayOfTables::new());
        }
        doc["entries"]
            .as_array_of_tables_mut()
            .ok_or_else(|| invalid_edit("Skin2D.entries must be an array of tables"))
    }
}

/// Converts a desired skeleton-space bone origin `skeleton_pos` into `bone_index`'s
/// parent-bone-local `setup.position` and commits one undo step.
pub fn set_skeleton_2d_bone_setup_from_skeleton_space(
    session: &mut EditorSession,
    asset_id: &str,
    bone_index: u16,
    skeleton_pos: Vec2,
) -> EditorCommandResult {
    let resolved = session.edit_context().project(|service, state| {
        if !skeleton_pos.is_finite() {
            return Err(invalid_edit("skeleton-space bone position must be finite"));
        }
        let skel_id = parse_asset_id(asset_id)?;
        let skeleton = read_imported_skeleton_2d(service, state, skel_id)?;
        let bones = acacia_animation2d::engine::skeleton_bones(&skeleton);
        let bone = bones
            .get(usize::from(bone_index))
            .ok_or_else(|| invalid_edit(format!("bone index {bone_index} is out of range")))?;
        let local_pos = if let Some(parent_idx) = bone.parent {
            let setup_pose = SkeletonPose2D::new(&skeleton);
            let parent_aff = setup_pose
                .bone_world_affine(parent_idx)
                .ok_or_else(|| invalid_edit(format!("parent bone {parent_idx} is out of range")))?;
            if parent_aff.matrix2.determinant().abs() <= DET_EPSILON {
                return Err(invalid_edit(format!(
                    "parent bone {parent_idx} has a singular setup transform"
                )));
            }
            parent_aff.inverse().transform_point2(skeleton_pos)
        } else {
            skeleton_pos
        };
        Ok([local_pos.x, local_pos.y])
    });
    match resolved {
        Ok(local_xy) => {
            let patch = BoneSetupPatch2D {
                position: Some(local_xy),
                ..BoneSetupPatch2D::default()
            };
            set_skeleton_2d_bone_setup(session, asset_id, bone_index, &patch)
        }
        Err(err) => commit_authoring_operation(session, Err(err), "Edit 2D bone setup failed"),
    }
}

/// Writes a precomputed [`BakedSpriteMesh2D`] + normalized [`SkinInfluences`]
/// and lockstep `bind_positions` onto `asset_id` as a single journaled undo step.
#[allow(clippy::too_many_arguments)]
pub fn apply_baked_mesh_to_skin_2d(
    session: &mut EditorSession,
    asset_id: &str,
    slot: u16,
    attachment_name: &str,
    sprite_ref: &str,
    baked: &BakedSpriteMesh2D,
    influences: &SkinInfluences,
    bind_positions: &[Vec2],
) -> EditorCommandResult {
    let attachment_name = attachment_name.trim().to_owned();
    let sprite_ref = normalize_asset_reference(sprite_ref);
    let baked = baked.clone();
    let influences = influences.clone();
    let bind_positions = bind_positions.to_vec();

    let outcome = session.edit_context().project(|service, state| {
        if attachment_name.is_empty() || sprite_ref.is_empty() {
            return Err(invalid_edit("attachment name and sprite reference must be non-empty"));
        }
        if baked.vertices.len() != influences.vertex_count() {
            return Err(invalid_edit("baked vertex count does not match SkinInfluences"));
        }
        let mut weighted_rows: Vec<Array> = Vec::with_capacity(baked.vertices.len());
        let mut next_joints: Vec<u16> = Vec::new();
        let mut cursor = 0usize;
        for v_idx in 0..baked.vertices.len() {
            let slice = influences
                .vertex(v_idx)
                .ok_or_else(|| invalid_edit("missing vertex slice in SkinInfluences"))?;
            let end = cursor + slice.len();
            let binds = bind_positions
                .get(cursor..end)
                .ok_or_else(|| invalid_edit("bind_positions length mismatch"))?;
            cursor = end;

            let mut pairs: Vec<(u16, Vec2, f32)> = slice
                .iter()
                .zip(binds.iter())
                .map(|(inf, &pos)| (inf.joint, pos, inf.weight))
                .collect();
            pairs.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)));

            let mut v_arr = Array::new();
            for (joint, pos, weight) in pairs {
                next_joints.push(joint);
                let mut inf_tbl = InlineTable::new();
                inf_tbl.insert("bone", Value::from(i64::from(joint)));
                inf_tbl.insert("position", float_pair_value(pos));
                inf_tbl.insert("weight", Value::from(f64::from(weight)));
                v_arr.push(Value::InlineTable(inf_tbl));
            }
            weighted_rows.push(v_arr);
        }

        let next_layout = (true, next_joints);
        if let Ok((skel_id, skel, skin_name, cur_skin)) = resolve_skeleton_for_skin_target(service, state, asset_id) {
            let prev_layout =
                current_influence_layout_of_skin_attachment(&skel, cur_skin.as_ref(), slot, &attachment_name);
            let conflicting =
                find_conflicting_deform_clip(service, state, skel_id, skin_name.as_deref(), slot, &attachment_name);
            reject_if_deform_layout_changed(
                slot,
                &attachment_name,
                prev_layout.as_ref(),
                &next_layout,
                conflicting.as_ref(),
            )?;
        }

        rewrite_toml_asset_journaled(
            service,
            state,
            asset_id,
            &[SKIN_2D_TYPE, SKELETON_2D_TYPE],
            format!("Bake 2D sprite mesh '{attachment_name}'"),
            |header, doc| {
                let entries = skin_entries_mut(header, doc)?;
                let mut uvs_arr = Array::new();
                for &uv in &baked.uvs {
                    uvs_arr.push(float_pair_value(uv));
                }
                let mut idx_arr = Array::new();
                for &idx in &baked.indices {
                    idx_arr.push(i64::from(idx));
                }
                let mut verts_outer = Array::new();
                for row in weighted_rows {
                    verts_outer.push(Value::Array(row));
                }

                let mut verts_tbl = Table::new();
                verts_tbl["kind"] = toml_edit::value("weighted");
                verts_tbl["vertices"] = Item::Value(Value::Array(verts_outer));

                let mut att_tbl = Table::new();
                att_tbl["kind"] = toml_edit::value("mesh");
                att_tbl["sprite"] = toml_edit::value(sprite_ref.as_str());
                att_tbl["uvs"] = Item::Value(Value::Array(uvs_arr));
                att_tbl["indices"] = Item::Value(Value::Array(idx_arr));
                att_tbl["hull_vertex_count"] = toml_edit::value(i64::from(baked.hull_vertex_count));
                att_tbl["vertices"] = Item::Table(verts_tbl);

                let existing_pos = entries.iter().position(|e| {
                    e.get("slot").and_then(Item::as_integer) == Some(i64::from(slot))
                        && e.get("name").and_then(Item::as_str) == Some(attachment_name.as_str())
                });
                if let Some(pos) = existing_pos {
                    let entry = entries.get_mut(pos).expect("checked index");
                    entry["attachment"] = Item::Table(att_tbl);
                } else {
                    let mut entry = Table::new();
                    entry["slot"] = toml_edit::value(i64::from(slot));
                    entry["name"] = toml_edit::value(attachment_name.as_str());
                    entry["attachment"] = Item::Table(att_tbl);
                    entries.push(entry);
                }
                Ok(())
            },
        )
    });

    commit_authoring_operation(session, outcome, "Bake 2D sprite mesh failed")
}

/// Applies an entire coalesced weight-painting stroke (`dabs` in 2D world space
/// under identity node transform) to `(slot, attachment_name)` in `asset_id`.
pub fn paint_skin_2d_weight_stroke(
    session: &mut EditorSession,
    asset_id: &str,
    slot: u16,
    attachment_name: &str,
    target_bone: u16,
    dabs: &[WeightStrokeDab2D],
) -> EditorCommandResult {
    paint_skin_2d_weight_stroke_with_transform(
        session,
        asset_id,
        slot,
        attachment_name,
        target_bone,
        dabs,
        Affine2::IDENTITY,
    )
}

/// Applies an entire coalesced weight-painting stroke (`dabs` in 2D world space
/// for a node placed at `node_affine`) to `(slot, attachment_name)` in `asset_id`,
/// recording **one** undo entry and keeping every setup-pose vertex invariant.
pub fn paint_skin_2d_weight_stroke_with_transform(
    session: &mut EditorSession,
    asset_id: &str,
    slot: u16,
    attachment_name: &str,
    target_bone: u16,
    dabs: &[WeightStrokeDab2D],
    node_affine: Affine2,
) -> EditorCommandResult {
    let attachment_name = attachment_name.trim().to_owned();
    let dabs = dabs.to_vec();

    let outcome = session.edit_context().project(|service, state| {
        if dabs.is_empty() {
            return Err(invalid_edit("weight brush stroke contains no dabs"));
        }
        if !node_affine.is_finite() || node_affine.matrix2.determinant().abs() <= DET_EPSILON {
            return Err(invalid_edit("node 2D world transform must be finite and non-singular"));
        }
        let (skeleton_id, skeleton, skin_name, cur_skin) = resolve_skeleton_for_skin_target(service, state, asset_id)?;
        let prev_layout =
            current_influence_layout_of_skin_attachment(&skeleton, cur_skin.as_ref(), slot, &attachment_name);
        let conflicting = find_conflicting_deform_clip(
            service,
            state,
            skeleton_id,
            skin_name.as_deref(),
            slot,
            &attachment_name,
        );

        rewrite_toml_asset_journaled(
            service,
            state,
            asset_id,
            &[SKIN_2D_TYPE, SKELETON_2D_TYPE],
            format!("Paint 2D bone {target_bone} weights on '{attachment_name}'"),
            |header, doc| {
                let next_layout = apply_weight_stroke_to_doc(
                    header,
                    doc,
                    &skeleton,
                    slot,
                    &attachment_name,
                    target_bone,
                    &dabs,
                    node_affine,
                )?;
                reject_if_deform_layout_changed(
                    slot,
                    &attachment_name,
                    prev_layout.as_ref(),
                    &next_layout,
                    conflicting.as_ref(),
                )
            },
        )
    });

    commit_authoring_operation(session, outcome, "Paint 2D weights failed")
}

#[allow(clippy::too_many_arguments)]
fn apply_weight_stroke_to_doc(
    header: &str,
    doc: &mut DocumentMut,
    skeleton: &Skeleton2D,
    slot: u16,
    attachment_name: &str,
    target_bone: u16,
    dabs: &[WeightStrokeDab2D],
    node_affine: Affine2,
) -> Result<(bool, Vec<u16>), EditorProjectError> {
    let slots = acacia_animation2d::engine::skeleton_slots(skeleton);
    let slot_data = slots
        .get(usize::from(slot))
        .ok_or_else(|| invalid_edit(format!("slot index {slot} exceeds skeleton slot count {}", slots.len())))?;
    let slot_bone = slot_data.bone;

    let setup_pose = SkeletonPose2D::new(skeleton);
    let slot_bone_aff = setup_pose.bone_world_affine(slot_bone).unwrap_or(Affine2::IDENTITY);
    let inv_slot_bone = if slot_bone_aff.matrix2.determinant().abs() > DET_EPSILON {
        slot_bone_aff.inverse()
    } else {
        Affine2::IDENTITY
    };
    let target_bone_aff = setup_pose.bone_world_affine(target_bone).ok_or_else(|| {
        invalid_edit(format!(
            "target bone {target_bone} exceeds skeleton bone count {}",
            acacia_animation2d::engine::skeleton_bone_count(skeleton)
        ))
    })?;
    if target_bone_aff.matrix2.determinant().abs() <= DET_EPSILON {
        return Err(invalid_edit(format!(
            "target bone {target_bone} has a singular setup transform"
        )));
    }
    let inv_target_bone = target_bone_aff.inverse();

    let entries = skin_entries_mut(header, doc)?;
    let entry_idx = entries
        .iter()
        .position(|e| {
            e.get("slot").and_then(Item::as_integer) == Some(i64::from(slot))
                && e.get("name").and_then(Item::as_str) == Some(attachment_name)
        })
        .ok_or_else(|| invalid_edit(format!("mesh entry ({slot}, '{attachment_name}') not found")))?;

    let entry = entries.get_mut(entry_idx).expect("checked index");
    let att = entry
        .get_mut("attachment")
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| invalid_edit("entry.attachment must be a table"))?;
    if att.get("kind").and_then(Item::as_str) != Some("mesh") {
        return Err(invalid_edit("weight painting requires a 'mesh' attachment"));
    }
    let vertices_tbl = att
        .get_mut("vertices")
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| invalid_edit("mesh.vertices must be a table"))?;

    // Upgrade `local` mesh vertices to `weighted` bound to `slot_bone` (never hardcoded bone 0),
    // accepting both integer and float coordinates!
    if vertices_tbl.get("kind").and_then(Item::as_str) == Some("local") {
        let pts = vertices_tbl
            .get("points")
            .and_then(Item::as_array)
            .ok_or_else(|| invalid_edit("local mesh.vertices.points must be an array"))?;
        let mut converted = Array::new();
        for pt_val in pts {
            let arr = pt_val
                .as_array()
                .filter(|a| a.len() == 2)
                .ok_or_else(|| invalid_edit("point must be [x, y]"))?;
            let x = arr
                .get(0)
                .and_then(read_toml_value_f64)
                .ok_or_else(|| invalid_edit("local point x must be numeric"))? as f32;
            let y = arr
                .get(1)
                .and_then(read_toml_value_f64)
                .ok_or_else(|| invalid_edit("local point y must be numeric"))? as f32;
            let mut row = Array::new();
            let mut inf = InlineTable::new();
            inf.insert("bone", Value::from(i64::from(slot_bone)));
            inf.insert("position", float_pair_value(Vec2::new(x, y)));
            inf.insert("weight", Value::from(1.0));
            row.push(Value::InlineTable(inf));
            converted.push(Value::Array(row));
        }
        vertices_tbl.remove("points");
        vertices_tbl.insert("kind", toml_edit::value("weighted"));
        vertices_tbl.insert("vertices", Item::Value(Value::Array(converted)));
    }

    let verts_arr = vertices_tbl
        .get_mut("vertices")
        .and_then(Item::as_array_mut)
        .ok_or_else(|| invalid_edit("weighted mesh.vertices.vertices must be an array"))?;

    let mut next_flat_joints: Vec<u16> = Vec::new();
    for v_val in verts_arr.iter_mut() {
        let inf_list = v_val
            .as_array_mut()
            .ok_or_else(|| invalid_edit("weighted vertex must be an array of influences"))?;
        let mut parsed: Vec<(u16, Vec2, f32)> = Vec::with_capacity(inf_list.len());
        for raw_inf in inf_list.iter() {
            let tbl = raw_inf
                .as_inline_table()
                .ok_or_else(|| invalid_edit("influence must be an inline table"))?;
            let bone = tbl
                .get("bone")
                .and_then(Value::as_integer)
                .and_then(|b| u16::try_from(b).ok())
                .ok_or_else(|| invalid_edit("influence.bone must be a u16"))?;
            let pos_arr = tbl
                .get("position")
                .and_then(Value::as_array)
                .filter(|a| a.len() == 2)
                .ok_or_else(|| invalid_edit("influence.position must be [x, y]"))?;
            let px = pos_arr
                .get(0)
                .and_then(read_toml_value_f64)
                .ok_or_else(|| invalid_edit("influence.position[0] must be numeric"))? as f32;
            let py = pos_arr
                .get(1)
                .and_then(read_toml_value_f64)
                .ok_or_else(|| invalid_edit("influence.position[1] must be numeric"))? as f32;
            let w = tbl
                .get("weight")
                .and_then(read_toml_value_f64)
                .ok_or_else(|| invalid_edit("influence.weight must be numeric"))? as f32;
            parsed.push((bone, Vec2::new(px, py), w.max(0.0)));
        }
        if parsed.is_empty() {
            continue;
        }

        // Evaluate this vertex's exact setup-pose position in skeleton space, then
        // bring it into 2D world space via `node_affine` so world-space brush dabs compare apples to apples!
        let mut sum_skel = Vec2::ZERO;
        let mut sum_w = 0.0_f32;
        for &(bone, bind_pos, w) in &parsed {
            let bone_aff = setup_pose
                .bone_world_affine(bone)
                .ok_or_else(|| invalid_edit(format!("influence bone {bone} exceeds skeleton bone count")))?;
            sum_skel += bone_aff.transform_point2(bind_pos) * w;
            sum_w += w;
        }
        let vertex_setup_skel = if sum_w > DET_EPSILON {
            sum_skel / sum_w
        } else {
            let (b0, p0, _) = parsed[0];
            setup_pose
                .bone_world_affine(b0)
                .ok_or_else(|| invalid_edit(format!("influence bone {b0} exceeds skeleton bone count")))?
                .transform_point2(p0)
        };
        let vertex_setup_world = node_affine.transform_point2(vertex_setup_skel);

        let mut total_delta = 0.0_f32;
        for dab in dabs {
            let dist = vertex_setup_world.distance(dab.position);
            if dist <= dab.radius {
                let falloff = 1.0 - (dist / dab.radius);
                total_delta += dab.strength * falloff;
            }
        }
        if total_delta.abs() <= 1e-6 {
            next_flat_joints.extend(parsed.iter().map(|(b, _, _)| *b));
            continue;
        }

        let target_bind_pos = inv_target_bone.transform_point2(vertex_setup_skel);
        if let Some(existing) = parsed.iter_mut().find(|(b, _, _)| *b == target_bone) {
            existing.2 = (existing.2 + total_delta).clamp(0.0, 10.0);
        } else if total_delta > 0.0 {
            parsed.push((target_bone, target_bind_pos, total_delta.clamp(0.0, 10.0)));
        }

        parsed.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        parsed.truncate(MAX_BONE_INFLUENCES_PER_VERTEX_2D);
        parsed.retain(|(_, _, w)| *w > 1e-5);
        if parsed.is_empty() {
            if total_delta < 0.0 && target_bone != slot_bone {
                parsed.push((slot_bone, inv_slot_bone.transform_point2(vertex_setup_skel), 1.0));
            } else {
                parsed.push((target_bone, target_bind_pos, 1.0));
            }
        }
        let sum: f32 = parsed.iter().map(|(_, _, w)| *w).sum();
        let inv_sum = if sum > 0.0 { 1.0 / sum } else { 1.0 };

        let mut rebuilt = Array::new();
        for (bone, pos, w) in parsed {
            next_flat_joints.push(bone);
            let mut tbl = InlineTable::new();
            tbl.insert("bone", Value::from(i64::from(bone)));
            tbl.insert("position", float_pair_value(pos));
            tbl.insert("weight", Value::from(f64::from(w * inv_sum)));
            rebuilt.push(Value::InlineTable(tbl));
        }
        *v_val = Value::Array(rebuilt);
    }
    Ok((true, next_flat_joints))
}

/// Applies one coalesced FFD vertex drag delta (`delta` in 2D world space under
/// identity node transform) onto `AnimationClip2D`.
pub fn apply_ffd_vertex_stroke_to_clip_2d(
    session: &mut EditorSession,
    clip_asset_id: &str,
    slot: u16,
    attachment_name: &str,
    key_time: f32,
    vertex_index: u16,
    delta: Vec2,
) -> EditorCommandResult {
    apply_ffd_vertex_stroke_to_clip_2d_with_transform(
        session,
        clip_asset_id,
        slot,
        attachment_name,
        key_time,
        vertex_index,
        delta,
        Affine2::IDENTITY,
    )
}

/// Applies one coalesced FFD vertex drag delta (`world_delta` in 2D world space
/// for a node placed at `node_affine`) onto `AnimationClip2D` at
/// `(slot, attachment_name, key_time, vertex_index)`, converting `world_delta`
/// into per-influence bone-local spaces, sampling surrounding deform keys on
/// insertion, keeping timestamps strictly ascending, and recording one undo step.
#[allow(clippy::too_many_arguments)]
pub fn apply_ffd_vertex_stroke_to_clip_2d_with_transform(
    session: &mut EditorSession,
    clip_asset_id: &str,
    slot: u16,
    attachment_name: &str,
    key_time: f32,
    vertex_index: u16,
    world_delta: Vec2,
    node_affine: Affine2,
) -> EditorCommandResult {
    let attachment_name = attachment_name.trim().to_owned();
    let outcome = session.edit_context().project(|service, state| {
        if !key_time.is_finite() || key_time < 0.0 || !world_delta.is_finite() {
            return Err(invalid_edit("FFD key_time (>= 0) and delta must be finite"));
        }
        if !node_affine.is_finite() || node_affine.matrix2.determinant().abs() <= DET_EPSILON {
            return Err(invalid_edit("node 2D world transform must be finite and non-singular"));
        }
        let skel_delta = node_affine.matrix2.inverse() * world_delta;

        let (skeleton, active_skin, clip, stored_clip, vertices) =
            resolve_ffd_target_context(service, state, clip_asset_id, slot, &attachment_name)?;
        let slot_bone = acacia_animation2d::engine::skeleton_slots(&skeleton)[usize::from(slot)].bone;

        let mut preview =
            SkeletalClipPreview2D::new(Arc::new(skeleton.clone()), active_skin.map(Arc::new), Arc::new(clip));
        preview.scrub_to(key_time);
        let pose_at_key = preview.pose();

        let (bind_entry_count, entry_deltas) =
            compute_per_entry_bone_deltas(pose_at_key, slot_bone, &vertices, vertex_index, skel_delta)?;

        let existing_sampled = stored_clip.timelines.iter().find_map(|tl| match tl {
            Timeline2D::Deform(d) if d.slot == slot && d.attachment == attachment_name => {
                let mut sampled = Vec::new();
                if d.sample_into(key_time, &mut sampled) {
                    Some(sampled)
                } else {
                    Some(vec![Vec2::ZERO; bind_entry_count])
                }
            }
            _ => None,
        });

        rewrite_toml_asset_journaled(
            service,
            state,
            clip_asset_id,
            &[ANIMATION_CLIP_2D_TYPE],
            format!("Edit 2D FFD vertex {vertex_index} on '{attachment_name}'"),
            |_, doc| {
                upsert_deform_vertex_delta(
                    doc,
                    slot,
                    &attachment_name,
                    key_time,
                    bind_entry_count,
                    &entry_deltas,
                    existing_sampled.as_deref(),
                )
            },
        )
    });
    commit_authoring_operation(session, outcome, "Edit 2D FFD vertex failed")
}

fn compute_per_entry_bone_deltas(
    pose_at_key: &SkeletonPose2D,
    slot_bone: u16,
    vertices: &VertexVertices2D,
    vertex_index: u16,
    skel_delta: Vec2,
) -> Result<(usize, Vec<(usize, Vec2)>), EditorProjectError> {
    let v_idx = usize::from(vertex_index);
    match vertices {
        VertexVertices2D::Local(points) => {
            if v_idx >= points.len() {
                return Err(invalid_edit(format!(
                    "FFD vertex index {v_idx} exceeds local vertex count {}",
                    points.len()
                )));
            }
            let bone_aff = pose_at_key
                .bone_world_affine(slot_bone)
                .ok_or_else(|| invalid_edit(format!("slot bone {slot_bone} is out of range")))?;
            if bone_aff.matrix2.determinant().abs() <= DET_EPSILON {
                return Err(invalid_edit(format!("slot bone {slot_bone} transform is singular")));
            }
            let bone_delta = bone_aff.matrix2.inverse() * skel_delta;
            Ok((points.len(), vec![(v_idx, bone_delta)]))
        }
        VertexVertices2D::Weighted {
            influences,
            bind_positions,
        } => {
            if v_idx >= influences.vertex_count() {
                return Err(invalid_edit(format!(
                    "FFD vertex index {v_idx} exceeds weighted vertex count {}",
                    influences.vertex_count()
                )));
            }
            let mut cursor = 0usize;
            for prev in 0..v_idx {
                cursor += influences.vertex(prev).map_or(0, <[acacia_core::SkinInfluence]>::len);
            }
            let slice = influences
                .vertex(v_idx)
                .ok_or_else(|| invalid_edit("missing weighted vertex influence slice"))?;
            let mut out = Vec::with_capacity(slice.len());
            for (k, inf) in slice.iter().enumerate() {
                let bone_aff = pose_at_key
                    .bone_world_affine(inf.joint)
                    .ok_or_else(|| invalid_edit(format!("influence bone {} is out of range", inf.joint)))?;
                if bone_aff.matrix2.determinant().abs() <= DET_EPSILON {
                    return Err(invalid_edit(format!(
                        "influence bone {} transform is singular",
                        inf.joint
                    )));
                }
                let bone_delta = bone_aff.matrix2.inverse() * skel_delta;
                out.push((cursor + k, bone_delta));
            }
            Ok((bind_positions.len(), out))
        }
    }
}

fn clamp_key_bezier_time_handles(key_tbl: &mut Table, t0: f32, t1: f32) {
    let Some(arr) = key_tbl.get_mut("curve").and_then(Item::as_array_mut) else {
        return;
    };
    if arr.len() != 4 {
        return;
    }
    let lo = f64::from(t0);
    let hi = f64::from(t1);
    for idx in [0usize, 2usize] {
        if let Some(val) = arr.get(idx).and_then(read_toml_value_f64) {
            arr.replace(idx, val.clamp(lo, hi));
        }
    }
}

fn unpack_deform_key_dense(key_tbl: &Table, bind_entry_count: usize) -> Vec<Vec2> {
    let offset = key_tbl
        .get("offset")
        .and_then(Item::as_integer)
        .and_then(|o| usize::try_from(o).ok())
        .unwrap_or(0);
    let mut dense = vec![Vec2::ZERO; bind_entry_count];
    if let Some(deltas) = key_tbl.get("deltas").and_then(Item::as_array) {
        for (i, pair) in deltas.iter().enumerate() {
            let Some(dst) = dense.get_mut(offset + i) else {
                break;
            };
            if let Some(arr) = pair.as_array()
                && arr.len() == 2
            {
                let dx = arr.get(0).and_then(read_toml_value_f64).unwrap_or(0.0) as f32;
                let dy = arr.get(1).and_then(read_toml_value_f64).unwrap_or(0.0) as f32;
                *dst = Vec2::new(dx, dy);
            }
        }
    }
    dense
}

fn write_dense_to_key_table(key_tbl: &mut Table, dense: &[Vec2]) {
    let mut arr = Array::new();
    for &d in dense {
        arr.push(float_pair_value(d));
    }
    key_tbl["offset"] = toml_edit::value(0i64);
    key_tbl["deltas"] = Item::Value(Value::Array(arr));
}

pub(crate) fn upsert_deform_vertex_delta(
    doc: &mut DocumentMut,
    slot: u16,
    attachment_name: &str,
    key_time: f32,
    bind_entry_count: usize,
    entry_deltas: &[(usize, Vec2)],
    sampled_at_key_time: Option<&[Vec2]>,
) -> Result<(), EditorProjectError> {
    if bind_entry_count == 0 {
        return Err(invalid_edit("deform target attachment has zero bind entries"));
    }
    let vc_i64 = i64::try_from(bind_entry_count).map_err(|_| invalid_edit("bind_entry_count overflows i64"))?;
    let duration = doc.get("duration").and_then(read_toml_item_f64).unwrap_or(0.0) as f32;
    if key_time > duration + 1e-5 {
        return Err(invalid_edit(format!(
            "FFD key time {key_time} exceeds clip duration {duration}"
        )));
    }
    if doc.get("timelines").is_none() {
        doc["timelines"] = Item::ArrayOfTables(ArrayOfTables::new());
    }
    let timelines = doc["timelines"]
        .as_array_of_tables_mut()
        .ok_or_else(|| invalid_edit("AnimationClip2D.timelines must be an array of tables"))?;

    let existing_tl = timelines.iter().position(|tl| {
        tl.get("kind").and_then(Item::as_str) == Some("deform")
            && tl.get("slot").and_then(Item::as_integer) == Some(i64::from(slot))
            && tl.get("attachment").and_then(Item::as_str) == Some(attachment_name)
    });
    let all_zero_delta = entry_deltas.iter().all(|(_, d)| d.length_squared() <= 1e-12);
    if existing_tl.is_some() && all_zero_delta {
        return Ok(());
    }
    let tl_idx = match existing_tl {
        Some(idx) => {
            let tl = timelines.get(idx).expect("checked index");
            if let Some(existing_vc) = tl.get("vertex_count").and_then(Item::as_integer)
                && existing_vc != vc_i64
            {
                return Err(invalid_edit(format!(
                    "existing deform timeline vertex_count {existing_vc} does not match \
                     attachment bind_entry_count {bind_entry_count}"
                )));
            }
            idx
        }
        None => {
            let mut tl = Table::new();
            tl["kind"] = toml_edit::value("deform");
            tl["slot"] = toml_edit::value(i64::from(slot));
            tl["attachment"] = toml_edit::value(attachment_name);
            tl["vertex_count"] = toml_edit::value(vc_i64);
            tl["keys"] = Item::ArrayOfTables(ArrayOfTables::new());
            let idx = timelines.len();
            timelines.push(tl);
            idx
        }
    };

    let tl = timelines.get_mut(tl_idx).expect("checked index");
    tl["vertex_count"] = toml_edit::value(vc_i64);
    if tl.get("keys").is_none() {
        tl["keys"] = Item::ArrayOfTables(ArrayOfTables::new());
    }
    let keys = tl["keys"]
        .as_array_of_tables_mut()
        .ok_or_else(|| invalid_edit("deform timeline keys must be an array of tables"))?;

    let existing_key_idx = keys.iter().position(|k| {
        k.get("time")
            .and_then(read_toml_item_f64)
            .is_some_and(|t| (t as f32 - key_time).abs() <= 1e-5)
    });
    if let Some(existing_key_idx) = existing_key_idx {
        let key_tbl = keys.get_mut(existing_key_idx).expect("checked index");
        let mut dense = unpack_deform_key_dense(key_tbl, bind_entry_count);
        for &(entry_idx, delta) in entry_deltas {
            if let Some(slot_out) = dense.get_mut(entry_idx) {
                *slot_out += delta;
            }
        }
        write_dense_to_key_table(key_tbl, &dense);
    } else {
        let mut dense = vec![Vec2::ZERO; bind_entry_count];
        if let Some(sampled) = sampled_at_key_time {
            let copy_len = sampled.len().min(bind_entry_count);
            dense[..copy_len].copy_from_slice(&sampled[..copy_len]);
        }
        for &(entry_idx, delta) in entry_deltas {
            if let Some(slot_out) = dense.get_mut(entry_idx) {
                *slot_out += delta;
            }
        }
        let mut key_tbl = Table::new();
        key_tbl["time"] = toml_edit::value(f64::from(key_time));
        write_dense_to_key_table(&mut key_tbl, &dense);

        let mut tables: Vec<Table> = keys.iter().cloned().collect();
        let insert_idx = tables.partition_point(|k| {
            k.get("time")
                .and_then(read_toml_item_f64)
                .is_some_and(|t| (t as f32) < key_time)
        });
        if insert_idx > 0 {
            let prev = &mut tables[insert_idx - 1];
            if let Some(prev_t) = prev.get("time").and_then(read_toml_item_f64) {
                clamp_key_bezier_time_handles(prev, prev_t as f32, key_time);
            }
        }
        tables.insert(insert_idx, key_tbl);
        let mut rebuilt = ArrayOfTables::new();
        for tbl in tables {
            rebuilt.push(tbl);
        }
        *keys = rebuilt;
    }
    Ok(())
}
