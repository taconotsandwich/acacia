use acacia_core::engine::{ToGlam, ToScript};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use acacia_core::{
    AssetId, AssetRef, Color, Entity, SettingBlend, SettingBlock, SettingField, SettingOverride, SettingSchema,
    SettingValue, Vector2, Vector3, Vector4,
};
use glam::DVec4;

use crate::profile_document::{DroppedValue, conflict_error};
use crate::registry::{BlockConflicts, Inventory};
use crate::{ZoneContribution, ZoneError, ZoneErrorCode, ZoneResolveMode, ZoneType};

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
    pub blocks: Arc<Vec<Option<SettingBlock>>>,
    /// The profile's revision the blocks come from; 0 while it is not loaded.
    pub revision: u64,
    /// The values the blocks go without because their types cannot take them.
    pub dropped: Arc<Vec<DroppedValue>>,
}

/// The profile revision whose conflict was last reported for each zone and
/// override type, so that a zone that stays in reach warns once.
pub(crate) type WarnedConflicts = Arc<Mutex<HashMap<(Entity, String), u64>>>;

/// The snapshot data that resolving an override type reads.
#[derive(Clone, Copy)]
pub(crate) struct ResolveSource<'s> {
    pub registry: Option<&'s Arc<std::sync::RwLock<crate::registry::RegistryState>>>,
    pub inventory: &'s Inventory,
    pub profiles: &'s [CompiledProfile],
    pub warned: &'s WarnedConflicts,
}

impl ResolveSource<'_> {
    /// Takes back what `block` of the zone `hit` names did to `values` where
    /// that left fields that do not work together: each such field the block
    /// overrides returns to its value in `before`.
    fn settle(
        &self,
        conflicts: BlockConflicts,
        hit: &RawZoneHit,
        block: &SettingBlock,
        before: &SettingBlock,
        values: &mut SettingBlock,
    ) {
        loop {
            let names = conflicts(values);
            let mut taken_back = false;
            for name in names {
                let index = values.schema().field_index(name).expect("conflicts name schema fields");
                let old = &before.values()[index].value;
                if block.values()[index].overrides && values.values()[index].value != *old {
                    acacia_core::engine::setting_block_values_mut(values)[index]
                        .value
                        .clone_from(old);
                    taken_back = true;
                }
            }
            if !taken_back {
                return;
            }
            self.warn(hit, block, names);
        }
    }

    fn warn(&self, hit: &RawZoneHit, block: &SettingBlock, names: &[&str]) {
        let revision = self.profiles[hit.profile_slot].revision;
        let type_name = &block.schema().type_name;
        let last = self
            .warned
            .lock()
            .expect("zone warnings poisoned")
            .insert((hit.entity, type_name.clone()), revision);
        if last == Some(revision) {
            return;
        }
        let error = conflict_error(names).context(type_name, None);
        for name in names {
            let index = block.schema().field_index(name).expect("conflicts name schema fields");
            if block.values()[index].overrides {
                warn_dropped(hit.entity, hit.profile_id, name, &block.values()[index].value, &error);
            }
        }
    }
}

/// Reports that the zone `zone` applies without the value `value` its profile
/// holds for `field`.
pub(crate) fn warn_dropped(
    zone: Entity,
    profile: AssetId,
    field: &str,
    value: &dyn std::fmt::Debug,
    error: &ZoneError,
) {
    tracing::warn!(
        target: "acacia_zone",
        ?zone,
        ?profile,
        field,
        ?value,
        %error,
        "zone applies without an override value its type cannot take"
    );
}

struct MatchedBlock<'p> {
    hit: &'p RawZoneHit,
    block: &'p SettingBlock,
    resolved_weight: f64,
}

trait WeightedItem {
    fn priority(&self) -> i32;
    fn factor(&self) -> f32;
    fn set_resolved_weight(&mut self, weight: f64);
}

impl WeightedItem for MatchedBlock<'_> {
    fn priority(&self) -> i32 {
        self.hit.priority
    }
    fn factor(&self) -> f32 {
        self.hit.factor
    }
    fn set_resolved_weight(&mut self, weight: f64) {
        self.resolved_weight = weight;
    }
}

impl<T> WeightedItem for ZoneContribution<T> {
    fn priority(&self) -> i32 {
        self.priority
    }
    fn factor(&self) -> f32 {
        self.factor
    }
    fn set_resolved_weight(&mut self, weight: f64) {
        self.resolved_weight = weight;
    }
}

fn check_binding_epoch<T>(
    snap_registry: Option<&Arc<std::sync::RwLock<crate::registry::RegistryState>>>,
    binding: &ZoneType<T>,
    schema: &SettingSchema,
) -> Result<(u64, usize), ZoneError> {
    if let Some(expected_reg) = snap_registry
        && !Arc::ptr_eq(&binding.registry, expected_reg)
    {
        return Err(ZoneError::new(
            ZoneErrorCode::StaleBinding,
            "binding belongs to a different zone registry",
        )
        .context(&schema.type_name, None));
    }
    binding.checked_epoch_and_slot()
}

fn lookup_block<'p, T>(
    snap_inventory: &Inventory,
    profiles: &'p [CompiledProfile],
    profile_slot: usize,
    binding: &ZoneType<T>,
    current_epoch: u64,
    current_slot: usize,
) -> Result<Option<&'p SettingBlock>, ZoneError> {
    let schema = binding.schema_unchecked();
    let Some(profile) = profiles.get(profile_slot) else {
        return Ok(None);
    };
    let slot = if profile.inventory_epoch == current_epoch {
        Some(current_slot)
    } else {
        snap_inventory.slot(&schema.type_name)
    };
    let Some(block) = slot.and_then(|s| profile.blocks.get(s)).and_then(Option::as_ref) else {
        return Ok(None);
    };
    if !Arc::ptr_eq(block.schema_arc(), binding.schema_arc()) && block.schema() != schema {
        return Err(ZoneError::new(
            ZoneErrorCode::SchemaConflict,
            "snapshot profile block schema differs from binding",
        )
        .context(&schema.type_name, None));
    }
    Ok(Some(block))
}

pub(crate) fn resolve_profile_override<T>(
    source: ResolveSource<'_>,
    profile_slot: usize,
    binding: &ZoneType<T>,
) -> Result<Option<T>, ZoneError> {
    let schema = binding.schema_unchecked();
    let (current_epoch, current_slot) = check_binding_epoch(source.registry, binding, schema)?;
    let Some(block) = lookup_block(
        source.inventory,
        source.profiles,
        profile_slot,
        binding,
        current_epoch,
        current_slot,
    )?
    else {
        return Ok(None);
    };
    binding.decode_block_ref(block).map(Some)
}

pub(crate) fn collect_contributions<T>(
    source: ResolveSource<'_>,
    hits: &[RawZoneHit],
    binding: &ZoneType<T>,
    eligibility: Option<&dyn Fn(&T) -> bool>,
) -> Result<Vec<ZoneContribution<T>>, ZoneError> {
    let schema = binding.schema_unchecked();
    let (current_epoch, current_slot) = check_binding_epoch(source.registry, binding, schema)?;
    let mut contributions = Vec::with_capacity(hits.len());
    for hit in hits {
        let Some(block) = lookup_block(
            source.inventory,
            source.profiles,
            hit.profile_slot,
            binding,
            current_epoch,
            current_slot,
        )?
        else {
            continue;
        };
        let value = binding.decode_block_ref(block)?;
        if let Some(predicate) = eligibility
            && !predicate(&value)
        {
            continue;
        }
        contributions.push(ZoneContribution {
            entity: hit.entity,
            profile: AssetRef::new(hit.profile_id),
            priority: hit.priority,
            is_global: hit.is_global,
            factor: hit.factor,
            resolved_weight: f64::from(hit.factor),
            value,
        });
    }
    if binding.resolve_mode() == ZoneResolveMode::Normalized {
        assign_normalized_weights(&mut contributions);
    }
    Ok(contributions)
}

fn assign_normalized_weights<W: WeightedItem>(items: &mut [W]) {
    let mut remaining = 1.0_f64;
    let mut end = items.len();
    while end > 0 {
        let priority = items[end - 1].priority();
        let mut start = end - 1;
        while start > 0 && items[start - 1].priority() == priority {
            start -= 1;
        }
        let group = &mut items[start..end];
        let coverage: f64 = group.iter().map(|item| f64::from(item.factor())).sum();
        let scale = remaining / coverage.max(1.0);
        for item in group.iter_mut() {
            item.set_resolved_weight(f64::from(item.factor()) * scale);
        }
        remaining *= 1.0 - coverage.min(1.0);
        end = start;
    }
}

fn apply_ordered_block(
    schema: &SettingSchema,
    out_values: &mut [SettingOverride<SettingValue>],
    src_values: &[SettingOverride<SettingValue>],
    factor: f32,
) {
    for (field_idx, field_schema) in schema.fields.iter().enumerate() {
        let src = &src_values[field_idx];
        if !src.overrides {
            continue;
        }
        match field_schema.blend {
            SettingBlend::Lerp => {
                out_values[field_idx].value.lerp_in_place(&src.value, factor);
            }
            SettingBlend::Step => {
                if factor >= 0.5 {
                    out_values[field_idx].value.clone_from(&src.value);
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn resolve_contributions<T>(
    source: ResolveSource<'_>,
    hits: &[RawZoneHit],
    binding: &ZoneType<T>,
    base: T,
    eligibility: Option<&dyn Fn(&T) -> bool>,
) -> Result<T, ZoneError> {
    let schema = binding.schema_unchecked();
    let (current_epoch, current_slot) = check_binding_epoch(source.registry, binding, schema)?;
    let mut base_block = binding.encode_value(&base)?;
    if !Arc::ptr_eq(base_block.schema_arc(), binding.schema_arc()) && base_block.schema() != schema {
        return Err(ZoneError::new(
            ZoneErrorCode::SchemaConflict,
            "base field block schema differs from binding",
        )
        .context(&schema.type_name, None));
    }
    if hits.is_empty() {
        return Ok(base);
    }

    let conflicts = source
        .inventory
        .slot(&schema.type_name)
        .and_then(|slot| source.inventory.conflicts[slot]);
    let mut before = conflicts.map(|conflicts| (conflicts, base_block.clone()));

    if binding.resolve_mode() == ZoneResolveMode::Ordered && eligibility.is_none() {
        let mut any_hit = false;
        for hit in hits {
            let Some(block) = lookup_block(
                source.inventory,
                source.profiles,
                hit.profile_slot,
                binding,
                current_epoch,
                current_slot,
            )?
            else {
                continue;
            };
            any_hit = true;
            apply_ordered_block(
                schema,
                acacia_core::engine::setting_block_values_mut(&mut base_block),
                block.values(),
                hit.factor,
            );
            if let Some((conflicts, before)) = &mut before {
                source.settle(*conflicts, hit, block, before, &mut base_block);
                before.clone_from(&base_block);
            }
        }
        if !any_hit {
            return Ok(base);
        }
        return binding.decode_value(base_block);
    }

    let mut matched = Vec::with_capacity(hits.len());
    for hit in hits {
        let Some(block) = lookup_block(
            source.inventory,
            source.profiles,
            hit.profile_slot,
            binding,
            current_epoch,
            current_slot,
        )?
        else {
            continue;
        };
        if let Some(predicate) = eligibility {
            let value = binding.decode_block_ref(block)?;
            if !predicate(&value) {
                continue;
            }
        }
        matched.push(MatchedBlock {
            hit,
            block,
            resolved_weight: f64::from(hit.factor),
        });
    }
    if matched.is_empty() {
        return Ok(base);
    }

    match binding.resolve_mode() {
        ZoneResolveMode::Ordered => {
            for item in &matched {
                apply_ordered_block(
                    schema,
                    acacia_core::engine::setting_block_values_mut(&mut base_block),
                    item.block.values(),
                    item.hit.factor,
                );
                if let Some((conflicts, before)) = &mut before {
                    source.settle(*conflicts, item.hit, item.block, before, &mut base_block);
                    before.clone_from(&base_block);
                }
            }
        }
        ZoneResolveMode::Normalized => {
            assign_normalized_weights(&mut matched);
            for (field_idx, field_schema) in schema.fields.iter().enumerate() {
                match field_schema.blend {
                    SettingBlend::Lerp => {
                        if let Some(next) =
                            normalized_lerp(&base_block.values()[field_idx].value, &matched, field_idx, field_schema)
                        {
                            acacia_core::engine::setting_block_values_mut(&mut base_block)[field_idx].value = next;
                        }
                    }
                    SettingBlend::Step => {
                        normalized_step(
                            &mut acacia_core::engine::setting_block_values_mut(&mut base_block)[field_idx].value,
                            &matched,
                            field_idx,
                        );
                    }
                    _ => {}
                }
            }
            if let Some((conflicts, before)) = &before {
                for item in matched.iter().rev() {
                    source.settle(*conflicts, item.hit, item.block, before, &mut base_block);
                }
            }
        }
    }

    binding.decode_value(base_block)
}

fn clamp_scalar_to_range(value: f64, schema: &SettingField) -> f32 {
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

fn normalized_lerp(
    base: &SettingValue,
    matched: &[MatchedBlock<'_>],
    field_idx: usize,
    schema: &SettingField,
) -> Option<SettingValue> {
    let mut weight_sum = 0.0_f64;
    for item in matched {
        if item.block.values()[field_idx].overrides {
            weight_sum += item.resolved_weight;
        }
    }
    if weight_sum == 0.0 && !matched.iter().any(|item| item.block.values()[field_idx].overrides) {
        return None;
    }
    let base_weight = (1.0 - weight_sum).max(0.0);
    match base {
        SettingValue::Float(b) => {
            let mut acc = f64::from(*b) * base_weight;
            for item in matched {
                let src = &item.block.values()[field_idx];
                if src.overrides
                    && let SettingValue::Float(v) = src.value
                {
                    acc += f64::from(v) * item.resolved_weight;
                }
            }
            Some(SettingValue::Float(clamp_scalar_to_range(acc, schema)))
        }
        SettingValue::Vector2(b) => {
            let mut acc = b.to_glam().as_dvec2() * base_weight;
            for item in matched {
                let src = &item.block.values()[field_idx];
                if src.overrides
                    && let SettingValue::Vector2(v) = src.value
                {
                    acc += v.to_glam().as_dvec2() * item.resolved_weight;
                }
            }
            Some(SettingValue::Vector2(Vector2::new(
                clamp_scalar_to_range(acc.x, schema),
                clamp_scalar_to_range(acc.y, schema),
            )))
        }
        SettingValue::Vector3(b) => {
            let mut acc = b.to_glam().as_dvec3() * base_weight;
            for item in matched {
                let src = &item.block.values()[field_idx];
                if src.overrides
                    && let SettingValue::Vector3(v) = src.value
                {
                    acc += v.to_glam().as_dvec3() * item.resolved_weight;
                }
            }
            Some(SettingValue::Vector3(Vector3::new(
                clamp_scalar_to_range(acc.x, schema),
                clamp_scalar_to_range(acc.y, schema),
                clamp_scalar_to_range(acc.z, schema),
            )))
        }
        SettingValue::Vector4(b) => {
            let mut acc = b.to_glam().as_dvec4() * base_weight;
            for item in matched {
                let src = &item.block.values()[field_idx];
                if src.overrides
                    && let SettingValue::Vector4(v) = src.value
                {
                    acc += v.to_glam().as_dvec4() * item.resolved_weight;
                }
            }
            Some(SettingValue::Vector4(Vector4::new(
                clamp_scalar_to_range(acc.x, schema),
                clamp_scalar_to_range(acc.y, schema),
                clamp_scalar_to_range(acc.z, schema),
                clamp_scalar_to_range(acc.w, schema),
            )))
        }
        SettingValue::Color(b) => {
            let mut acc: DVec4 = b.to_linear().to_glam().as_dvec4() * base_weight;
            for item in matched {
                let src = &item.block.values()[field_idx];
                if src.overrides
                    && let SettingValue::Color(v) = src.value
                {
                    acc += v.to_linear().to_glam().as_dvec4() * item.resolved_weight;
                }
            }
            Some(SettingValue::Color(Color::from_linear(acc.as_vec4().to_script())))
        }
        _ => None,
    }
}

fn normalized_step(base: &mut SettingValue, matched: &[MatchedBlock<'_>], field_idx: usize) {
    let mut sum_s = 0.0_f64;
    for item in matched {
        if item.block.values()[field_idx].overrides {
            sum_s += item.resolved_weight;
        }
    }
    let base_weight = (1.0 - sum_s).max(0.0);
    let mut winner: Option<(usize, f64)> = None;
    for (idx, item) in matched.iter().enumerate() {
        if !item.block.values()[field_idx].overrides {
            continue;
        }
        let w = item.resolved_weight;
        if w >= 0.5 && w >= base_weight && winner.is_none_or(|(_, best_w)| w >= best_w) {
            winner = Some((idx, w));
        }
    }
    if let Some((idx, _)) = winner {
        base.clone_from(&matched[idx].block.values()[field_idx].value);
    }
}
