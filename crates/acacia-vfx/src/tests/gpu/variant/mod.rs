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
    // TextureSheetAnimation is a render-time UV concern with no
    // per-particle GPU sim block.
    let key = ParticleVariantKey::from_modifiers(&[
        ModifierDesc::TextureSheetAnimation {
            grid: UVec2::new(2, 2),
            frame_curve: Curve::constant(0.0),
            cycles: 1,
        },
        ModifierDesc::InheritVelocity {
            factor: 0.5,
            mode: InheritModeDesc::Initial,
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
