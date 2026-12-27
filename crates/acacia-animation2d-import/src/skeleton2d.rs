//! Typed `.acaciadata` importer for `acacia.animation2d.skeleton2d`.

use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_animation2d::skeleton::{
    BoneData2D, BoneInheritMode, IKConstraintData2D, MAX_BONES_2D, MAX_CONSTRAINTS_2D, MAX_NAMED_SUBASSETS_2D,
    MAX_SLOTS_2D, PathConstraintData2D, PathPositionMode, PathRotateMode, PathSpacingMode, PhysicsConstraintData2D,
    SKELETON2D_FORMAT_VERSION, Skeleton2D, SlotBlendMode, SlotData2D, StoredSkeleton2D, StoredSkin2D,
    TransformConstraintData2D,
};
use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};
use acacia_core::{Asset, AssetId};
use acacia_import_core::authored_enum::{Variant, deserialize};
use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed::write_single_output;
use acacia_import_core::typed_data::{FieldReference, TypedDataImporter, field_error, resolved_reference};
use serde::Deserialize;

use crate::skin_document::{
    BonePoseDocument, SkinEntryDocument, bone_inherit_mode, build_stored_skin_entries, collect_skin_entry_references,
    ensure_finite, parse_bone_pose, resolve_document_name, slot_blend_mode, unit_color_from_array,
};

const SKELETON2D_TYPE_NAME: &str = Skeleton2D::TYPE_NAME;
const SKELETON2D_SCHEMA: &str = "acacia.skeleton_2d";

pub(crate) fn skeleton2d() -> Arc<dyn TypedDataImporter> {
    Arc::new(Skeleton2DImporter)
}

struct Skeleton2DImporter;

impl TypedDataImporter for Skeleton2DImporter {
    fn type_name(&self) -> &'static str {
        SKELETON2D_TYPE_NAME
    }

    fn references(&self, source: AcaciaDataSource<'_>) -> Result<Vec<FieldReference>, AssetRegistryError> {
        let doc: Skeleton2DDocument = source.deserialize()?;
        let mut refs = Vec::new();
        collect_skin_entry_references(&doc.default_skin.entries, "default_skin.entries", &mut refs);
        for (idx, item) in doc.named_skins.iter().enumerate() {
            refs.push(FieldReference::new(
                format!("named_skins[{idx}].asset"),
                item.asset.clone(),
            ));
        }
        for (idx, item) in doc.named_clips.iter().enumerate() {
            refs.push(FieldReference::new(
                format!("named_clips[{idx}].asset"),
                item.asset.clone(),
            ));
        }
        Ok(refs)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        import_skeleton2d(request, source)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Skeleton2DDocument {
    #[serde(rename = "type")]
    type_name: String,
    schema: String,
    #[serde(default)]
    version: u32,
    #[serde(default)]
    name: Option<String>,
    bones: Vec<BoneDocument>,
    #[serde(default)]
    slots: Vec<SlotDocument>,
    #[serde(default)]
    default_skin: EmbeddedDefaultSkinDocument,
    #[serde(default)]
    ik_constraints: Vec<IKConstraintDocument>,
    #[serde(default)]
    transform_constraints: Vec<TransformConstraintDocument>,
    #[serde(default)]
    path_constraints: Vec<PathConstraintDocument>,
    #[serde(default)]
    physics_constraints: Vec<PhysicsConstraintDocument>,
    #[serde(default)]
    named_skins: Vec<NamedSubassetDocument>,
    #[serde(default)]
    named_clips: Vec<NamedSubassetDocument>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BoneDocument {
    name: String,
    #[serde(default)]
    parent: Option<u16>,
    #[serde(default)]
    length: f32,
    #[serde(default = "BonePoseDocument::identity")]
    setup: BonePoseDocument,
    #[serde(default, deserialize_with = "bone_inherit_mode")]
    inherit: BoneInheritMode,
    #[serde(default)]
    skin_required: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SlotDocument {
    name: String,
    bone: u16,
    #[serde(default)]
    attachment: Option<String>,
    #[serde(default = "default_white")]
    color: [f32; 4],
    #[serde(default)]
    dark_color: Option<[f32; 4]>,
    #[serde(default, deserialize_with = "slot_blend_mode")]
    blend_mode: SlotBlendMode,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct EmbeddedDefaultSkinDocument {
    #[serde(default = "default_skin_name")]
    name: String,
    #[serde(default)]
    bones: Vec<u16>,
    #[serde(default)]
    ik_constraints: Vec<u16>,
    #[serde(default)]
    transform_constraints: Vec<u16>,
    #[serde(default)]
    path_constraints: Vec<u16>,
    #[serde(default)]
    physics_constraints: Vec<u16>,
    #[serde(default)]
    entries: Vec<SkinEntryDocument>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct IKConstraintDocument {
    name: String,
    #[serde(default)]
    order: u32,
    #[serde(default)]
    skin_required: bool,
    bones: Vec<u16>,
    target: u16,
    #[serde(default = "default_bend_positive")]
    bend_direction: i8,
    #[serde(default)]
    compress: bool,
    #[serde(default)]
    stretch: bool,
    #[serde(default)]
    uniform: bool,
    #[serde(default)]
    softness: f32,
    #[serde(default = "default_one")]
    mix: f32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TransformConstraintDocument {
    name: String,
    #[serde(default)]
    order: u32,
    #[serde(default)]
    skin_required: bool,
    bones: Vec<u16>,
    target: u16,
    #[serde(default)]
    offset: BonePoseDocument,
    #[serde(default)]
    local: bool,
    #[serde(default)]
    relative: bool,
    #[serde(default = "default_one")]
    mix_rotate: f32,
    #[serde(default = "default_one")]
    mix_x: f32,
    #[serde(default = "default_one")]
    mix_y: f32,
    #[serde(default = "default_one")]
    mix_scale_x: f32,
    #[serde(default = "default_one")]
    mix_scale_y: f32,
    #[serde(default = "default_one")]
    mix_shear_y: f32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PathConstraintDocument {
    name: String,
    #[serde(default)]
    order: u32,
    #[serde(default)]
    skin_required: bool,
    bones: Vec<u16>,
    target_slot: u16,
    #[serde(default, deserialize_with = "path_position_mode")]
    position_mode: PathPositionMode,
    #[serde(default, deserialize_with = "path_spacing_mode")]
    spacing_mode: PathSpacingMode,
    #[serde(default, deserialize_with = "path_rotate_mode")]
    rotate_mode: PathRotateMode,
    #[serde(default)]
    offset_rotation: f32,
    #[serde(default)]
    position: f32,
    #[serde(default)]
    spacing: f32,
    #[serde(default = "default_one")]
    mix_rotate: f32,
    #[serde(default = "default_one")]
    mix_x: f32,
    #[serde(default = "default_one")]
    mix_y: f32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PhysicsConstraintDocument {
    name: String,
    #[serde(default)]
    order: u32,
    #[serde(default)]
    skin_required: bool,
    bone: u16,
    #[serde(default = "default_one")]
    inertia: f32,
    #[serde(default = "default_strength")]
    strength: f32,
    #[serde(default = "default_one")]
    damping: f32,
    #[serde(default = "default_one")]
    mass_inverse: f32,
    #[serde(default)]
    wind: f32,
    #[serde(default)]
    gravity: f32,
    #[serde(default = "default_one")]
    mix: f32,
    #[serde(default = "default_limit")]
    limit: f32,
    #[serde(default)]
    x: f32,
    #[serde(default)]
    y: f32,
    #[serde(default)]
    rotate: f32,
    #[serde(default)]
    scale_x: f32,
    #[serde(default)]
    shear_x: f32,
    #[serde(default)]
    tx_global: bool,
    #[serde(default)]
    ty_global: bool,
    #[serde(default)]
    rotate_global: bool,
    #[serde(default)]
    scale_x_global: bool,
    #[serde(default)]
    shear_x_global: bool,
    #[serde(default)]
    wind_global: bool,
    #[serde(default)]
    gravity_global: bool,
    #[serde(default)]
    mix_global: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedSubassetDocument {
    name: String,
    asset: String,
}

fn default_white() -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}

fn default_skin_name() -> String {
    "default".to_owned()
}

fn default_bend_positive() -> i8 {
    1
}

fn default_one() -> f32 {
    1.0
}

fn default_strength() -> f32 {
    100.0
}

fn default_limit() -> f32 {
    5000.0
}

fn path_position_mode<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<PathPositionMode, D::Error> {
    use PathPositionMode::{Fixed, Percent};
    let variants: &[Variant<PathPositionMode>] =
        &[("Fixed", Fixed as i64, Fixed), ("Percent", Percent as i64, Percent)];
    deserialize(deserializer, "PathPositionMode", variants)
}

fn path_spacing_mode<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<PathSpacingMode, D::Error> {
    use PathSpacingMode::{Fixed, Length, Percent, Proportional};
    let variants: &[Variant<PathSpacingMode>] = &[
        ("Length", Length as i64, Length),
        ("Fixed", Fixed as i64, Fixed),
        ("Percent", Percent as i64, Percent),
        ("Proportional", Proportional as i64, Proportional),
    ];
    deserialize(deserializer, "PathSpacingMode", variants)
}

fn path_rotate_mode<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<PathRotateMode, D::Error> {
    use PathRotateMode::{Chain, ChainScale, Tangent};
    let variants: &[Variant<PathRotateMode>] = &[
        ("Tangent", Tangent as i64, Tangent),
        ("Chain", Chain as i64, Chain),
        ("ChainScale", ChainScale as i64, ChainScale),
    ];
    deserialize(deserializer, "PathRotateMode", variants)
}

fn import_skeleton2d(
    ctx: &ImportExecuteRequest,
    source: AcaciaDataSource<'_>,
) -> Result<ImportResult, AssetRegistryError> {
    let file: Skeleton2DDocument = source.deserialize()?;
    if file.type_name != SKELETON2D_TYPE_NAME {
        return Err(field_error("type", "must be Skeleton2D"));
    }
    if file.schema != SKELETON2D_SCHEMA {
        return Err(field_error("schema", format!("must be {SKELETON2D_SCHEMA}")));
    }
    if file.version != SKELETON2D_FORMAT_VERSION {
        return Err(field_error("version", format!("must be {SKELETON2D_FORMAT_VERSION}")));
    }

    let name = resolve_document_name(file.name, ctx.source_path(), "skeleton")?;
    let bones = build_bones(file.bones)?;
    let bone_count = bones.len() as u16;
    let slots = build_slots(file.slots, bone_count)?;
    let slot_count = slots.len() as u16;

    let total_constraints = file.ik_constraints.len()
        + file.transform_constraints.len()
        + file.path_constraints.len()
        + file.physics_constraints.len();
    if total_constraints > MAX_CONSTRAINTS_2D {
        return Err(field_error(
            "ik_constraints",
            format!("total constraint count {total_constraints} exceeds {MAX_CONSTRAINTS_2D}"),
        ));
    }
    let mut constraint_names = BTreeSet::new();
    let ik_constraints = build_ik_constraints(file.ik_constraints, &bones, &mut constraint_names)?;
    let transform_constraints = build_transform_constraints(file.transform_constraints, &bones, &mut constraint_names)?;
    let path_constraints = build_path_constraints(file.path_constraints, &bones, slot_count, &mut constraint_names)?;
    let physics_constraints = build_physics_constraints(file.physics_constraints, bone_count, &mut constraint_names)?;

    let default_skin = build_default_skin(
        ctx,
        file.default_skin,
        bone_count,
        slot_count,
        ik_constraints.len() as u16,
        transform_constraints.len() as u16,
        path_constraints.len() as u16,
        physics_constraints.len() as u16,
    )?;

    let named_skins = build_named_subassets(ctx, file.named_skins, "named_skins")?;
    let named_clips = build_named_subassets(ctx, file.named_clips, "named_clips")?;

    let stored = StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name,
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

    acacia_animation2d::engine::skeleton_from_stored(stored.clone())
        .map_err(|err| AssetRegistryError::Import(format!("invalid Skeleton2D: {err}")))?;
    let bytes = acacia_binary::typed_payload::encode(SKELETON2D_TYPE_NAME, &stored)
        .map_err(|err| AssetRegistryError::Import(format!("failed to encode Skeleton2D: {err}")))?;
    let dependencies = ctx
        .asset_dependencies()
        .iter()
        .map(acacia_asset::ImportAssetDependency::asset_id)
        .collect();
    write_single_output(ctx, SKELETON2D_TYPE_NAME, &bytes, dependencies)
}

fn build_bones(raw_bones: Vec<BoneDocument>) -> Result<Vec<BoneData2D>, AssetRegistryError> {
    if raw_bones.is_empty() {
        return Err(field_error("bones", "must contain at least one bone"));
    }
    if raw_bones.len() > MAX_BONES_2D {
        return Err(field_error(
            "bones",
            format!("bone count {} exceeds maximum {MAX_BONES_2D}", raw_bones.len()),
        ));
    }
    let mut names = BTreeSet::new();
    let mut bones = Vec::with_capacity(raw_bones.len());
    for (idx, bone) in raw_bones.into_iter().enumerate() {
        let prefix = format!("bones[{idx}]");
        if bone.name.is_empty() {
            return Err(field_error(format!("{prefix}.name"), "must not be empty"));
        }
        if !names.insert(bone.name.clone()) {
            return Err(field_error(
                format!("{prefix}.name"),
                format!("duplicate bone name '{}'", bone.name),
            ));
        }
        if let Some(parent) = bone.parent
            && usize::from(parent) >= idx
        {
            return Err(field_error(
                format!("{prefix}.parent"),
                format!("parent bone {parent} must refer to an earlier bone (< {idx})"),
            ));
        }
        if !bone.length.is_finite() || bone.length < 0.0 {
            return Err(field_error(format!("{prefix}.length"), "must be finite and >= 0"));
        }
        let setup = parse_bone_pose(bone.setup, &format!("{prefix}.setup"))?;
        bones.push(BoneData2D {
            name: bone.name,
            parent: bone.parent,
            length: bone.length,
            setup,
            inherit: bone.inherit,
            skin_required: bone.skin_required,
        });
    }
    Ok(bones)
}

fn build_slots(raw_slots: Vec<SlotDocument>, bone_count: u16) -> Result<Vec<SlotData2D>, AssetRegistryError> {
    if raw_slots.len() > MAX_SLOTS_2D {
        return Err(field_error(
            "slots",
            format!("slot count {} exceeds maximum {MAX_SLOTS_2D}", raw_slots.len()),
        ));
    }
    let mut names = BTreeSet::new();
    let mut slots = Vec::with_capacity(raw_slots.len());
    for (idx, slot) in raw_slots.into_iter().enumerate() {
        let prefix = format!("slots[{idx}]");
        if slot.name.is_empty() {
            return Err(field_error(format!("{prefix}.name"), "must not be empty"));
        }
        if !names.insert(slot.name.clone()) {
            return Err(field_error(
                format!("{prefix}.name"),
                format!("duplicate slot name '{}'", slot.name),
            ));
        }
        if slot.bone >= bone_count {
            return Err(field_error(
                format!("{prefix}.bone"),
                format!("bone {} exceeds bone count {bone_count}", slot.bone),
            ));
        }
        let color = unit_color_from_array(slot.color, &format!("{prefix}.color"))?;
        let dark_color = match slot.dark_color {
            Some(dark) => Some(unit_color_from_array(dark, &format!("{prefix}.dark_color"))?),
            None => None,
        };
        slots.push(SlotData2D {
            name: slot.name,
            bone: slot.bone,
            attachment: slot.attachment,
            color,
            dark_color,
            blend_mode: slot.blend_mode,
        });
    }
    Ok(slots)
}

fn check_unique_constraint_name(
    names: &mut BTreeSet<String>,
    name: &str,
    field: &str,
) -> Result<(), AssetRegistryError> {
    if name.is_empty() {
        return Err(field_error(field, "must not be empty"));
    }
    if !names.insert(name.to_owned()) {
        return Err(field_error(field, format!("duplicate constraint name '{name}'")));
    }
    Ok(())
}

fn validate_ancestor_ordered_bones(bones: &[BoneData2D], list: &[u16], field: &str) -> Result<(), AssetRegistryError> {
    let bone_count = bones.len() as u16;
    if list.is_empty() || list.len() > bones.len() {
        return Err(field_error(field, "must contain at least one bone"));
    }
    let mut pos_by_bone = vec![None; bones.len()];
    for (pos, &bone_idx) in list.iter().enumerate() {
        if bone_idx >= bone_count {
            return Err(field_error(
                format!("{field}[{pos}]"),
                format!("bone {bone_idx} exceeds bone count {bone_count}"),
            ));
        }
        if pos_by_bone[usize::from(bone_idx)].is_some() {
            return Err(field_error(
                format!("{field}[{pos}]"),
                format!("duplicate bone index {bone_idx}"),
            ));
        }
        pos_by_bone[usize::from(bone_idx)] = Some(pos);
    }
    for (idx, bone) in bones.iter().enumerate() {
        let latest_anc = bone.parent.and_then(|p| pos_by_bone[usize::from(p)]);
        if let (Some(own_pos), Some(anc_pos)) = (pos_by_bone[idx], latest_anc)
            && anc_pos > own_pos
        {
            return Err(field_error(field, "bones must list ancestors before their descendants"));
        }
        pos_by_bone[idx] = pos_by_bone[idx].max(latest_anc);
    }
    Ok(())
}

fn build_ik_constraints(
    raw: Vec<IKConstraintDocument>,
    bones: &[BoneData2D],
    names: &mut BTreeSet<String>,
) -> Result<Vec<IKConstraintData2D>, AssetRegistryError> {
    let bone_count = bones.len() as u16;
    let mut out = Vec::with_capacity(raw.len());
    for (idx, c) in raw.into_iter().enumerate() {
        let prefix = format!("ik_constraints[{idx}]");
        check_unique_constraint_name(names, &c.name, &format!("{prefix}.name"))?;
        if c.target >= bone_count {
            return Err(field_error(
                format!("{prefix}.target"),
                format!("target bone {} exceeds bone count {bone_count}", c.target),
            ));
        }
        if c.bones.is_empty() || c.bones.len() > 2 {
            return Err(field_error(
                format!("{prefix}.bones"),
                "IK constraint must list 1 or 2 bones",
            ));
        }
        for (b_idx, &b) in c.bones.iter().enumerate() {
            if b >= bone_count {
                return Err(field_error(
                    format!("{prefix}.bones[{b_idx}]"),
                    format!("bone {b} exceeds bone count {bone_count}"),
                ));
            }
        }
        if c.bones.len() == 2 && bones[usize::from(c.bones[1])].parent != Some(c.bones[0]) {
            return Err(field_error(
                format!("{prefix}.bones"),
                "2-bone IK chain requires bones[1].parent == bones[0]",
            ));
        }
        if c.bend_direction != -1 && c.bend_direction != 1 {
            return Err(field_error(format!("{prefix}.bend_direction"), "must be -1 or 1"));
        }
        let softness = ensure_finite(c.softness, &format!("{prefix}.softness"))?;
        if softness < 0.0 {
            return Err(field_error(format!("{prefix}.softness"), "must be >= 0"));
        }
        let mix = ensure_finite(c.mix, &format!("{prefix}.mix"))?;
        out.push(IKConstraintData2D {
            name: c.name,
            order: c.order,
            skin_required: c.skin_required,
            bones: c.bones,
            target: c.target,
            bend_direction: c.bend_direction,
            compress: c.compress,
            stretch: c.stretch,
            uniform: c.uniform,
            softness,
            mix,
        });
    }
    Ok(out)
}

fn build_transform_constraints(
    raw: Vec<TransformConstraintDocument>,
    bones: &[BoneData2D],
    names: &mut BTreeSet<String>,
) -> Result<Vec<TransformConstraintData2D>, AssetRegistryError> {
    let bone_count = bones.len() as u16;
    let mut out = Vec::with_capacity(raw.len());
    for (idx, c) in raw.into_iter().enumerate() {
        let prefix = format!("transform_constraints[{idx}]");
        check_unique_constraint_name(names, &c.name, &format!("{prefix}.name"))?;
        if c.target >= bone_count {
            return Err(field_error(
                format!("{prefix}.target"),
                format!("target bone {} exceeds bone count {bone_count}", c.target),
            ));
        }
        validate_ancestor_ordered_bones(bones, &c.bones, &format!("{prefix}.bones"))?;
        let offset = parse_bone_pose(c.offset, &format!("{prefix}.offset"))?;
        out.push(TransformConstraintData2D {
            name: c.name,
            order: c.order,
            skin_required: c.skin_required,
            bones: c.bones,
            target: c.target,
            offset,
            local: c.local,
            relative: c.relative,
            mix_rotate: ensure_finite(c.mix_rotate, &format!("{prefix}.mix_rotate"))?,
            mix_x: ensure_finite(c.mix_x, &format!("{prefix}.mix_x"))?,
            mix_y: ensure_finite(c.mix_y, &format!("{prefix}.mix_y"))?,
            mix_scale_x: ensure_finite(c.mix_scale_x, &format!("{prefix}.mix_scale_x"))?,
            mix_scale_y: ensure_finite(c.mix_scale_y, &format!("{prefix}.mix_scale_y"))?,
            mix_shear_y: ensure_finite(c.mix_shear_y, &format!("{prefix}.mix_shear_y"))?,
        });
    }
    Ok(out)
}

fn build_path_constraints(
    raw: Vec<PathConstraintDocument>,
    bones: &[BoneData2D],
    slot_count: u16,
    names: &mut BTreeSet<String>,
) -> Result<Vec<PathConstraintData2D>, AssetRegistryError> {
    let mut out = Vec::with_capacity(raw.len());
    for (idx, c) in raw.into_iter().enumerate() {
        let prefix = format!("path_constraints[{idx}]");
        check_unique_constraint_name(names, &c.name, &format!("{prefix}.name"))?;
        if c.target_slot >= slot_count {
            return Err(field_error(
                format!("{prefix}.target_slot"),
                format!("target_slot {} exceeds slot count {slot_count}", c.target_slot),
            ));
        }
        validate_ancestor_ordered_bones(bones, &c.bones, &format!("{prefix}.bones"))?;
        out.push(PathConstraintData2D {
            name: c.name,
            order: c.order,
            skin_required: c.skin_required,
            bones: c.bones,
            target_slot: c.target_slot,
            position_mode: c.position_mode,
            spacing_mode: c.spacing_mode,
            rotate_mode: c.rotate_mode,
            offset_rotation: ensure_finite(c.offset_rotation, &format!("{prefix}.offset_rotation"))?,
            position: ensure_finite(c.position, &format!("{prefix}.position"))?,
            spacing: ensure_finite(c.spacing, &format!("{prefix}.spacing"))?,
            mix_rotate: ensure_finite(c.mix_rotate, &format!("{prefix}.mix_rotate"))?,
            mix_x: ensure_finite(c.mix_x, &format!("{prefix}.mix_x"))?,
            mix_y: ensure_finite(c.mix_y, &format!("{prefix}.mix_y"))?,
        });
    }
    Ok(out)
}

fn build_physics_constraints(
    raw: Vec<PhysicsConstraintDocument>,
    bone_count: u16,
    names: &mut BTreeSet<String>,
) -> Result<Vec<PhysicsConstraintData2D>, AssetRegistryError> {
    let mut out = Vec::with_capacity(raw.len());
    for (idx, c) in raw.into_iter().enumerate() {
        let prefix = format!("physics_constraints[{idx}]");
        check_unique_constraint_name(names, &c.name, &format!("{prefix}.name"))?;
        if c.bone >= bone_count {
            return Err(field_error(
                format!("{prefix}.bone"),
                format!("bone {} exceeds bone count {bone_count}", c.bone),
            ));
        }
        let limit = ensure_finite(c.limit, &format!("{prefix}.limit"))?;
        if limit < 0.0 {
            return Err(field_error(format!("{prefix}.limit"), "must be >= 0"));
        }
        out.push(PhysicsConstraintData2D {
            name: c.name,
            order: c.order,
            skin_required: c.skin_required,
            bone: c.bone,
            inertia: ensure_finite(c.inertia, &format!("{prefix}.inertia"))?,
            strength: ensure_finite(c.strength, &format!("{prefix}.strength"))?,
            damping: ensure_finite(c.damping, &format!("{prefix}.damping"))?,
            mass_inverse: ensure_finite(c.mass_inverse, &format!("{prefix}.mass_inverse"))?,
            wind: ensure_finite(c.wind, &format!("{prefix}.wind"))?,
            gravity: ensure_finite(c.gravity, &format!("{prefix}.gravity"))?,
            mix: ensure_finite(c.mix, &format!("{prefix}.mix"))?,
            limit,
            x: ensure_finite(c.x, &format!("{prefix}.x"))?,
            y: ensure_finite(c.y, &format!("{prefix}.y"))?,
            rotate: ensure_finite(c.rotate, &format!("{prefix}.rotate"))?,
            scale_x: ensure_finite(c.scale_x, &format!("{prefix}.scale_x"))?,
            shear_x: ensure_finite(c.shear_x, &format!("{prefix}.shear_x"))?,
            tx_global: c.tx_global,
            ty_global: c.ty_global,
            rotate_global: c.rotate_global,
            scale_x_global: c.scale_x_global,
            shear_x_global: c.shear_x_global,
            wind_global: c.wind_global,
            gravity_global: c.gravity_global,
            mix_global: c.mix_global,
        });
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn build_default_skin(
    ctx: &ImportExecuteRequest,
    doc: EmbeddedDefaultSkinDocument,
    bone_count: u16,
    slot_count: u16,
    ik_count: u16,
    transform_count: u16,
    path_count: u16,
    physics_count: u16,
) -> Result<StoredSkin2D, AssetRegistryError> {
    validate_index_list(&doc.bones, bone_count, "default_skin.bones")?;
    validate_index_list(&doc.ik_constraints, ik_count, "default_skin.ik_constraints")?;
    validate_index_list(
        &doc.transform_constraints,
        transform_count,
        "default_skin.transform_constraints",
    )?;
    validate_index_list(&doc.path_constraints, path_count, "default_skin.path_constraints")?;
    validate_index_list(
        &doc.physics_constraints,
        physics_count,
        "default_skin.physics_constraints",
    )?;
    let entries = build_stored_skin_entries(ctx, doc.entries, "default_skin.entries", bone_count, slot_count)?;
    Ok(StoredSkin2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: if doc.name.is_empty() {
            default_skin_name()
        } else {
            doc.name
        },
        skeleton: AssetId::NIL,
        bones: doc.bones,
        ik_constraints: doc.ik_constraints,
        transform_constraints: doc.transform_constraints,
        path_constraints: doc.path_constraints,
        physics_constraints: doc.physics_constraints,
        entries,
    })
}

fn validate_index_list(indices: &[u16], limit: u16, field: &str) -> Result<(), AssetRegistryError> {
    for (idx, &value) in indices.iter().enumerate() {
        if value >= limit {
            return Err(field_error(
                format!("{field}[{idx}]"),
                format!("index {value} exceeds count {limit}"),
            ));
        }
    }
    Ok(())
}

fn build_named_subassets(
    ctx: &ImportExecuteRequest,
    raw: Vec<NamedSubassetDocument>,
    field: &str,
) -> Result<Vec<(String, AssetId)>, AssetRegistryError> {
    if raw.len() > MAX_NAMED_SUBASSETS_2D {
        return Err(field_error(
            field,
            format!("count {} exceeds maximum {MAX_NAMED_SUBASSETS_2D}", raw.len()),
        ));
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(raw.len());
    for (idx, item) in raw.into_iter().enumerate() {
        if item.name.is_empty() {
            return Err(field_error(format!("{field}[{idx}].name"), "must not be empty"));
        }
        if !seen.insert(item.name.clone()) {
            return Err(field_error(
                format!("{field}[{idx}].name"),
                format!("duplicate entry '{}'", item.name),
            ));
        }
        let id = resolved_reference(ctx, &format!("{field}[{idx}].asset"), &item.asset)?;
        if id == AssetId::NIL {
            return Err(field_error(
                format!("{field}[{idx}].asset"),
                "asset reference must not resolve to nil",
            ));
        }
        out.push((item.name, id));
    }
    Ok(out)
}

#[cfg(test)]
#[path = "tests/skeleton2d/mod.rs"]
mod tests;
