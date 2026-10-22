//! Static validation: the embedded WGSL shader source parses and validates
//! without GPU access, driven by the crate's shader variant registry
//! ([`acacia_tilemap::TILEMAP_SHADER_VARIANTS`]) through
//! `acacia_shader::validate_variant_set`.
//!
//! Catches WGSL syntax errors and basic semantic errors (undeclared
//! identifiers, type mismatches, malformed bind-group layouts) without
//! requiring a wgpu adapter, plus a shader fed to wgpu but missing from
//! the registry. The full GPU pipeline + draw smoke test lives in
//! `tests/pixel_snapshot.rs`.

use acacia_shader::validate_variant_set;
use acacia_tilemap::{TILEMAP_SHADER_SRC, TILEMAP_SHADER_VARIANTS};

/// The registry must cover exactly the module `pipeline.rs` feeds to wgpu,
/// for display and scene-referred targets and lit passes, and each entry's
/// source must be the fed constant, not a stale copy.
#[test]
fn registry_covers_the_tilemap_shader() {
    let entries: Vec<(&str, &str)> = TILEMAP_SHADER_VARIANTS
        .iter()
        .map(|set| (set.name, set.root_source))
        .collect();
    assert_eq!(
        entries,
        [
            ("tilemap", TILEMAP_SHADER_SRC),
            ("tilemap_scene_referred", TILEMAP_SHADER_SRC),
            ("tilemap_lit", TILEMAP_SHADER_SRC),
        ]
    );
}

#[test]
fn every_registered_variant_composes_and_validates() {
    for set in TILEMAP_SHADER_VARIANTS {
        let variants = validate_variant_set(set).unwrap_or_else(|err| panic!("{err}"));
        assert_eq!(
            variants.len(),
            set.define_sets.len(),
            "'{}' must yield one composed variant per define set",
            set.name
        );
    }
}
