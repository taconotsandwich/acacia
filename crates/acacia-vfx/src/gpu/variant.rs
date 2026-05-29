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

use crate::effect::{InheritModeDesc, ModifierDesc};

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
/// - `SubEmitterTrigger`: CPU-coordinated (spec §10 keeps sub-emitters on CPU).
///
/// `ForceOverLifetime` / `VelocityOverLifetime` / `ColorOverLifetime` /
/// `SizeOverLifetime` / `RotationOverLifetime` map to gated blocks that sample a
/// baked curve/gradient LUT uniform (see
/// [`OverLifetimeLuts`](crate::gpu::OverLifetimeLuts)).
fn modifier_define(m: &ModifierDesc) -> Option<&'static str> {
    match m {
        ModifierDesc::Gravity { .. } => Some(MOD_GRAVITY),
        ModifierDesc::ForceOverLifetime { .. } => Some(MOD_FORCE_OVER_LIFETIME),
        ModifierDesc::VelocityOverLifetime { .. } => Some(MOD_VELOCITY_OVER_LIFETIME),
        ModifierDesc::LinearDrag { .. } => Some(MOD_DRAG),
        ModifierDesc::Noise { .. } => Some(MOD_NOISE),
        ModifierDesc::LimitVelocity { .. } => Some(MOD_LIMIT_VELOCITY),
        ModifierDesc::InheritVelocity { mode, .. } => match mode {
            InheritModeDesc::Current => Some(MOD_INHERIT_VELOCITY),
            // Initial inheritance is folded in at spawn, not simulated per frame.
            InheritModeDesc::Initial => None,
        },
        ModifierDesc::ColorOverLifetime { .. } => Some(MOD_COLOR_OVER_LIFETIME),
        ModifierDesc::SizeOverLifetime { .. } => Some(MOD_SIZE_OVER_LIFETIME),
        ModifierDesc::RotationOverLifetime { .. } => Some(MOD_ROTATION_OVER_LIFETIME),
        // No per-particle GPU sim block.
        ModifierDesc::TextureSheetAnimation { .. } | ModifierDesc::SubEmitterTrigger { .. } => None,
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
mod tests {
    use super::*;
    use crate::curve::{Curve, Gradient};
    use glam::{UVec2, Vec3, Vec4};

    #[test]
    fn dispatch_size_ceil_division() {
        assert_eq!(dispatch_size(0, 64), 0);
        assert_eq!(dispatch_size(1, 64), 1);
        assert_eq!(dispatch_size(63, 64), 1);
        assert_eq!(dispatch_size(64, 64), 1);
        assert_eq!(dispatch_size(65, 64), 2);
        assert_eq!(dispatch_size(128, 64), 2);
        assert_eq!(dispatch_size(129, 64), 3);
    }

    #[test]
    fn base_variant_has_no_defines() {
        let key = ParticleVariantKey::from_modifiers(&[]);
        assert!(key.is_base());
        assert!(key.defines().is_empty());
        assert_eq!(key.cache_id(), "base");
    }

    #[test]
    fn variant_key_maps_expected_defines() {
        let mods = vec![
            ModifierDesc::Gravity {
                acceleration: Vec3::new(0.0, -9.81, 0.0),
            },
            ModifierDesc::LinearDrag { drag: 0.5 },
            ModifierDesc::SizeOverLifetime {
                curve: Curve::constant(1.0),
            },
        ];
        let key = ParticleVariantKey::from_modifiers(&mods);
        let defines = key.defines();
        assert_eq!(defines.len(), 3);
        assert!(defines.contains(MOD_GRAVITY));
        assert!(defines.contains(MOD_DRAG));
        assert!(defines.contains(MOD_SIZE_OVER_LIFETIME));
        // Snapshot-style: sorted join is stable and order-independent.
        assert_eq!(
            key.cache_id(),
            "MOD_DRAG+MOD_GRAVITY+MOD_SIZE_OVER_LIFETIME"
        );
    }

    #[test]
    fn variant_key_is_order_independent() {
        let a = ParticleVariantKey::from_modifiers(&[
            ModifierDesc::Gravity {
                acceleration: Vec3::ZERO,
            },
            ModifierDesc::LinearDrag { drag: 0.1 },
        ]);
        let b = ParticleVariantKey::from_modifiers(&[
            ModifierDesc::LinearDrag { drag: 0.1 },
            ModifierDesc::Gravity {
                acceleration: Vec3::ZERO,
            },
        ]);
        assert_eq!(a, b);
        assert_eq!(a.cache_id(), b.cache_id());
    }

    #[test]
    fn duplicate_modifiers_collapse_to_one_define() {
        let key = ParticleVariantKey::from_modifiers(&[
            ModifierDesc::Gravity {
                acceleration: Vec3::Y,
            },
            ModifierDesc::Gravity {
                acceleration: Vec3::X,
            },
        ]);
        assert_eq!(key.defines().len(), 1);
        assert_eq!(key.cache_id(), "MOD_GRAVITY");
    }

    #[test]
    fn non_gpu_modifiers_contribute_no_define() {
        // TextureSheetAnimation (render-time UV) and SubEmitterTrigger
        // (CPU-coordinated) have no per-particle GPU sim block.
        let key = ParticleVariantKey::from_modifiers(&[
            ModifierDesc::TextureSheetAnimation {
                grid: UVec2::new(2, 2),
                frame_curve: Curve::constant(0.0),
                cycles: 1,
            },
            ModifierDesc::SubEmitterTrigger {
                event: crate::effect::SubEmitterEventDesc::Death,
            },
        ]);
        assert!(key.is_base(), "none of these map to a GPU sim block");
    }

    #[test]
    fn force_and_velocity_over_lifetime_map_to_lut_blocks() {
        // Force/Velocity-over-lifetime are now GPU sim blocks (sampling a baked
        // curve LUT uniform), no longer unmapped.
        let key = ParticleVariantKey::from_modifiers(&[
            ModifierDesc::ForceOverLifetime {
                curve: Curve::constant(Vec3::Y),
            },
            ModifierDesc::VelocityOverLifetime {
                curve: Curve::constant(Vec3::X),
            },
        ]);
        assert_eq!(key.defines().len(), 2);
        assert!(key.defines().contains(MOD_FORCE_OVER_LIFETIME));
        assert!(key.defines().contains(MOD_VELOCITY_OVER_LIFETIME));
    }

    #[test]
    fn inherit_velocity_define_depends_on_mode() {
        let initial = ParticleVariantKey::from_modifiers(&[ModifierDesc::InheritVelocity {
            factor: 0.5,
            mode: InheritModeDesc::Initial,
        }]);
        // Initial inheritance is a spawn-time concern: no per-frame sim block.
        assert!(initial.is_base());

        let current = ParticleVariantKey::from_modifiers(&[ModifierDesc::InheritVelocity {
            factor: 0.5,
            mode: InheritModeDesc::Current,
        }]);
        assert!(current.defines().contains(MOD_INHERIT_VELOCITY));
    }

    #[test]
    fn color_and_rotation_and_limit_map() {
        let key = ParticleVariantKey::from_modifiers(&[
            ModifierDesc::ColorOverLifetime {
                gradient: Gradient::from_keys(vec![crate::curve::CurveKey::new(0.0, Vec4::ONE)]),
            },
            ModifierDesc::RotationOverLifetime {
                curve: Curve::constant(0.0),
            },
            ModifierDesc::LimitVelocity {
                max_speed: 10.0,
                damping: 0.5,
            },
            ModifierDesc::Noise {
                frequency: 1.0,
                amplitude: 1.0,
                octaves: 3,
                scroll_speed: 0.1,
            },
        ]);
        assert!(key.defines().contains(MOD_COLOR_OVER_LIFETIME));
        assert!(key.defines().contains(MOD_ROTATION_OVER_LIFETIME));
        assert!(key.defines().contains(MOD_LIMIT_VELOCITY));
        assert!(key.defines().contains(MOD_NOISE));
    }
}
