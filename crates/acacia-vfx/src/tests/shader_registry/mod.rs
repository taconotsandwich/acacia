use super::*;
use crate::curve::{Curve, CurveKey, Gradient};
use crate::effect::{InheritModeDesc, ModifierDesc};
use crate::gpu::variant::ParticleVariantKey;
use glam::{Vec3, Vec4};

/// Every registered variant of every set composes and naga-validates
/// through the shared AOT harness (imports resolve, defines gate cleanly,
/// the composed WGSL parses and fully validates).
#[test]
fn every_registered_variant_validates() {
    for set in SHADER_VARIANT_SETS {
        let variants = acacia_shader::validate_variant_set(set).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(variants.len(), set.define_sets.len());
    }
}

#[test]
fn registry_entries_are_unique() {
    let mut names: Vec<&str> = SHADER_VARIANT_SETS.iter().map(|s| s.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), SHADER_VARIANT_SETS.len(), "duplicate names");

    let mut roots: Vec<&str> = SHADER_VARIANT_SETS.iter().map(|s| s.root_path).collect();
    roots.sort_unstable();
    roots.dedup();
    assert_eq!(roots.len(), SHADER_VARIANT_SETS.len(), "duplicate roots");

    for set in SHADER_VARIANT_SETS {
        let mut sets: Vec<BTreeSet<&str>> = set
            .define_sets
            .iter()
            .map(|d| d.iter().copied().collect())
            .collect();
        let before = sets.len();
        sets.sort();
        sets.dedup();
        assert_eq!(sets.len(), before, "{}: duplicate define set", set.name);
    }
}

/// The registered define sets mirror the runtime call sites: the fixed
/// kernels compile with no defines; the sim kernel registers the base
/// variant, every single-modifier variant, and the full universe.
#[test]
fn registered_define_sets_mirror_runtime_call_sites() {
    for set in [
        &PARTICLE_SPAWN,
        &PARTICLE_COMPACT,
        &BILLBOARD,
        &BILLBOARD_GPU,
    ] {
        assert_eq!(
            set.define_sets,
            &[&[] as &[&str]],
            "{}: compiled exactly once with no defines",
            set.name,
        );
    }

    let registered: Vec<BTreeSet<&str>> = PARTICLE_SIM
        .define_sets
        .iter()
        .map(|d| d.iter().copied().collect())
        .collect();
    assert!(registered.contains(&BTreeSet::new()), "base variant");
    for define in PARTICLE_SIM_DEFINE_UNIVERSE {
        assert!(
            registered.contains(&BTreeSet::from([*define])),
            "single-modifier variant {define} must be registered",
        );
    }
    let universe: BTreeSet<&str> = PARTICLE_SIM_DEFINE_UNIVERSE.iter().copied().collect();
    assert!(registered.contains(&universe), "all-modifiers variant");
    assert_eq!(
        registered.len(),
        2 + PARTICLE_SIM_DEFINE_UNIVERSE.len(),
        "exactly base + singletons + universe",
    );
}

/// [`PARTICLE_SIM_DEFINE_UNIVERSE`] stays in lockstep with
/// [`ParticleVariantKey::from_modifiers`](crate::gpu::ParticleVariantKey::from_modifiers): an effect carrying every
/// GPU-mapped modifier derives exactly the universe. Adding a new `MOD_*`
/// define to the key derivation without registering it here fails this.
#[test]
fn define_universe_matches_variant_key_derivation() {
    use crate::effect::{
        ColorModifier, DragModifier, ForceModifier, GravityModifier, InheritVelocityModifier,
        LimitVelocityModifier, NoiseModifier, RotationModifier, SizeModifier, VelocityModifier,
    };
    use crate::value::{ParticleColor, ParticleValue};
    let mut inherit = InheritVelocityModifier::default();
    inherit.mode = InheritModeDesc::Current;
    let all_modifiers = vec![
        ModifierDesc::Gravity(GravityModifier::new(Vec3::new(0.0, -9.81, 0.0))),
        ModifierDesc::ForceOverLifetime(ForceModifier::new(Vec3::Y)),
        ModifierDesc::VelocityOverLifetime(VelocityModifier::new(Vec3::X)),
        ModifierDesc::LinearDrag(DragModifier::new(0.1)),
        ModifierDesc::Noise(NoiseModifier::default()),
        ModifierDesc::LimitVelocity(LimitVelocityModifier::default()),
        ModifierDesc::InheritVelocity(inherit),
        ModifierDesc::ColorOverLifetime(ColorModifier::new(ParticleColor::gradient(
            Gradient::from_keys(vec![CurveKey::new(0.0, Vec4::ONE)]),
        ))),
        ModifierDesc::SizeOverLifetime(SizeModifier::new(ParticleValue::curve(Curve::constant(
            1.0,
        )))),
        ModifierDesc::RotationOverLifetime(RotationModifier::new(0.0)),
    ];
    let key = ParticleVariantKey::from_modifiers(&all_modifiers);
    let derived: BTreeSet<&str> = key.defines().iter().map(String::as_str).collect();
    let universe: BTreeSet<&str> = PARTICLE_SIM_DEFINE_UNIVERSE.iter().copied().collect();
    assert_eq!(derived, universe);
}

/// A content-driven key that is NOT one of the registered structural sets
/// still composes and validates through [`validate_dynamic_variant`], which
/// is how the AOT build handles the sim kernel's possible modifier subsets.
#[test]
fn dynamic_variant_key_validates_outside_registered_sets() {
    let key = ParticleVariantKey::from_modifiers(&[
        ModifierDesc::Gravity(crate::effect::GravityModifier::new(Vec3::Y)),
        ModifierDesc::LinearDrag(crate::effect::DragModifier::new(0.1)),
    ]);
    let registered: Vec<BTreeSet<&str>> = PARTICLE_SIM
        .define_sets
        .iter()
        .map(|d| d.iter().copied().collect())
        .collect();
    let as_strs: BTreeSet<&str> = key.defines().iter().map(String::as_str).collect();
    assert!(
        !registered.contains(&as_strs),
        "pair keys are intentionally not registered; they exercise the dynamic path",
    );
    validate_dynamic_variant(&PARTICLE_SIM, key.defines()).unwrap_or_else(|e| panic!("{e}"));
}
