//! Mesh-bake writing, stroke-coalesced vertex weight painting, and FFD vertex
//! stroke keying on `Skin2D`, `Skeleton2D`, and `AnimationClip2D` documents.

use acacia_animation2d::skeleton::MAX_BONE_INFLUENCES_PER_VERTEX_2D;
use acacia_animation2d_import::BakedSpriteMesh2D;
use acacia_core::SkinInfluences;
use acacia_editor::project::EditorProjectError;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use glam::Vec2;
use serde_json::Value as Json;
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, Value};

use super::{
    ANIMATION_CLIP_2D_TYPE, SKELETON_2D_TYPE, SKIN_2D_TYPE, commit_authoring_operation, invalid_edit,
    rewrite_toml_asset_journaled,
};

/// One brush dab inside a coalesced weight-painting stroke.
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

fn float_pair_value(v: Vec2) -> Value {
    let mut arr = Array::new();
    arr.push(f64::from(v.x));
    arr.push(f64::from(v.y));
    Value::Array(arr)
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
    let sprite_ref = sprite_ref.trim().to_owned();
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
                let mut inf_tbl = InlineTable::new();
                inf_tbl.insert("bone", Value::from(i64::from(joint)));
                inf_tbl.insert("position", float_pair_value(pos));
                inf_tbl.insert("weight", Value::from(f64::from(weight)));
                v_arr.push(Value::InlineTable(inf_tbl));
            }
            weighted_rows.push(v_arr);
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

/// Applies an entire coalesced weight-painting stroke (`dabs`) to the mesh
/// attachment `(slot, attachment_name)` in `asset_id`, recording **one** undo
/// entry for the entire pointer stroke.
pub fn paint_skin_2d_weight_stroke(
    session: &mut EditorSession,
    asset_id: &str,
    slot: u16,
    attachment_name: &str,
    target_bone: u16,
    dabs: &[WeightStrokeDab2D],
) -> EditorCommandResult {
    let attachment_name = attachment_name.trim().to_owned();
    let dabs = dabs.to_vec();

    let outcome = session.edit_context().project(|service, state| {
        if dabs.is_empty() {
            return Err(invalid_edit("weight brush stroke contains no dabs"));
        }
        rewrite_toml_asset_journaled(
            service,
            state,
            asset_id,
            &[SKIN_2D_TYPE, SKELETON_2D_TYPE],
            format!("Paint 2D bone {target_bone} weights on '{attachment_name}'"),
            |header, doc| apply_weight_stroke_to_doc(header, doc, slot, &attachment_name, target_bone, &dabs),
        )
    });

    commit_authoring_operation(session, outcome, "Paint 2D weights failed")
}

fn apply_weight_stroke_to_doc(
    header: &str,
    doc: &mut DocumentMut,
    slot: u16,
    attachment_name: &str,
    target_bone: u16,
    dabs: &[WeightStrokeDab2D],
) -> Result<(), EditorProjectError> {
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

    // Upgrade `local` mesh vertices to `weighted` bound to bone 0 on first paint.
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
            let x = arr.get(0).and_then(Value::as_float).unwrap_or(0.0) as f32;
            let y = arr.get(1).and_then(Value::as_float).unwrap_or(0.0) as f32;
            let mut row = Array::new();
            let mut inf = InlineTable::new();
            inf.insert("bone", Value::from(0i64));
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
                .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
                .unwrap_or(0.0) as f32;
            let py = pos_arr
                .get(1)
                .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
                .unwrap_or(0.0) as f32;
            let w = tbl
                .get("weight")
                .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
                .unwrap_or(0.0) as f32;
            parsed.push((bone, Vec2::new(px, py), w.max(0.0)));
        }
        if parsed.is_empty() {
            continue;
        }
        // Representative vertex position from its primary bind position for brush falloff.
        let rep_pos = parsed[0].1;
        let mut total_delta = 0.0_f32;
        for dab in dabs {
            let dist = rep_pos.distance(dab.position);
            if dist <= dab.radius {
                let falloff = 1.0 - (dist / dab.radius);
                total_delta += dab.strength * falloff;
            }
        }
        if total_delta.abs() <= 1e-6 {
            continue;
        }

        if let Some(existing) = parsed.iter_mut().find(|(b, _, _)| *b == target_bone) {
            existing.2 = (existing.2 + total_delta).clamp(0.0, 10.0);
        } else if total_delta > 0.0 {
            parsed.push((target_bone, rep_pos, total_delta.clamp(0.0, 10.0)));
        }

        parsed.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        parsed.truncate(MAX_BONE_INFLUENCES_PER_VERTEX_2D);
        parsed.retain(|(_, _, w)| *w > 1e-5);
        if parsed.is_empty() {
            parsed.push((target_bone, rep_pos, 1.0));
        }
        let sum: f32 = parsed.iter().map(|(_, _, w)| *w).sum();
        let inv_sum = if sum > 0.0 { 1.0 / sum } else { 1.0 };

        let mut rebuilt = Array::new();
        for (bone, pos, w) in parsed {
            let mut tbl = InlineTable::new();
            tbl.insert("bone", Value::from(i64::from(bone)));
            tbl.insert("position", float_pair_value(pos));
            tbl.insert("weight", Value::from(f64::from(w * inv_sum)));
            rebuilt.push(Value::InlineTable(tbl));
        }
        *v_val = Value::Array(rebuilt);
    }
    Ok(())
}

/// Applies one coalesced FFD vertex drag delta onto `AnimationClip2D` at
/// `(slot, attachment_name, key_time, vertex_index)`, recording **one** undo
/// step for the entire drag stroke.
pub fn apply_ffd_vertex_stroke_to_clip_2d(
    session: &mut EditorSession,
    clip_asset_id: &str,
    slot: u16,
    attachment_name: &str,
    key_time: f32,
    vertex_index: u16,
    delta: Vec2,
) -> EditorCommandResult {
    let attachment_name = attachment_name.trim().to_owned();
    let outcome = session.edit_context().project(|service, state| {
        if !key_time.is_finite() || key_time < 0.0 || !delta.is_finite() {
            return Err(invalid_edit("FFD key_time (>= 0) and delta must be finite"));
        }
        rewrite_toml_asset_journaled(
            service,
            state,
            clip_asset_id,
            &[ANIMATION_CLIP_2D_TYPE],
            format!("Edit 2D FFD vertex {vertex_index} on '{attachment_name}'"),
            |_, doc| upsert_deform_vertex_delta(doc, slot, &attachment_name, key_time, vertex_index, delta),
        )
    });
    commit_authoring_operation(session, outcome, "Edit 2D FFD vertex failed")
}

pub(crate) fn upsert_deform_vertex_delta(
    doc: &mut DocumentMut,
    slot: u16,
    attachment_name: &str,
    key_time: f32,
    vertex_index: u16,
    delta: Vec2,
) -> Result<(), EditorProjectError> {
    let duration = doc
        .get("duration")
        .and_then(|d| d.as_float().or_else(|| d.as_integer().map(|v| v as f64)))
        .unwrap_or(0.0) as f32;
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
    let tl_idx = match existing_tl {
        Some(idx) => idx,
        None => {
            let mut tl = Table::new();
            tl["kind"] = toml_edit::value("deform");
            tl["slot"] = toml_edit::value(i64::from(slot));
            tl["attachment"] = toml_edit::value(attachment_name);
            tl["keys"] = Item::ArrayOfTables(ArrayOfTables::new());
            let idx = timelines.len();
            timelines.push(tl);
            idx
        }
    };

    let tl = timelines.get_mut(tl_idx).expect("checked index");
    if tl.get("keys").is_none() {
        tl["keys"] = Item::ArrayOfTables(ArrayOfTables::new());
    }
    let keys = tl["keys"]
        .as_array_of_tables_mut()
        .ok_or_else(|| invalid_edit("deform timeline keys must be an array of tables"))?;

    let v_usize = usize::from(vertex_index);
    let existing_key_idx = keys.iter().position(|k| {
        k.get("time")
            .and_then(|t| t.as_float().or_else(|| t.as_integer().map(|v| v as f64)))
            .is_some_and(|t| (t as f32 - key_time).abs() <= 1e-5)
    });
    if let Some(existing_key_idx) = existing_key_idx {
        let key_tbl = keys.get_mut(existing_key_idx).expect("checked index");
        let offset = key_tbl
            .get("offset")
            .and_then(Item::as_integer)
            .and_then(|o| usize::try_from(o).ok())
            .unwrap_or(0);
        let mut dense: Vec<Vec2> = Vec::new();
        if let Some(deltas) = key_tbl.get("deltas").and_then(Item::as_array) {
            dense.resize(offset + deltas.len(), Vec2::ZERO);
            for (i, pair) in deltas.iter().enumerate() {
                if let Some(arr) = pair.as_array()
                    && arr.len() == 2
                {
                    let dx = arr
                        .get(0)
                        .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|n| n as f64)))
                        .unwrap_or(0.0) as f32;
                    let dy = arr
                        .get(1)
                        .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|n| n as f64)))
                        .unwrap_or(0.0) as f32;
                    dense[offset + i] = Vec2::new(dx, dy);
                }
            }
        }
        if dense.len() <= v_usize {
            dense.resize(v_usize + 1, Vec2::ZERO);
        }
        dense[v_usize] += delta;
        let mut arr = Array::new();
        for d in dense {
            arr.push(float_pair_value(d));
        }
        key_tbl["offset"] = toml_edit::value(0i64);
        key_tbl["deltas"] = Item::Value(Value::Array(arr));
    } else {
        let mut key_tbl = Table::new();
        key_tbl["time"] = toml_edit::value(f64::from(key_time));
        key_tbl["offset"] = toml_edit::value(i64::from(vertex_index));
        let mut arr = Array::new();
        arr.push(float_pair_value(delta));
        key_tbl["deltas"] = Item::Value(Value::Array(arr));
        keys.push(key_tbl);
    }
    Ok(())
}
