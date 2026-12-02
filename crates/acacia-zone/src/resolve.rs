use std::sync::Arc;

use acacia_core::{AssetId, AssetRef, Color, Entity};
use glam::{DVec4, Vec2, Vec3, Vec4};

use crate::registry::Inventory;
use crate::{
    ZoneBlend, ZoneContribution, ZoneError, ZoneErrorCode, ZoneFieldBlock, ZoneFieldSchema, ZoneFieldValue,
    ZoneResolveMode, ZoneType,
};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RawZoneHit {
    pub entity: Entity,
    pub profile_id: AssetId,
    pub profile_slot: usize,
    pub priority: i32,
    pub is_global: bool,
    pub factor: f32,
}

#[derive(Clone)]
pub(crate) struct CompiledProfile {
    pub profile_id: AssetId,
    pub inventory_epoch: u64,
    pub blocks: Arc<Vec<Option<ZoneFieldBlock>>>,
}

struct MatchedHit<'p, T> {
    hit: RawZoneHit,
    block: &'p ZoneFieldBlock,
    value: T,
    resolved_weight: f64,
}

pub(crate) fn collect_contributions<T>(
    snap_registry: Option<&Arc<std::sync::RwLock<crate::registry::RegistryState>>>,
    snap_inventory: &Inventory,
    profiles: &[CompiledProfile],
    hits: &[RawZoneHit],
    binding: &ZoneType<T>,
    eligibility: Option<&dyn Fn(&T) -> bool>,
) -> Result<Vec<ZoneContribution<T>>, ZoneError> {
    let matched = collect_matched(snap_registry, snap_inventory, profiles, hits, binding, eligibility)?;
    Ok(into_public_contributions(matched))
}

fn collect_matched<'p, T>(
    snap_registry: Option<&Arc<std::sync::RwLock<crate::registry::RegistryState>>>,
    snap_inventory: &Inventory,
    profiles: &'p [CompiledProfile],
    hits: &[RawZoneHit],
    binding: &ZoneType<T>,
    eligibility: Option<&dyn Fn(&T) -> bool>,
) -> Result<Vec<MatchedHit<'p, T>>, ZoneError> {
    let schema = binding.schema_unchecked();
    if let Some(expected_reg) = snap_registry
        && !Arc::ptr_eq(&binding.registry, expected_reg)
    {
        return Err(ZoneError::new(
            ZoneErrorCode::StaleBinding,
            "binding belongs to a different zone registry",
        )
        .context(&schema.type_name, None));
    }
    let (current_epoch, current_slot) = binding.checked_epoch_and_slot()?;

    let mut matched = Vec::new();
    for hit in hits {
        let profile = &profiles[hit.profile_slot];
        let slot = if profile.inventory_epoch == current_epoch {
            Some(current_slot)
        } else {
            snap_inventory.slot(&schema.type_name)
        };
        let Some(block) = slot.and_then(|s| profile.blocks.get(s)).and_then(Option::as_ref) else {
            continue;
        };
        if block.schema() != schema {
            return Err(ZoneError::new(
                ZoneErrorCode::SchemaConflict,
                "snapshot profile block schema differs from binding",
            )
            .context(&schema.type_name, None));
        }
        let value = binding.decode_value(block)?;
        if let Some(predicate) = eligibility
            && !predicate(&value)
        {
            continue;
        }
        matched.push(MatchedHit {
            hit: hit.clone(),
            block,
            value,
            resolved_weight: f64::from(hit.factor),
        });
    }

    if schema.resolve_mode == ZoneResolveMode::Normalized {
        assign_normalized_weights(&mut matched);
    }

    Ok(matched)
}

fn assign_normalized_weights<T>(items: &mut [MatchedHit<'_, T>]) {
    let mut remaining = 1.0_f64;
    let mut end = items.len();
    while end > 0 {
        let priority = items[end - 1].hit.priority;
        let mut start = end - 1;
        while start > 0 && items[start - 1].hit.priority == priority {
            start -= 1;
        }
        let group = &mut items[start..end];
        let coverage: f64 = group.iter().map(|item| f64::from(item.hit.factor)).sum();
        let scale = remaining / coverage.max(1.0);
        for item in group.iter_mut() {
            item.resolved_weight = f64::from(item.hit.factor) * scale;
        }
        remaining *= 1.0 - coverage.min(1.0);
        end = start;
    }
}

pub(crate) fn resolve_contributions<T>(
    snap_registry: Option<&Arc<std::sync::RwLock<crate::registry::RegistryState>>>,
    snap_inventory: &Inventory,
    profiles: &[CompiledProfile],
    hits: &[RawZoneHit],
    binding: &ZoneType<T>,
    base: T,
    eligibility: Option<&dyn Fn(&T) -> bool>,
) -> Result<T, ZoneError> {
    let schema = binding.schema_unchecked();
    let matched = collect_matched(snap_registry, snap_inventory, profiles, hits, binding, eligibility)?;
    let base_block = binding.encode_value(&base)?;
    if base_block.schema() != schema {
        return Err(ZoneError::new(
            ZoneErrorCode::SchemaConflict,
            "base field block schema differs from binding",
        )
        .context(&schema.type_name, None));
    }
    if matched.is_empty() {
        return Ok(base);
    }

    let mut out_values = base_block.values.clone();
    match schema.resolve_mode {
        ZoneResolveMode::Ordered => {
            for item in &matched {
                for (field_idx, field_schema) in schema.fields.iter().enumerate() {
                    let src = &item.block.values[field_idx];
                    if !src.overrides {
                        continue;
                    }
                    match field_schema.blend {
                        ZoneBlend::Lerp => {
                            out_values[field_idx].value = out_values[field_idx].value.lerp(&src.value, item.hit.factor);
                        }
                        ZoneBlend::Step => {
                            if item.hit.factor >= 0.5 {
                                out_values[field_idx].value = src.value.clone();
                            }
                        }
                    }
                }
            }
        }
        ZoneResolveMode::Normalized => {
            for (field_idx, field_schema) in schema.fields.iter().enumerate() {
                match field_schema.blend {
                    ZoneBlend::Lerp => {
                        out_values[field_idx].value =
                            normalized_lerp(&out_values[field_idx].value, &matched, field_idx, field_schema);
                    }
                    ZoneBlend::Step => {
                        out_values[field_idx].value =
                            normalized_step(&out_values[field_idx].value, &matched, field_idx);
                    }
                }
            }
        }
    }

    let resolved_block = ZoneFieldBlock {
        schema: base_block.schema,
        values: out_values,
    };
    binding.decode_value(&resolved_block)
}

fn clamp_scalar_to_range(value: f64, schema: &ZoneFieldSchema) -> f32 {
    let mut v = value;
    if let Some(range) = schema.range {
        if let Some(min) = range.min {
            v = v.max(min);
        }
        if let Some(max) = range.max {
            v = v.min(max);
        }
    }
    let out = v as f32;
    if let Some(range) = schema.range {
        let mut clamped = out;
        if let Some(min) = range.min {
            clamped = clamped.max(min as f32);
        }
        if let Some(max) = range.max {
            clamped = clamped.min(max as f32);
        }
        return clamped;
    }
    out
}

fn normalized_lerp<T>(
    base: &ZoneFieldValue,
    matched: &[MatchedHit<'_, T>],
    field_idx: usize,
    schema: &ZoneFieldSchema,
) -> ZoneFieldValue {
    let mut weight_sum = 0.0_f64;
    for item in matched {
        if item.block.values[field_idx].overrides {
            weight_sum += item.resolved_weight;
        }
    }
    if weight_sum == 0.0 && !matched.iter().any(|item| item.block.values[field_idx].overrides) {
        return base.clone();
    }
    let base_weight = (1.0 - weight_sum).max(0.0);
    match base {
        ZoneFieldValue::F32(b) => {
            let mut acc = f64::from(*b) * base_weight;
            for item in matched {
                let src = &item.block.values[field_idx];
                if src.overrides
                    && let ZoneFieldValue::F32(v) = src.value
                {
                    acc += f64::from(v) * item.resolved_weight;
                }
            }
            ZoneFieldValue::F32(clamp_scalar_to_range(acc, schema))
        }
        ZoneFieldValue::Vec2(b) => {
            let mut acc = b.as_dvec2() * base_weight;
            for item in matched {
                let src = &item.block.values[field_idx];
                if src.overrides
                    && let ZoneFieldValue::Vec2(v) = src.value
                {
                    acc += v.as_dvec2() * item.resolved_weight;
                }
            }
            ZoneFieldValue::Vec2(Vec2::new(
                clamp_scalar_to_range(acc.x, schema),
                clamp_scalar_to_range(acc.y, schema),
            ))
        }
        ZoneFieldValue::Vec3(b) => {
            let mut acc = b.as_dvec3() * base_weight;
            for item in matched {
                let src = &item.block.values[field_idx];
                if src.overrides
                    && let ZoneFieldValue::Vec3(v) = src.value
                {
                    acc += v.as_dvec3() * item.resolved_weight;
                }
            }
            ZoneFieldValue::Vec3(Vec3::new(
                clamp_scalar_to_range(acc.x, schema),
                clamp_scalar_to_range(acc.y, schema),
                clamp_scalar_to_range(acc.z, schema),
            ))
        }
        ZoneFieldValue::Vec4(b) => {
            let mut acc = b.as_dvec4() * base_weight;
            for item in matched {
                let src = &item.block.values[field_idx];
                if src.overrides
                    && let ZoneFieldValue::Vec4(v) = src.value
                {
                    acc += v.as_dvec4() * item.resolved_weight;
                }
            }
            ZoneFieldValue::Vec4(Vec4::new(
                clamp_scalar_to_range(acc.x, schema),
                clamp_scalar_to_range(acc.y, schema),
                clamp_scalar_to_range(acc.z, schema),
                clamp_scalar_to_range(acc.w, schema),
            ))
        }
        ZoneFieldValue::Color(b) => {
            let mut acc: DVec4 = b.to_linear().as_dvec4() * base_weight;
            for item in matched {
                let src = &item.block.values[field_idx];
                if src.overrides
                    && let ZoneFieldValue::Color(v) = src.value
                {
                    acc += v.to_linear().as_dvec4() * item.resolved_weight;
                }
            }
            ZoneFieldValue::Color(Color::from_linear(acc.as_vec4()))
        }
        _ => base.clone(),
    }
}

fn normalized_step<T>(base: &ZoneFieldValue, matched: &[MatchedHit<'_, T>], field_idx: usize) -> ZoneFieldValue {
    let mut sum_s = 0.0_f64;
    for item in matched {
        if item.block.values[field_idx].overrides {
            sum_s += item.resolved_weight;
        }
    }
    let base_weight = (1.0 - sum_s).max(0.0);
    let mut winner: Option<(usize, f64)> = None;
    for (idx, item) in matched.iter().enumerate() {
        if !item.block.values[field_idx].overrides {
            continue;
        }
        let w = item.resolved_weight;
        if w >= 0.5 && w >= base_weight && winner.is_none_or(|(_, best_w)| w >= best_w) {
            winner = Some((idx, w));
        }
    }
    match winner {
        Some((idx, _)) => matched[idx].block.values[field_idx].value.clone(),
        None => base.clone(),
    }
}

fn into_public_contributions<T>(matched: Vec<MatchedHit<'_, T>>) -> Vec<ZoneContribution<T>> {
    matched
        .into_iter()
        .map(|item| ZoneContribution {
            source: item.hit.entity,
            profile: AssetRef::new(item.hit.profile_id),
            priority: item.hit.priority,
            is_global: item.hit.is_global,
            factor: item.hit.factor,
            resolved_weight: item.resolved_weight,
            value: item.value,
        })
        .collect()
}
