//! Spine 4.2 `.json` skeleton, skin, attachment, event, and animation parser.

mod timelines;

use std::collections::BTreeMap;

use acacia_animation2d::skeleton::{
    BoneInheritMode, MAX_ATTACHMENT_INDICES_2D, MAX_ATTACHMENT_VERTICES_2D, MAX_BONES_2D, MAX_CONSTRAINTS_2D,
    MAX_SEQUENCE_FRAMES_2D, MAX_SKINS_2D, MAX_SLOTS_2D, PathPositionMode, PathRotateMode, PathSpacingMode,
    SlotBlendMode,
};
use serde_json::{Map, Value};

use crate::model::{
    MAX_SEQUENCE_DIGITS, SpineAttachment, SpineBone, SpineData, SpineEventData, SpineFormatError, SpineHeader,
    SpineIKConstraint, SpinePathConstraint, SpinePhysicsConstraint, SpineSequence, SpineSkin, SpineSkinAttachment,
    SpineSlot, SpineTransformConstraint, SpineVertexWeight, SpineVertices, parse_hex_rgb, parse_hex_rgba,
    validate_spine_version,
};

pub(crate) struct NameTables {
    pub bones: BTreeMap<String, usize>,
    pub slots: BTreeMap<String, usize>,
    pub ik: BTreeMap<String, usize>,
    pub transform: BTreeMap<String, usize>,
    pub path: BTreeMap<String, usize>,
    pub physics: BTreeMap<String, usize>,
    pub events: BTreeMap<String, usize>,
}

/// Parses a Spine 4.2 `.json` document into [`SpineData`].
pub fn parse_spine_json(text: &str) -> Result<SpineData, SpineFormatError> {
    let root: Value = serde_json::from_str(text).map_err(|err| SpineFormatError::JsonSyntax {
        detail: err.to_string(),
    })?;
    let obj = root.as_object().ok_or_else(|| SpineFormatError::JsonSyntax {
        detail: "root JSON value must be an object".to_owned(),
    })?;

    let header = parse_header(obj)?;
    validate_spine_version(&header.spine_version)?;

    let (bones, bone_map) = parse_bones(obj)?;
    let (slots, slot_map) = parse_slots(obj, &bone_map)?;
    let (ik_constraints, ik_map) = parse_ik_constraints(obj, &bone_map)?;
    let (transform_constraints, transform_map) = parse_transform_constraints(obj, &bone_map)?;
    let (path_constraints, path_map) = parse_path_constraints(obj, &bone_map, &slot_map)?;
    let (physics_constraints, physics_map) = parse_physics_constraints(obj, &bone_map)?;

    let total_constraints =
        ik_constraints.len() + transform_constraints.len() + path_constraints.len() + physics_constraints.len();
    if total_constraints > MAX_CONSTRAINTS_2D {
        return Err(SpineFormatError::CountLimitExceeded {
            kind: "constraints",
            count: total_constraints,
            limit: MAX_CONSTRAINTS_2D,
        });
    }

    let (events, event_map) = parse_events(obj)?;
    let tables = NameTables {
        bones: bone_map,
        slots: slot_map,
        ik: ik_map,
        transform: transform_map,
        path: path_map,
        physics: physics_map,
        events: event_map,
    };

    let skins = parse_skins(obj, &tables, bones.len())?;
    let animations = timelines::parse_animations(obj, &tables, &events)?;

    Ok(SpineData {
        header,
        bones,
        slots,
        ik_constraints,
        transform_constraints,
        path_constraints,
        physics_constraints,
        skins,
        events,
        animations,
    })
}

fn parse_header(root: &Map<String, Value>) -> Result<SpineHeader, SpineFormatError> {
    let Some(skel) = root.get("skeleton").and_then(Value::as_object) else {
        return Ok(SpineHeader {
            reference_scale: 100.0,
            fps: 30.0,
            ..SpineHeader::default()
        });
    };
    Ok(SpineHeader {
        hash: opt_str(skel, "hash").unwrap_or_default().to_owned(),
        spine_version: opt_str(skel, "spine").unwrap_or_default().to_owned(),
        x: opt_f32(skel, "x", 0.0)?,
        y: opt_f32(skel, "y", 0.0)?,
        width: opt_f32(skel, "width", 0.0)?,
        height: opt_f32(skel, "height", 0.0)?,
        reference_scale: opt_f32(skel, "referenceScale", 100.0)?,
        fps: opt_f32(skel, "fps", 30.0)?,
        images: opt_str(skel, "images").unwrap_or_default().to_owned(),
        audio: opt_str(skel, "audio").unwrap_or_default().to_owned(),
    })
}

fn parse_bones(root: &Map<String, Value>) -> Result<(Vec<SpineBone>, BTreeMap<String, usize>), SpineFormatError> {
    let Some(arr) = root.get("bones").and_then(Value::as_array) else {
        return Ok((Vec::new(), BTreeMap::new()));
    };
    if arr.len() > MAX_BONES_2D {
        return Err(SpineFormatError::CountLimitExceeded {
            kind: "bones",
            count: arr.len(),
            limit: MAX_BONES_2D,
        });
    }
    let mut bones = Vec::with_capacity(arr.len());
    let mut map = BTreeMap::new();
    for item in arr {
        let obj = require_obj(item, "bone")?;
        let name = require_str(obj, "name", "bone")?.to_owned();
        let parent = match opt_str(obj, "parent") {
            Some(parent_name) => Some(lookup(&map, parent_name, "bone")?),
            None => None,
        };
        let inherit_str = opt_str(obj, "inherit").or_else(|| opt_str(obj, "transform"));
        let inherit = parse_inherit_mode(inherit_str)?;
        let idx = bones.len();
        map.insert(name.clone(), idx);
        bones.push(SpineBone {
            name,
            parent,
            length: opt_f32(obj, "length", 0.0)?,
            x: opt_f32(obj, "x", 0.0)?,
            y: opt_f32(obj, "y", 0.0)?,
            rotation: opt_f32(obj, "rotation", 0.0)?,
            scale_x: opt_f32(obj, "scaleX", 1.0)?,
            scale_y: opt_f32(obj, "scaleY", 1.0)?,
            shear_x: opt_f32(obj, "shearX", 0.0)?,
            shear_y: opt_f32(obj, "shearY", 0.0)?,
            inherit,
            skin_required: opt_bool(obj, "skin", false),
        });
    }
    Ok((bones, map))
}

fn parse_slots(
    root: &Map<String, Value>,
    bone_map: &BTreeMap<String, usize>,
) -> Result<(Vec<SpineSlot>, BTreeMap<String, usize>), SpineFormatError> {
    let Some(arr) = root.get("slots").and_then(Value::as_array) else {
        return Ok((Vec::new(), BTreeMap::new()));
    };
    if arr.len() > MAX_SLOTS_2D {
        return Err(SpineFormatError::CountLimitExceeded {
            kind: "slots",
            count: arr.len(),
            limit: MAX_SLOTS_2D,
        });
    }
    let mut slots = Vec::with_capacity(arr.len());
    let mut map = BTreeMap::new();
    for item in arr {
        let obj = require_obj(item, "slot")?;
        let name = require_str(obj, "name", "slot")?.to_owned();
        let bone_name = require_str(obj, "bone", "slot")?;
        let bone = lookup(bone_map, bone_name, "bone")?;
        let color = match opt_str(obj, "color") {
            Some(hex) => parse_hex_rgba(hex, "slot.color")?,
            None => [1.0, 1.0, 1.0, 1.0],
        };
        let dark_color = match opt_str(obj, "dark") {
            Some(hex) => Some(parse_hex_rgb(hex, "slot.dark")?),
            None => None,
        };
        let attachment = opt_str(obj, "attachment").map(str::to_owned);
        let blend_mode = parse_blend_mode(opt_str(obj, "blend"))?;
        let idx = slots.len();
        map.insert(name.clone(), idx);
        slots.push(SpineSlot {
            name,
            bone,
            color,
            dark_color,
            attachment,
            blend_mode,
        });
    }
    Ok((slots, map))
}

fn parse_ik_constraints(
    root: &Map<String, Value>,
    bone_map: &BTreeMap<String, usize>,
) -> Result<(Vec<SpineIKConstraint>, BTreeMap<String, usize>), SpineFormatError> {
    let Some(arr) = root.get("ik").and_then(Value::as_array) else {
        return Ok((Vec::new(), BTreeMap::new()));
    };
    let mut out = Vec::with_capacity(arr.len());
    let mut map = BTreeMap::new();
    for item in arr {
        let obj = require_obj(item, "ik constraint")?;
        let name = require_str(obj, "name", "ik constraint")?.to_owned();
        let bones = parse_name_list(obj, "bones", bone_map, "bone")?;
        let target = lookup(bone_map, require_str(obj, "target", "ik constraint")?, "bone")?;
        let bend_positive = opt_bool(obj, "bendPositive", true);
        let idx = out.len();
        map.insert(name.clone(), idx);
        out.push(SpineIKConstraint {
            name,
            order: opt_u32(obj, "order", 0),
            skin_required: opt_bool(obj, "skin", false),
            bones,
            target,
            mix: opt_f32(obj, "mix", 1.0)?,
            softness: opt_f32(obj, "softness", 0.0)?,
            bend_direction: if bend_positive { 1 } else { -1 },
            compress: opt_bool(obj, "compress", false),
            stretch: opt_bool(obj, "stretch", false),
            uniform: opt_bool(obj, "uniform", false),
        });
    }
    Ok((out, map))
}

fn parse_transform_constraints(
    root: &Map<String, Value>,
    bone_map: &BTreeMap<String, usize>,
) -> Result<(Vec<SpineTransformConstraint>, BTreeMap<String, usize>), SpineFormatError> {
    let Some(arr) = root.get("transform").and_then(Value::as_array) else {
        return Ok((Vec::new(), BTreeMap::new()));
    };
    let mut out = Vec::with_capacity(arr.len());
    let mut map = BTreeMap::new();
    for item in arr {
        let obj = require_obj(item, "transform constraint")?;
        let name = require_str(obj, "name", "transform constraint")?.to_owned();
        let bones = parse_name_list(obj, "bones", bone_map, "bone")?;
        let target = lookup(bone_map, require_str(obj, "target", "transform constraint")?, "bone")?;
        let mix_x = opt_f32(obj, "mixX", 1.0)?;
        let mix_scale_x = opt_f32(obj, "mixScaleX", 1.0)?;
        let idx = out.len();
        map.insert(name.clone(), idx);
        out.push(SpineTransformConstraint {
            name,
            order: opt_u32(obj, "order", 0),
            skin_required: opt_bool(obj, "skin", false),
            bones,
            target,
            rotation: opt_f32(obj, "rotation", 0.0)?,
            x: opt_f32(obj, "x", 0.0)?,
            y: opt_f32(obj, "y", 0.0)?,
            scale_x: opt_f32(obj, "scaleX", 0.0)?,
            scale_y: opt_f32(obj, "scaleY", 0.0)?,
            shear_y: opt_f32(obj, "shearY", 0.0)?,
            mix_rotate: opt_f32(obj, "mixRotate", 1.0)?,
            mix_x,
            mix_y: opt_f32(obj, "mixY", mix_x)?,
            mix_scale_x,
            mix_scale_y: opt_f32(obj, "mixScaleY", mix_scale_x)?,
            mix_shear_y: opt_f32(obj, "mixShearY", 1.0)?,
            local: opt_bool(obj, "local", false),
            relative: opt_bool(obj, "relative", false),
        });
    }
    Ok((out, map))
}

fn parse_path_constraints(
    root: &Map<String, Value>,
    bone_map: &BTreeMap<String, usize>,
    slot_map: &BTreeMap<String, usize>,
) -> Result<(Vec<SpinePathConstraint>, BTreeMap<String, usize>), SpineFormatError> {
    let Some(arr) = root.get("path").and_then(Value::as_array) else {
        return Ok((Vec::new(), BTreeMap::new()));
    };
    let mut out = Vec::with_capacity(arr.len());
    let mut map = BTreeMap::new();
    for item in arr {
        let obj = require_obj(item, "path constraint")?;
        let name = require_str(obj, "name", "path constraint")?.to_owned();
        let bones = parse_name_list(obj, "bones", bone_map, "bone")?;
        let target_slot = lookup(slot_map, require_str(obj, "target", "path constraint")?, "slot")?;
        let mix_x = opt_f32(obj, "mixX", 1.0)?;
        let idx = out.len();
        map.insert(name.clone(), idx);
        out.push(SpinePathConstraint {
            name,
            order: opt_u32(obj, "order", 0),
            skin_required: opt_bool(obj, "skin", false),
            bones,
            target_slot,
            position_mode: parse_path_position_mode(opt_str(obj, "positionMode"))?,
            spacing_mode: parse_path_spacing_mode(opt_str(obj, "spacingMode"))?,
            rotate_mode: parse_path_rotate_mode(opt_str(obj, "rotateMode"))?,
            offset_rotation: opt_f32(obj, "rotation", 0.0)?,
            position: opt_f32(obj, "position", 0.0)?,
            spacing: opt_f32(obj, "spacing", 0.0)?,
            mix_rotate: opt_f32(obj, "mixRotate", 1.0)?,
            mix_x,
            mix_y: opt_f32(obj, "mixY", mix_x)?,
        });
    }
    Ok((out, map))
}

fn parse_physics_constraints(
    root: &Map<String, Value>,
    bone_map: &BTreeMap<String, usize>,
) -> Result<(Vec<SpinePhysicsConstraint>, BTreeMap<String, usize>), SpineFormatError> {
    let Some(arr) = root.get("physics").and_then(Value::as_array) else {
        return Ok((Vec::new(), BTreeMap::new()));
    };
    let mut out = Vec::with_capacity(arr.len());
    let mut map = BTreeMap::new();
    for item in arr {
        let obj = require_obj(item, "physics constraint")?;
        let name = require_str(obj, "name", "physics constraint")?.to_owned();
        let bone = lookup(bone_map, require_str(obj, "bone", "physics constraint")?, "bone")?;
        let fps = opt_f32(obj, "fps", 60.0)?.max(1.0);
        let mass_inverse = if obj.contains_key("massInverse") {
            opt_f32(obj, "massInverse", 1.0)?
        } else {
            let mass = opt_f32(obj, "mass", 1.0)?;
            if mass > 0.0 { 1.0 / mass } else { 1.0 }
        };
        let idx = out.len();
        map.insert(name.clone(), idx);
        out.push(SpinePhysicsConstraint {
            name,
            order: opt_u32(obj, "order", 0),
            skin_required: opt_bool(obj, "skin", false),
            bone,
            x: opt_f32(obj, "x", 0.0)?,
            y: opt_f32(obj, "y", 0.0)?,
            rotate: opt_f32(obj, "rotate", 0.0)?,
            scale_x: opt_f32(obj, "scaleX", 0.0)?,
            shear_x: opt_f32(obj, "shearX", 0.0)?,
            limit: opt_f32(obj, "limit", 5000.0)?,
            step: 1.0 / fps,
            inertia: opt_f32(obj, "inertia", 1.0)?,
            strength: opt_f32(obj, "strength", 100.0)?,
            damping: opt_f32(obj, "damping", 1.0)?,
            mass_inverse,
            wind: opt_f32(obj, "wind", 0.0)?,
            gravity: opt_f32(obj, "gravity", 0.0)?,
            mix: opt_f32(obj, "mix", 1.0)?,
            x_global: opt_bool(obj, "xGlobal", false),
            y_global: opt_bool(obj, "yGlobal", false),
            rotate_global: opt_bool(obj, "rotateGlobal", false),
            scale_x_global: opt_bool(obj, "scaleXGlobal", false),
            shear_x_global: opt_bool(obj, "shearXGlobal", false),
            wind_global: opt_bool(obj, "windGlobal", false),
            gravity_global: opt_bool(obj, "gravityGlobal", false),
            mix_global: opt_bool(obj, "mixGlobal", false),
        });
    }
    Ok((out, map))
}

fn parse_events(root: &Map<String, Value>) -> Result<(Vec<SpineEventData>, BTreeMap<String, usize>), SpineFormatError> {
    let Some(obj) = root.get("events").and_then(Value::as_object) else {
        return Ok((Vec::new(), BTreeMap::new()));
    };
    let mut out = Vec::with_capacity(obj.len());
    let mut map = BTreeMap::new();
    for (name, val) in obj {
        let entry = require_obj(val, "event")?;
        let idx = out.len();
        map.insert(name.clone(), idx);
        out.push(SpineEventData {
            name: name.clone(),
            int_value: opt_i32(entry, "int", 0),
            float_value: opt_f32(entry, "float", 0.0)?,
            string_value: opt_str(entry, "string").unwrap_or_default().to_owned(),
            audio_path: opt_str(entry, "audio").unwrap_or_default().to_owned(),
            volume: opt_f32(entry, "volume", 1.0)?,
            balance: opt_f32(entry, "balance", 0.0)?,
        });
    }
    Ok((out, map))
}

fn parse_skins(
    root: &Map<String, Value>,
    tables: &NameTables,
    bone_count: usize,
) -> Result<Vec<SpineSkin>, SpineFormatError> {
    let Some(skins_val) = root.get("skins") else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    if let Some(arr) = skins_val.as_array() {
        if arr.len() > MAX_SKINS_2D {
            return Err(SpineFormatError::CountLimitExceeded {
                kind: "skins",
                count: arr.len(),
                limit: MAX_SKINS_2D,
            });
        }
        for item in arr {
            let obj = require_obj(item, "skin")?;
            let name = require_str(obj, "name", "skin")?.to_owned();
            let bones = parse_opt_name_list(obj, "bones", &tables.bones, "bone")?;
            let ik_constraints = parse_opt_name_list(obj, "ik", &tables.ik, "ik constraint")?;
            let transform_constraints =
                parse_opt_name_list(obj, "transform", &tables.transform, "transform constraint")?;
            let path_constraints = parse_opt_name_list(obj, "path", &tables.path, "path constraint")?;
            let physics_constraints = parse_opt_name_list(obj, "physics", &tables.physics, "physics constraint")?;
            let attachments = match obj.get("attachments").and_then(Value::as_object) {
                Some(map) => parse_skin_attachments(map, tables, bone_count)?,
                None => Vec::new(),
            };
            out.push(SpineSkin {
                name,
                bones,
                ik_constraints,
                transform_constraints,
                path_constraints,
                physics_constraints,
                attachments,
            });
        }
    } else if let Some(map) = skins_val.as_object() {
        if map.len() > MAX_SKINS_2D {
            return Err(SpineFormatError::CountLimitExceeded {
                kind: "skins",
                count: map.len(),
                limit: MAX_SKINS_2D,
            });
        }
        for (name, val) in map {
            let att_map = require_obj(val, "skin attachments")?;
            let attachments = parse_skin_attachments(att_map, tables, bone_count)?;
            out.push(SpineSkin {
                name: name.clone(),
                bones: Vec::new(),
                ik_constraints: Vec::new(),
                transform_constraints: Vec::new(),
                path_constraints: Vec::new(),
                physics_constraints: Vec::new(),
                attachments,
            });
        }
    }
    Ok(out)
}

fn parse_skin_attachments(
    slot_entries: &Map<String, Value>,
    tables: &NameTables,
    bone_count: usize,
) -> Result<Vec<SpineSkinAttachment>, SpineFormatError> {
    let mut out = Vec::new();
    for (slot_name, slot_val) in slot_entries {
        let slot = lookup(&tables.slots, slot_name, "slot")?;
        let att_map = require_obj(slot_val, "slot attachments")?;
        for (att_name, att_val) in att_map {
            let obj = require_obj(att_val, "attachment")?;
            let attachment = parse_attachment(att_name, obj, tables, bone_count)?;
            out.push(SpineSkinAttachment {
                slot,
                name: att_name.clone(),
                attachment,
            });
        }
    }
    Ok(out)
}

fn parse_attachment(
    key_name: &str,
    obj: &Map<String, Value>,
    tables: &NameTables,
    bone_count: usize,
) -> Result<SpineAttachment, SpineFormatError> {
    let kind = opt_str(obj, "type").unwrap_or("region");
    let path = opt_str(obj, "path")
        .or_else(|| opt_str(obj, "name"))
        .unwrap_or(key_name)
        .to_owned();
    let color = match opt_str(obj, "color") {
        Some(hex) => parse_hex_rgba(hex, "attachment.color")?,
        None => [1.0, 1.0, 1.0, 1.0],
    };
    let sequence = parse_sequence(obj)?;

    match kind {
        "region" => Ok(SpineAttachment::Region {
            path,
            x: opt_f32(obj, "x", 0.0)?,
            y: opt_f32(obj, "y", 0.0)?,
            scale_x: opt_f32(obj, "scaleX", 1.0)?,
            scale_y: opt_f32(obj, "scaleY", 1.0)?,
            rotation: opt_f32(obj, "rotation", 0.0)?,
            width: opt_f32(obj, "width", 0.0)?,
            height: opt_f32(obj, "height", 0.0)?,
            color,
            sequence,
        }),
        "mesh" => {
            let raw_uvs = parse_f32_array(obj, "uvs")?;
            if raw_uvs.len() < 6 || !raw_uvs.len().is_multiple_of(2) {
                return Err(SpineFormatError::InvalidGeometry {
                    context: "mesh.uvs",
                    detail: "must hold an even number of >= 6 UV coordinates".to_owned(),
                });
            }
            let vertex_count = raw_uvs.len() / 2;
            if vertex_count > MAX_ATTACHMENT_VERTICES_2D {
                return Err(SpineFormatError::CountLimitExceeded {
                    kind: "mesh vertices",
                    count: vertex_count,
                    limit: MAX_ATTACHMENT_VERTICES_2D,
                });
            }
            let uvs: Vec<[f32; 2]> = raw_uvs.as_chunks::<2>().0.to_vec();
            let raw_verts = parse_f32_array(obj, "vertices")?;
            let vertices = decode_spine_vertices(&raw_verts, vertex_count, bone_count, "mesh.vertices")?;
            let raw_tris = parse_u16_array(obj, "triangles")?;
            if raw_tris.len() > MAX_ATTACHMENT_INDICES_2D {
                return Err(SpineFormatError::CountLimitExceeded {
                    kind: "mesh indices",
                    count: raw_tris.len(),
                    limit: MAX_ATTACHMENT_INDICES_2D,
                });
            }
            let hull = opt_u32(obj, "hull", 0) as usize;
            if hull > vertex_count {
                return Err(SpineFormatError::InvalidGeometry {
                    context: "mesh.hull",
                    detail: format!("hull vertex count {hull} exceeds mesh vertex count {vertex_count}"),
                });
            }
            let hull_length = hull as u16;
            Ok(SpineAttachment::Mesh {
                path,
                uvs,
                vertices,
                triangles: raw_tris,
                hull_length,
                color,
                sequence,
            })
        }
        "linkedmesh" => {
            let parent = require_str(obj, "parent", "linkedmesh")?.to_owned();
            let skin = opt_str(obj, "skin").map(str::to_owned);
            let timelines = opt_bool(obj, "timelines", true);
            Ok(SpineAttachment::LinkedMesh {
                path,
                skin,
                parent,
                timelines,
                color,
                sequence,
            })
        }
        "boundingbox" => {
            let vertex_count = opt_u32(obj, "vertexCount", 0) as usize;
            let raw_verts = parse_f32_array(obj, "vertices")?;
            let vcount = if vertex_count > 0 {
                vertex_count
            } else {
                raw_verts.len() / 2
            };
            let vertices = decode_spine_vertices(&raw_verts, vcount, bone_count, "boundingbox.vertices")?;
            Ok(SpineAttachment::BoundingBox { vertices })
        }
        "path" => {
            let vertex_count = opt_u32(obj, "vertexCount", 0) as usize;
            let raw_verts = parse_f32_array(obj, "vertices")?;
            let vcount = if vertex_count > 0 {
                vertex_count
            } else {
                raw_verts.len() / 2
            };
            let vertices = decode_spine_vertices(&raw_verts, vcount, bone_count, "path.vertices")?;
            let lengths = parse_f32_array(obj, "lengths")?;
            Ok(SpineAttachment::Path {
                vertices,
                lengths,
                closed: opt_bool(obj, "closed", false),
                constant_speed: opt_bool(obj, "constantSpeed", true),
            })
        }
        "point" => Ok(SpineAttachment::Point {
            x: opt_f32(obj, "x", 0.0)?,
            y: opt_f32(obj, "y", 0.0)?,
            rotation: opt_f32(obj, "rotation", 0.0)?,
        }),
        "clipping" => {
            let end_slot = match opt_str(obj, "end") {
                Some(name) => Some(lookup(&tables.slots, name, "slot")?),
                None => None,
            };
            let vertex_count = opt_u32(obj, "vertexCount", 0) as usize;
            let raw_verts = parse_f32_array(obj, "vertices")?;
            let vcount = if vertex_count > 0 {
                vertex_count
            } else {
                raw_verts.len() / 2
            };
            let vertices = decode_spine_vertices(&raw_verts, vcount, bone_count, "clipping.vertices")?;
            Ok(SpineAttachment::Clipping { end_slot, vertices })
        }
        other => Err(SpineFormatError::UnknownReference {
            kind: "attachment type",
            name: other.to_owned(),
        }),
    }
}

fn parse_sequence(obj: &Map<String, Value>) -> Result<Option<SpineSequence>, SpineFormatError> {
    let Some(seq) = obj.get("sequence").and_then(Value::as_object) else {
        return Ok(None);
    };
    let count = opt_u32(seq, "count", 0);
    if count == 0 {
        return Err(SpineFormatError::InvalidGeometry {
            context: "sequence.count",
            detail: "sequence count must be > 0".to_owned(),
        });
    }
    if (count as usize) > MAX_SEQUENCE_FRAMES_2D {
        return Err(SpineFormatError::CountLimitExceeded {
            kind: "sequence.count",
            count: count as usize,
            limit: MAX_SEQUENCE_FRAMES_2D,
        });
    }
    let digits = opt_u32(seq, "digits", 0);
    if digits > MAX_SEQUENCE_DIGITS {
        return Err(SpineFormatError::CountLimitExceeded {
            kind: "sequence.digits",
            count: digits as usize,
            limit: MAX_SEQUENCE_DIGITS as usize,
        });
    }
    Ok(Some(SpineSequence {
        count,
        start: opt_u32(seq, "start", 1),
        digits,
        setup_index: opt_u32(seq, "setup", 0),
    }))
}

fn decode_spine_vertices(
    raw: &[f32],
    vertex_count: usize,
    bone_count: usize,
    context: &'static str,
) -> Result<SpineVertices, SpineFormatError> {
    if vertex_count == 0 || vertex_count > MAX_ATTACHMENT_VERTICES_2D {
        return Err(SpineFormatError::CountLimitExceeded {
            kind: context,
            count: vertex_count,
            limit: MAX_ATTACHMENT_VERTICES_2D,
        });
    }
    if raw.len() == vertex_count * 2 {
        let pts = raw.as_chunks::<2>().0.to_vec();
        return Ok(SpineVertices::Unweighted(pts));
    }

    let mut weighted = Vec::with_capacity(vertex_count);
    let mut cursor = 0usize;
    for _ in 0..vertex_count {
        if cursor >= raw.len() {
            return Err(SpineFormatError::InvalidGeometry {
                context,
                detail: "weighted vertex array truncated".to_owned(),
            });
        }
        let raw_count = raw[cursor];
        if !raw_count.is_finite() || raw_count < 1.0 || raw_count > 255.0 {
            return Err(SpineFormatError::InvalidGeometry {
                context,
                detail: format!("invalid bone influence count {raw_count}"),
            });
        }
        let inf_count = raw_count as usize;
        cursor += 1;
        let needed = inf_count.saturating_mul(4);
        if cursor + needed > raw.len() {
            return Err(SpineFormatError::InvalidGeometry {
                context,
                detail: "weighted vertex influence entries truncated".to_owned(),
            });
        }
        let mut list = Vec::with_capacity(inf_count);
        for _ in 0..inf_count {
            let bone_f = raw[cursor];
            let x = raw[cursor + 1];
            let y = raw[cursor + 2];
            let weight = raw[cursor + 3];
            cursor += 4;
            if !bone_f.is_finite() || bone_f < 0.0 || (bone_f as usize) >= bone_count {
                return Err(SpineFormatError::InvalidIndex {
                    kind: "weighted vertex bone",
                    index: bone_f.max(0.0) as usize,
                    count: bone_count,
                });
            }
            list.push(SpineVertexWeight {
                bone: bone_f as usize,
                x,
                y,
                weight,
            });
        }
        weighted.push(list);
    }
    Ok(SpineVertices::Weighted(weighted))
}

pub(crate) fn parse_inherit_mode(raw: Option<&str>) -> Result<BoneInheritMode, SpineFormatError> {
    match raw.unwrap_or("normal") {
        "normal" => Ok(BoneInheritMode::Normal),
        "onlyTranslation" => Ok(BoneInheritMode::OnlyTranslation),
        "noRotationOrReflection" => Ok(BoneInheritMode::NoRotationOrReflection),
        "noScale" => Ok(BoneInheritMode::NoScale),
        "noScaleOrReflection" => Ok(BoneInheritMode::NoScaleOrReflection),
        other => Err(SpineFormatError::UnknownReference {
            kind: "BoneInheritMode",
            name: other.to_owned(),
        }),
    }
}

fn parse_blend_mode(raw: Option<&str>) -> Result<SlotBlendMode, SpineFormatError> {
    match raw.unwrap_or("normal") {
        "normal" => Ok(SlotBlendMode::Normal),
        "additive" => Ok(SlotBlendMode::Additive),
        "multiply" => Ok(SlotBlendMode::Multiply),
        "screen" => Ok(SlotBlendMode::Screen),
        other => Err(SpineFormatError::UnknownReference {
            kind: "SlotBlendMode",
            name: other.to_owned(),
        }),
    }
}

fn parse_path_position_mode(raw: Option<&str>) -> Result<PathPositionMode, SpineFormatError> {
    match raw.unwrap_or("percent") {
        "fixed" => Ok(PathPositionMode::Fixed),
        "percent" => Ok(PathPositionMode::Percent),
        other => Err(SpineFormatError::UnknownReference {
            kind: "PathPositionMode",
            name: other.to_owned(),
        }),
    }
}

fn parse_path_spacing_mode(raw: Option<&str>) -> Result<PathSpacingMode, SpineFormatError> {
    match raw.unwrap_or("length") {
        "length" => Ok(PathSpacingMode::Length),
        "fixed" => Ok(PathSpacingMode::Fixed),
        "percent" => Ok(PathSpacingMode::Percent),
        "proportional" => Ok(PathSpacingMode::Proportional),
        other => Err(SpineFormatError::UnknownReference {
            kind: "PathSpacingMode",
            name: other.to_owned(),
        }),
    }
}

fn parse_path_rotate_mode(raw: Option<&str>) -> Result<PathRotateMode, SpineFormatError> {
    match raw.unwrap_or("tangent") {
        "tangent" => Ok(PathRotateMode::Tangent),
        "chain" => Ok(PathRotateMode::Chain),
        "chainScale" => Ok(PathRotateMode::ChainScale),
        other => Err(SpineFormatError::UnknownReference {
            kind: "PathRotateMode",
            name: other.to_owned(),
        }),
    }
}

pub(crate) fn require_obj<'a>(
    val: &'a Value,
    context: &'static str,
) -> Result<&'a Map<String, Value>, SpineFormatError> {
    val.as_object().ok_or_else(|| SpineFormatError::JsonSyntax {
        detail: format!("expected JSON object for {context}"),
    })
}

pub(crate) fn require_str<'a>(
    obj: &'a Map<String, Value>,
    key: &'static str,
    context: &'static str,
) -> Result<&'a str, SpineFormatError> {
    obj.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| SpineFormatError::JsonSyntax {
            detail: format!("missing string '{key}' in {context}"),
        })
}

pub(crate) fn opt_str<'a>(obj: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    obj.get(key).and_then(Value::as_str)
}

pub(crate) fn opt_bool(obj: &Map<String, Value>, key: &str, default: bool) -> bool {
    obj.get(key).and_then(Value::as_bool).unwrap_or(default)
}

pub(crate) fn opt_u32(obj: &Map<String, Value>, key: &str, default: u32) -> u32 {
    obj.get(key)
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(default)
}

pub(crate) fn opt_i32(obj: &Map<String, Value>, key: &str, default: i32) -> i32 {
    obj.get(key)
        .and_then(Value::as_i64)
        .and_then(|v| i32::try_from(v).ok())
        .unwrap_or(default)
}

pub(crate) fn opt_f32(obj: &Map<String, Value>, key: &'static str, default: f32) -> Result<f32, SpineFormatError> {
    let Some(val) = obj.get(key) else {
        return Ok(default);
    };
    let num = val.as_f64().ok_or_else(|| SpineFormatError::JsonSyntax {
        detail: format!("expected numeric '{key}'"),
    })? as f32;
    if !num.is_finite() {
        return Err(SpineFormatError::NonFiniteNumber { context: key });
    }
    Ok(num)
}

pub(crate) fn lookup(map: &BTreeMap<String, usize>, name: &str, kind: &'static str) -> Result<usize, SpineFormatError> {
    map.get(name)
        .copied()
        .ok_or_else(|| SpineFormatError::UnknownReference {
            kind,
            name: name.to_owned(),
        })
}

fn parse_name_list(
    obj: &Map<String, Value>,
    key: &'static str,
    map: &BTreeMap<String, usize>,
    kind: &'static str,
) -> Result<Vec<usize>, SpineFormatError> {
    let arr = obj
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| SpineFormatError::JsonSyntax {
            detail: format!("missing '{key}' array"),
        })?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let name = item.as_str().ok_or_else(|| SpineFormatError::JsonSyntax {
            detail: format!("expected string entry in '{key}'"),
        })?;
        out.push(lookup(map, name, kind)?);
    }
    Ok(out)
}

fn parse_opt_name_list(
    obj: &Map<String, Value>,
    key: &'static str,
    map: &BTreeMap<String, usize>,
    kind: &'static str,
) -> Result<Vec<usize>, SpineFormatError> {
    if !obj.contains_key(key) {
        return Ok(Vec::new());
    }
    parse_name_list(obj, key, map, kind)
}

pub(crate) fn parse_f32_array(obj: &Map<String, Value>, key: &'static str) -> Result<Vec<f32>, SpineFormatError> {
    let Some(arr) = obj.get(key).and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let num = item.as_f64().ok_or_else(|| SpineFormatError::JsonSyntax {
            detail: format!("expected numeric entry in '{key}'"),
        })? as f32;
        if !num.is_finite() {
            return Err(SpineFormatError::NonFiniteNumber { context: key });
        }
        out.push(num);
    }
    Ok(out)
}

fn parse_u16_array(obj: &Map<String, Value>, key: &'static str) -> Result<Vec<u16>, SpineFormatError> {
    let Some(arr) = obj.get(key).and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let raw = item
            .as_u64()
            .and_then(|v| u16::try_from(v).ok())
            .ok_or_else(|| SpineFormatError::JsonSyntax {
                detail: format!("expected u16 entry in '{key}'"),
            })?;
        out.push(raw);
    }
    Ok(out)
}

#[cfg(test)]
#[path = "tests/json/mod.rs"]
mod tests;
