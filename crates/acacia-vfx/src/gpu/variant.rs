//! Shader-variant keying for the GPU simulation uber-shader.
//!
//! Each unique set of active modifiers selects one compiled variant of
//! `particle_sim.wgsl` (spec §10 "GPU Modifier System"). The variant is
//! identified by the set of `MOD_*` defines fed to the shader preprocessor
//! ([`acacia_shader::preprocess`]). [`ParticleVariantKey`] derives that set from
//! an effect's [`ModifierDesc`] list deterministically: the same modifiers (in
//! any order) always produce the same defines and the same stable key, so the
//! variant cache hits across emitters and frames.

use std::collections::BTreeSet;

use crate::effect::{InheritModeDesc, ModifierDesc, ParticleEffect};

/// `#ifdef` symbol enabling the gravity / constant-acceleration block.
pub const MOD_GRAVITY: &str = "MOD_GRAVITY";
/// `#ifdef` symbol enabling the force-over-lifetime block (`vel += curve(t)*dt`).
pub const MOD_FORCE_OVER_LIFETIME: &str = "MOD_FORCE_OVER_LIFETIME";
/// `#ifdef` symbol enabling the velocity-over-lifetime block (`vel += curve(t)`).
pub const MOD_VELOCITY_OVER_LIFETIME: &str = "MOD_VELOCITY_OVER_LIFETIME";
/// `#ifdef` symbol enabling the linear-drag block.
pub const MOD_DRAG: &str = "MOD_DRAG";
/// `#ifdef` symbol enabling the curl-noise turbulence block.
pub const MOD_NOISE: &str = "MOD_NOISE";
/// `#ifdef` symbol enabling the speed-limit block.
pub const MOD_LIMIT_VELOCITY: &str = "MOD_LIMIT_VELOCITY";
/// `#ifdef` symbol enabling the per-frame inherited-velocity block.
pub const MOD_INHERIT_VELOCITY: &str = "MOD_INHERIT_VELOCITY";
/// `#ifdef` symbol enabling the color-over-lifetime block.
pub const MOD_COLOR_OVER_LIFETIME: &str = "MOD_COLOR_OVER_LIFETIME";
/// `#ifdef` symbol enabling the size-over-lifetime block.
pub const MOD_SIZE_OVER_LIFETIME: &str = "MOD_SIZE_OVER_LIFETIME";
/// `#ifdef` symbol enabling the rotation-over-lifetime block.
pub const MOD_ROTATION_OVER_LIFETIME: &str = "MOD_ROTATION_OVER_LIFETIME";

/// The `MOD_*` define a modifier descriptor maps to in the sim uber-shader, or
/// `None` for modifiers the GPU sim does not implement as a per-particle block
/// (these are CPU-side or spawn-time concerns):
///
/// - `InheritVelocity { Initial }`: applied at spawn, not per-frame.
/// - `TextureSheetAnimation`: a render-time UV concern.
///
/// `ForceOverLifetime` / `VelocityOverLifetime` / `ColorOverLifetime` /
/// `SizeOverLifetime` / `RotationOverLifetime` map to gated blocks that sample a
/// baked curve/gradient LUT uniform (see
/// [`OverLifetimeLuts`](crate::gpu::OverLifetimeLuts)).
fn modifier_define(m: &ModifierDesc) -> Option<&'static str> {
    match m {
        ModifierDesc::Gravity(_) => Some(MOD_GRAVITY),
        ModifierDesc::ForceOverLifetime(_) => Some(MOD_FORCE_OVER_LIFETIME),
        ModifierDesc::VelocityOverLifetime(_) => Some(MOD_VELOCITY_OVER_LIFETIME),
        ModifierDesc::LinearDrag(_) => Some(MOD_DRAG),
        ModifierDesc::Noise(_) => Some(MOD_NOISE),
        ModifierDesc::LimitVelocity(_) => Some(MOD_LIMIT_VELOCITY),
        ModifierDesc::InheritVelocity(m) => match m.mode {
            InheritModeDesc::Current => Some(MOD_INHERIT_VELOCITY),
            // Initial inheritance is folded in at spawn, not simulated per frame.
            InheritModeDesc::Initial => None,
        },
        ModifierDesc::ColorOverLifetime(_) => Some(MOD_COLOR_OVER_LIFETIME),
        ModifierDesc::SizeOverLifetime(_) => Some(MOD_SIZE_OVER_LIFETIME),
        ModifierDesc::RotationOverLifetime(_) => Some(MOD_ROTATION_OVER_LIFETIME),
        // No per-particle GPU sim block.
        ModifierDesc::TextureSheetAnimation(_) => None,
    }
}

/// A stable identity for one sim-shader variant: the sorted, de-duplicated set
/// of `MOD_*` defines for an effect's active modifiers.
///
/// Built with [`from_modifiers`](Self::from_modifiers). Because the defines live
/// in a [`BTreeSet`], the key is independent of modifier order and of duplicate
/// modifiers of the same kind — two effects with the same *set* of GPU-relevant
/// modifiers share a variant.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ParticleVariantKey {
    defines: BTreeSet<String>,
}

impl ParticleVariantKey {
    /// Derive the variant key of `effect`.
    pub fn from_effect(effect: &ParticleEffect) -> Self {
        Self::from_modifiers(&effect.modifiers)
    }

    /// Derive the variant key from an effect's modifier descriptors.
    pub fn from_modifiers(modifiers: &[ModifierDesc]) -> Self {
        let mut defines = BTreeSet::new();
        for m in modifiers {
            if let Some(def) = modifier_define(m) {
                defines.insert(def.to_string());
            }
        }
        Self { defines }
    }

    /// The set of `MOD_*` defines, ready to hand to
    /// [`acacia_shader::preprocess`].
    pub fn defines(&self) -> &BTreeSet<String> {
        &self.defines
    }

    /// `true` when no GPU modifier is active (the base variant: age + integrate
    /// only).
    pub fn is_base(&self) -> bool {
        self.defines.is_empty()
    }

    /// A short, stable string id for this variant (defines joined by `+`, or
    /// `"base"`). Suitable as a cache key suffix / shader label.
    pub fn cache_id(&self) -> String {
        if self.defines.is_empty() {
            "base".to_string()
        } else {
            self.defines
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join("+")
        }
    }
}

/// Number of workgroups needed to cover `count` items at `workgroup_size`
/// threads each: `ceil(count / workgroup_size)`.
///
/// Zero items -> zero workgroups (the dispatch is skipped). Used to size every
/// spawn/simulate/compact dispatch (spec's `dispatch_size`).
#[inline]
pub fn dispatch_size(count: u32, workgroup_size: u32) -> u32 {
    debug_assert!(workgroup_size > 0, "workgroup_size must be non-zero");
    if count == 0 || workgroup_size == 0 {
        return 0;
    }
    count.div_ceil(workgroup_size)
}

/// The standard particle compute workgroup size (one thread per particle),
/// matching `@workgroup_size(64)` in the WGSL kernels.
pub const WORKGROUP_SIZE: u32 = 64;

#[cfg(test)]
#[path = "../tests/gpu/variant/mod.rs"]
mod tests;
