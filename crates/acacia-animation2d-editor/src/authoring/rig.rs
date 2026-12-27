//! Transactional bone hierarchy, setup pose, and constraint authoring on
//! `Skeleton2D` (`.acaciadata`) documents via `toml_edit`.

use acacia_animation2d::skeleton::{MAX_BONES_2D, MAX_CONSTRAINTS_2D, MAX_SLOTS_2D};
use acacia_editor::project::EditorProjectError;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use serde_json::Value as Json;
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, Value};

use super::{SKELETON_2D_TYPE, commit_authoring_operation, invalid_edit, rewrite_toml_asset_journaled};

const VALID_INHERIT_MODES: &[&str] = &[
    "normal",
    "only_translation",
    "no_rotation_or_reflection",
    "no_scale",
    "no_scale_or_reflection",
];

/// Partial update to one bone's setup pose and metadata in a `Skeleton2D` document.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoneSetupPatch2D {
    pub position: Option<[f32; 2]>,
    pub rotation: Option<f32>,
    pub scale: Option<[f32; 2]>,
    pub shear: Option<[f32; 2]>,
    pub length: Option<f32>,
    pub inherit: Option<String>,
}

/// Typed constraint definition for `Acacia.Editor.Session.Animation2D.UpsertConstraint`.
#[derive(Clone, Debug, PartialEq)]
pub enum ConstraintAuthoringSpec2D {
    IK {
        name: String,
        order: u32,
        bones: Vec<u16>,
        target: u16,
        bend_direction: i8,
        compress: bool,
        stretch: bool,
        uniform: bool,
        softness: f32,
        mix: f32,
    },
    Transform {
        name: String,
        order: u32,
        bones: Vec<u16>,
        target: u16,
        local: bool,
        relative: bool,
        mix_rotate: f32,
        mix_x: f32,
        mix_y: f32,
        mix_scale_x: f32,
        mix_scale_y: f32,
        mix_shear_y: f32,
    },
    Path {
        name: String,
        order: u32,
        bones: Vec<u16>,
        target_slot: u16,
        position: f32,
        spacing: f32,
        mix_rotate: f32,
        mix_x: f32,
        mix_y: f32,
    },
    Physics {
        name: String,
        order: u32,
        bone: u16,
        inertia: f32,
        strength: f32,
        damping: f32,
        mass_inverse: f32,
        wind: f32,
        gravity: f32,
        mix: f32,
        limit: f32,
    },
}

impl ConstraintAuthoringSpec2D {
    pub fn from_kind_and_json(kind: &str, json: &Json) -> Result<Self, String> {
        let obj = json
            .as_object()
            .ok_or_else(|| "constraint must be a JSON object".to_string())?;
        let name = obj
            .get("name")
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "constraint.name must be a non-empty string".to_string())?
            .to_owned();
        let order = obj
            .get("order")
            .and_then(Json::as_u64)
            .map(|v| u32::try_from(v).map_err(|_| "constraint.order overflows u32".to_string()))
            .transpose()?
            .unwrap_or(0);
        let f32_field = |key: &str, default: f32| -> Result<f32, String> {
            let Some(val) = obj.get(key) else {
                return Ok(default);
            };
            let n = val
                .as_f64()
                .ok_or_else(|| format!("constraint.{key} must be a number"))? as f32;
            if !n.is_finite() {
                return Err(format!("constraint.{key} must be finite"));
            }
            Ok(n)
        };
        let u16_field = |key: &str| -> Result<u16, String> {
            let val = obj
                .get(key)
                .and_then(Json::as_u64)
                .ok_or_else(|| format!("constraint.{key} must be an integer"))?;
            u16::try_from(val).map_err(|_| format!("constraint.{key} overflows u16"))
        };
        let bones_list = || -> Result<Vec<u16>, String> {
            let arr = obj
                .get("bones")
                .and_then(Json::as_array)
                .ok_or_else(|| "constraint.bones must be a non-empty list".to_string())?;
            if arr.is_empty() {
                return Err("constraint.bones must not be empty".into());
            }
            arr.iter()
                .map(|v| {
                    let raw = v
                        .as_u64()
                        .ok_or_else(|| "constraint.bones entries must be integers".to_string())?;
                    u16::try_from(raw).map_err(|_| "bone index overflows u16".to_string())
                })
                .collect()
        };

        match kind.trim() {
            "ik" => {
                let bend_raw = obj.get("bend_direction").and_then(Json::as_i64).unwrap_or(1);
                if bend_raw != 1 && bend_raw != -1 {
                    return Err("IK bend_direction must be 1 or -1".into());
                }
                Ok(Self::IK {
                    name,
                    order,
                    bones: bones_list()?,
                    target: u16_field("target")?,
                    bend_direction: bend_raw as i8,
                    compress: obj.get("compress").and_then(Json::as_bool).unwrap_or(false),
                    stretch: obj.get("stretch").and_then(Json::as_bool).unwrap_or(false),
                    uniform: obj.get("uniform").and_then(Json::as_bool).unwrap_or(false),
                    softness: f32_field("softness", 0.0)?,
                    mix: f32_field("mix", 1.0)?,
                })
            }
            "transform" => Ok(Self::Transform {
                name,
                order,
                bones: bones_list()?,
                target: u16_field("target")?,
                local: obj.get("local").and_then(Json::as_bool).unwrap_or(false),
                relative: obj.get("relative").and_then(Json::as_bool).unwrap_or(false),
                mix_rotate: f32_field("mix_rotate", 1.0)?,
                mix_x: f32_field("mix_x", 1.0)?,
                mix_y: f32_field("mix_y", 1.0)?,
                mix_scale_x: f32_field("mix_scale_x", 1.0)?,
                mix_scale_y: f32_field("mix_scale_y", 1.0)?,
                mix_shear_y: f32_field("mix_shear_y", 1.0)?,
            }),
            "path" => Ok(Self::Path {
                name,
                order,
                bones: bones_list()?,
                target_slot: u16_field("target_slot")?,
                position: f32_field("position", 0.0)?,
                spacing: f32_field("spacing", 0.0)?,
                mix_rotate: f32_field("mix_rotate", 1.0)?,
                mix_x: f32_field("mix_x", 1.0)?,
                mix_y: f32_field("mix_y", 1.0)?,
            }),
            "physics" => Ok(Self::Physics {
                name,
                order,
                bone: u16_field("bone")?,
                inertia: f32_field("inertia", 0.5)?,
                strength: f32_field("strength", 100.0)?,
                damping: f32_field("damping", 0.85)?,
                mass_inverse: f32_field("mass_inverse", 1.0)?,
                wind: f32_field("wind", 0.0)?,
                gravity: f32_field("gravity", 0.0)?,
                mix: f32_field("mix", 1.0)?,
                limit: f32_field("limit", 5000.0)?,
            }),
            other => Err(format!(
                "unknown 2D constraint kind '{other}'; expected ik, transform, path, or physics"
            )),
        }
    }
}

fn float_array_2(xy: [f32; 2]) -> Value {
    let mut arr = Array::new();
    arr.push(f64::from(xy[0]));
    arr.push(f64::from(xy[1]));
    Value::Array(arr)
}

fn u16_array(list: &[u16]) -> Value {
    let mut arr = Array::new();
    for &v in list {
        arr.push(i64::from(v));
    }
    Value::Array(arr)
}

fn bones_mut(doc: &mut DocumentMut) -> Result<&mut ArrayOfTables, EditorProjectError> {
    doc.as_table_mut()
        .get_mut("bones")
        .and_then(Item::as_array_of_tables_mut)
        .ok_or_else(|| invalid_edit("Skeleton2D.bones must be an array of bone tables"))
}

fn read_bone_parents(bones: &ArrayOfTables) -> Vec<Option<usize>> {
    bones
        .iter()
        .map(|b| {
            b.get("parent")
                .and_then(Item::as_integer)
                .and_then(|v| usize::try_from(v).ok())
        })
        .collect()
}

fn ensure_no_bone_cycles(parents: &[Option<usize>]) -> Result<(), EditorProjectError> {
    let count = parents.len();
    for start in 0..count {
        let mut cur = parents[start];
        let mut hops = 0usize;
        while let Some(p) = cur {
            if p >= count {
                return Err(invalid_edit(format!(
                    "bone {start} references out-of-range parent {p} (bone count {count})"
                )));
            }
            if p == start || hops > count {
                return Err(invalid_edit(format!("reparenting bone {start} creates a parent cycle")));
            }
            cur = parents[p];
            hops += 1;
        }
    }
    Ok(())
}

/// Appends a new bone to `asset_id` as a single journaled undo step.
pub fn add_skeleton_2d_bone(
    session: &mut EditorSession,
    asset_id: &str,
    name: &str,
    parent: Option<u16>,
    length: f32,
    position: [f32; 2],
    rotation: f32,
) -> EditorCommandResult {
    let trimmed = name.trim().to_owned();
    let outcome = session.edit_context().project(|service, state| {
        if trimmed.is_empty() {
            return Err(invalid_edit("bone name must not be empty"));
        }
        if !length.is_finite() || length < 0.0 {
            return Err(invalid_edit("bone length must be finite and >= 0"));
        }
        if !position[0].is_finite() || !position[1].is_finite() || !rotation.is_finite() {
            return Err(invalid_edit("bone setup pose must be finite"));
        }
        rewrite_toml_asset_journaled(
            service,
            state,
            asset_id,
            &[SKELETON_2D_TYPE],
            format!("Add 2D bone '{trimmed}'"),
            |_, doc| {
                let bones = bones_mut(doc)?;
                if bones.len() >= MAX_BONES_2D {
                    return Err(invalid_edit(format!("bone count exceeds limit {MAX_BONES_2D}")));
                }
                if bones
                    .iter()
                    .any(|b| b.get("name").and_then(Item::as_str) == Some(trimmed.as_str()))
                {
                    return Err(invalid_edit(format!("bone '{trimmed}' already exists")));
                }
                if let Some(p) = parent
                    && usize::from(p) >= bones.len()
                {
                    return Err(invalid_edit(format!(
                        "parent bone {p} is out of range for {} existing bones",
                        bones.len()
                    )));
                }
                let mut table = Table::new();
                table["name"] = toml_edit::value(trimmed.as_str());
                if let Some(p) = parent {
                    table["parent"] = toml_edit::value(i64::from(p));
                }
                table["length"] = toml_edit::value(f64::from(length));
                let mut setup = InlineTable::new();
                setup.insert("position", float_array_2(position));
                setup.insert("rotation", Value::from(f64::from(rotation)));
                table["setup"] = Item::Value(Value::InlineTable(setup));
                bones.push(table);
                Ok(())
            },
        )
    });
    commit_authoring_operation(session, outcome, "Add 2D bone failed")
}

/// Reparents `bone_index` to `parent` (`None` makes it a root bone), rejecting
/// self-parenting and ancestor cycles before modifying disk.
pub fn reparent_skeleton_2d_bone(
    session: &mut EditorSession,
    asset_id: &str,
    bone_index: u16,
    parent: Option<u16>,
) -> EditorCommandResult {
    let outcome = session.edit_context().project(|service, state| {
        rewrite_toml_asset_journaled(
            service,
            state,
            asset_id,
            &[SKELETON_2D_TYPE],
            format!("Reparent 2D bone {bone_index}"),
            |_, doc| {
                let bones = bones_mut(doc)?;
                let idx = usize::from(bone_index);
                if idx >= bones.len() {
                    return Err(invalid_edit(format!("bone {bone_index} is out of range")));
                }
                let mut parents = read_bone_parents(bones);
                parents[idx] = parent.map(usize::from);
                ensure_no_bone_cycles(&parents)?;
                let bone = bones.get_mut(idx).expect("checked bone index");
                match parent {
                    Some(p) => bone["parent"] = toml_edit::value(i64::from(p)),
                    None => {
                        bone.remove("parent");
                    }
                }
                Ok(())
            },
        )
    });
    commit_authoring_operation(session, outcome, "Reparent 2D bone failed")
}

/// Updates setup TRS, shear, length, or `BoneInheritMode` on `bone_index` as
/// one journaled undo step.
pub fn set_skeleton_2d_bone_setup(
    session: &mut EditorSession,
    asset_id: &str,
    bone_index: u16,
    patch: &BoneSetupPatch2D,
) -> EditorCommandResult {
    let patch = patch.clone();
    let outcome = session.edit_context().project(|service, state| {
        if let Some(len) = patch.length
            && (!len.is_finite() || len < 0.0)
        {
            return Err(invalid_edit("bone length must be finite and >= 0"));
        }
        if let Some(pos) = patch.position
            && (!pos[0].is_finite() || !pos[1].is_finite())
        {
            return Err(invalid_edit("bone position must be finite"));
        }
        if let Some(rot) = patch.rotation
            && !rot.is_finite()
        {
            return Err(invalid_edit("bone rotation must be finite"));
        }
        if let Some(sc) = patch.scale
            && (!sc[0].is_finite() || !sc[1].is_finite())
        {
            return Err(invalid_edit("bone scale must be finite"));
        }
        if let Some(sh) = patch.shear
            && (!sh[0].is_finite() || !sh[1].is_finite())
        {
            return Err(invalid_edit("bone shear must be finite"));
        }
        if let Some(ref mode) = patch.inherit
            && !VALID_INHERIT_MODES.contains(&mode.as_str())
        {
            return Err(invalid_edit(format!("unknown bone inherit mode '{mode}'")));
        }

        rewrite_toml_asset_journaled(
            service,
            state,
            asset_id,
            &[SKELETON_2D_TYPE],
            format!("Edit 2D bone {bone_index} setup"),
            |_, doc| {
                let bones = bones_mut(doc)?;
                let bone = bones
                    .get_mut(usize::from(bone_index))
                    .ok_or_else(|| invalid_edit(format!("bone {bone_index} is out of range")))?;
                if let Some(len) = patch.length {
                    bone["length"] = toml_edit::value(f64::from(len));
                }
                if let Some(ref mode) = patch.inherit {
                    bone["inherit"] = toml_edit::value(mode.as_str());
                }
                if patch.position.is_some()
                    || patch.rotation.is_some()
                    || patch.scale.is_some()
                    || patch.shear.is_some()
                {
                    if bone.get("setup").is_none() {
                        bone["setup"] = Item::Table(Table::new());
                    }
                    if let Some(inline) = bone["setup"].as_inline_table_mut() {
                        if let Some(pos) = patch.position {
                            inline.insert("position", float_array_2(pos));
                        }
                        if let Some(rot) = patch.rotation {
                            inline.insert("rotation", Value::from(f64::from(rot)));
                        }
                        if let Some(sc) = patch.scale {
                            inline.insert("scale", float_array_2(sc));
                        }
                        if let Some(sh) = patch.shear {
                            inline.insert("shear", float_array_2(sh));
                        }
                    } else if let Some(tbl) = bone["setup"].as_table_like_mut() {
                        if let Some(pos) = patch.position {
                            tbl.insert("position", Item::Value(float_array_2(pos)));
                        }
                        if let Some(rot) = patch.rotation {
                            tbl.insert("rotation", toml_edit::value(f64::from(rot)));
                        }
                        if let Some(sc) = patch.scale {
                            tbl.insert("scale", Item::Value(float_array_2(sc)));
                        }
                        if let Some(sh) = patch.shear {
                            tbl.insert("shear", Item::Value(float_array_2(sh)));
                        }
                    }
                }
                Ok(())
            },
        )
    });
    commit_authoring_operation(session, outcome, "Set 2D bone setup failed")
}

/// Inserts or updates a named `IK`, `Transform`, `Path`, or `Physics` constraint
/// on `asset_id` after validating bone/slot bounds and 2-bone IK hierarchy.
pub fn upsert_skeleton_2d_constraint(
    session: &mut EditorSession,
    asset_id: &str,
    spec: &ConstraintAuthoringSpec2D,
) -> EditorCommandResult {
    let spec = spec.clone();
    let outcome = session.edit_context().project(|service, state| {
        rewrite_toml_asset_journaled(
            service,
            state,
            asset_id,
            &[SKELETON_2D_TYPE],
            "Configure 2D skeleton constraint".to_string(),
            |_, doc| apply_constraint_upsert(doc, &spec),
        )
    });
    commit_authoring_operation(session, outcome, "Configure 2D constraint failed")
}

fn apply_constraint_upsert(doc: &mut DocumentMut, spec: &ConstraintAuthoringSpec2D) -> Result<(), EditorProjectError> {
    let (bone_count, parents, slot_count) = {
        let slot_count = doc
            .get("slots")
            .and_then(Item::as_array_of_tables)
            .map_or(0, ArrayOfTables::len);
        let bones = bones_mut(doc)?;
        (bones.len(), read_bone_parents(bones), slot_count)
    };
    let check_bone = |b: u16, field: &str| -> Result<(), EditorProjectError> {
        if usize::from(b) >= bone_count {
            return Err(invalid_edit(format!(
                "{field} bone {b} is out of range (bone count {bone_count})"
            )));
        }
        Ok(())
    };

    let (array_key, name, built_table) = match spec {
        ConstraintAuthoringSpec2D::IK {
            name,
            order,
            bones,
            target,
            bend_direction,
            compress,
            stretch,
            uniform,
            softness,
            mix,
        } => {
            if bones.is_empty() || bones.len() > 2 {
                return Err(invalid_edit("IK constraint must drive 1 or 2 bones"));
            }
            for &b in bones {
                check_bone(b, "IK")?;
            }
            check_bone(*target, "IK target")?;
            if bones.contains(target) {
                return Err(invalid_edit("IK target bone cannot be one of the driven IK bones"));
            }
            if bones.len() == 2 && parents[usize::from(bones[1])] != Some(usize::from(bones[0])) {
                return Err(invalid_edit(
                    "2-bone IK requires bones[1] to be a direct child of bones[0]",
                ));
            }
            if !(0.0..=1.0).contains(mix) || *softness < 0.0 {
                return Err(invalid_edit("IK mix must be in 0..=1 and softness >= 0"));
            }
            let mut t = Table::new();
            t["name"] = toml_edit::value(name.as_str());
            t["order"] = toml_edit::value(i64::from(*order));
            t["bones"] = Item::Value(u16_array(bones));
            t["target"] = toml_edit::value(i64::from(*target));
            t["bend_direction"] = toml_edit::value(i64::from(*bend_direction));
            t["compress"] = toml_edit::value(*compress);
            t["stretch"] = toml_edit::value(*stretch);
            t["uniform"] = toml_edit::value(*uniform);
            t["softness"] = toml_edit::value(f64::from(*softness));
            t["mix"] = toml_edit::value(f64::from(*mix));
            ("ik_constraints", name.as_str(), t)
        }
        ConstraintAuthoringSpec2D::Transform {
            name,
            order,
            bones,
            target,
            local,
            relative,
            mix_rotate,
            mix_x,
            mix_y,
            mix_scale_x,
            mix_scale_y,
            mix_shear_y,
        } => {
            for &b in bones {
                check_bone(b, "Transform")?;
            }
            check_bone(*target, "Transform target")?;
            if bones.contains(target) {
                return Err(invalid_edit("Transform target bone cannot be in bones"));
            }
            let mut t = Table::new();
            t["name"] = toml_edit::value(name.as_str());
            t["order"] = toml_edit::value(i64::from(*order));
            t["bones"] = Item::Value(u16_array(bones));
            t["target"] = toml_edit::value(i64::from(*target));
            t["local"] = toml_edit::value(*local);
            t["relative"] = toml_edit::value(*relative);
            t["mix_rotate"] = toml_edit::value(f64::from(*mix_rotate));
            t["mix_x"] = toml_edit::value(f64::from(*mix_x));
            t["mix_y"] = toml_edit::value(f64::from(*mix_y));
            t["mix_scale_x"] = toml_edit::value(f64::from(*mix_scale_x));
            t["mix_scale_y"] = toml_edit::value(f64::from(*mix_scale_y));
            t["mix_shear_y"] = toml_edit::value(f64::from(*mix_shear_y));
            ("transform_constraints", name.as_str(), t)
        }
        ConstraintAuthoringSpec2D::Path {
            name,
            order,
            bones,
            target_slot,
            position,
            spacing,
            mix_rotate,
            mix_x,
            mix_y,
        } => {
            for &b in bones {
                check_bone(b, "Path")?;
            }
            if usize::from(*target_slot) >= slot_count.min(MAX_SLOTS_2D) {
                return Err(invalid_edit(format!(
                    "Path target_slot {target_slot} is out of range (slot count {slot_count})"
                )));
            }
            let mut t = Table::new();
            t["name"] = toml_edit::value(name.as_str());
            t["order"] = toml_edit::value(i64::from(*order));
            t["bones"] = Item::Value(u16_array(bones));
            t["target_slot"] = toml_edit::value(i64::from(*target_slot));
            t["position"] = toml_edit::value(f64::from(*position));
            t["spacing"] = toml_edit::value(f64::from(*spacing));
            t["mix_rotate"] = toml_edit::value(f64::from(*mix_rotate));
            t["mix_x"] = toml_edit::value(f64::from(*mix_x));
            t["mix_y"] = toml_edit::value(f64::from(*mix_y));
            ("path_constraints", name.as_str(), t)
        }
        ConstraintAuthoringSpec2D::Physics {
            name,
            order,
            bone,
            inertia,
            strength,
            damping,
            mass_inverse,
            wind,
            gravity,
            mix,
            limit,
        } => {
            check_bone(*bone, "Physics")?;
            if *mass_inverse <= 0.0 || *strength < 0.0 || *damping < 0.0 || *limit < 0.0 {
                return Err(invalid_edit(
                    "Physics constraint requires mass_inverse > 0 and non-negative strength, damping, and limit",
                ));
            }
            let mut t = Table::new();
            t["name"] = toml_edit::value(name.as_str());
            t["order"] = toml_edit::value(i64::from(*order));
            t["bone"] = toml_edit::value(i64::from(*bone));
            t["inertia"] = toml_edit::value(f64::from(*inertia));
            t["strength"] = toml_edit::value(f64::from(*strength));
            t["damping"] = toml_edit::value(f64::from(*damping));
            t["mass_inverse"] = toml_edit::value(f64::from(*mass_inverse));
            t["wind"] = toml_edit::value(f64::from(*wind));
            t["gravity"] = toml_edit::value(f64::from(*gravity));
            t["mix"] = toml_edit::value(f64::from(*mix));
            t["limit"] = toml_edit::value(f64::from(*limit));
            ("physics_constraints", name.as_str(), t)
        }
    };

    if doc.get(array_key).is_none() {
        doc[array_key] = Item::ArrayOfTables(ArrayOfTables::new());
    }
    let list = doc[array_key]
        .as_array_of_tables_mut()
        .ok_or_else(|| invalid_edit(format!("Skeleton2D.{array_key} must be an array of tables")))?;

    let existing_idx = list
        .iter()
        .position(|item| item.get("name").and_then(Item::as_str) == Some(name));
    if let Some(existing_idx) = existing_idx {
        let dst = list.get_mut(existing_idx).expect("checked index");
        for (k, v) in built_table.iter() {
            dst[k] = v.clone();
        }
    } else {
        if list.len() >= MAX_CONSTRAINTS_2D {
            return Err(invalid_edit(format!(
                "constraint count in {array_key} exceeds limit {MAX_CONSTRAINTS_2D}"
            )));
        }
        list.push(built_table);
    }
    Ok(())
}
