//! Static validation: every embedded sprite WGSL module parses and
//! validates without GPU access, driven by the crate's shader variant
//! registry ([`acacia_render2d::RENDER2D_SHADER_VARIANTS`]) through
//! `acacia_shader::validate_variant_set`.
//!
//! Catches WGSL syntax errors and basic semantic errors (undeclared
//! identifiers, type mismatches, malformed bind-group layouts) without
//! requiring a wgpu adapter, plus a shader fed to wgpu but missing from
//! the registry. The full GPU pipeline + draw smoke test lives in
//! `tests/draw_smoke.rs`.

use acacia_render2d::{RENDER2D_SHADER_VARIANTS, SPRITE_CULL_SHADER_SRC, SPRITE_LIT_SHADER_SRC, SPRITE_SHADER_SRC};
use acacia_shader::validate_variant_set;

/// The registry must cover exactly the modules `pipeline.rs` feeds to
/// wgpu, and each entry's source must be the fed constant, not a stale
/// copy.
#[test]
fn registry_covers_every_sprite_module() {
    let entries: Vec<(&str, &str)> = RENDER2D_SHADER_VARIANTS
        .iter()
        .map(|set| (set.name, set.root_source))
        .collect();
    assert_eq!(
        entries,
        [
            ("sprite", SPRITE_SHADER_SRC),
            ("sprite_cull", SPRITE_CULL_SHADER_SRC),
            ("sprite_lit", SPRITE_LIT_SHADER_SRC),
            ("sprite_world_lit", SPRITE_LIT_SHADER_SRC),
        ]
    );
}

#[test]
fn every_registered_variant_composes_and_validates() {
    for set in RENDER2D_SHADER_VARIANTS {
        let variants = validate_variant_set(set).unwrap_or_else(|err| panic!("{err}"));
        assert_eq!(
            variants.len(),
            set.define_sets.len(),
            "'{}' must yield one composed variant per define set",
            set.name
        );
    }
}
