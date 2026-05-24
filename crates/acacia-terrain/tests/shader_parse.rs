//! Static validation: every composed terrain WGSL module parses and
//! validates against naga without a GPU adapter.
//!
//! Catches:
//! - WGSL syntax errors
//! - Undeclared identifiers (e.g. forgetting to include
//!   `TERRAIN_COMMON_WGSL` before an entry-point file)
//! - Type mismatches across stages
//! - Malformed bind-group / location decorations
//!
//! What it does NOT catch:
//! - Runtime mistakes (wrong texture format, mip selection, sampler
//!   filter clamp behaviour)
//! - GPU driver / backend specific issues
//!
//! Those land with `tests/gpu_snapshot.rs` (slice 5c) which requires
//! a real wgpu adapter.

use acacia_terrain::{TERRAIN_DEBUG_WGSL, TERRAIN_GBUFFER_WGSL, TERRAIN_SHADOW_WGSL};
use naga::valid::{Capabilities, ValidationFlags, Validator};

fn parse_and_validate(label: &str, source: &str) {
    let module = naga::front::wgsl::parse_str(source)
        .unwrap_or_else(|err| panic!("{label} failed to parse: {err}"));
    let mut validator = Validator::new(ValidationFlags::all(), Capabilities::all());
    validator
        .validate(&module)
        .unwrap_or_else(|err| panic!("{label} failed naga validation: {err:?}"));
}

#[test]
fn terrain_gbuffer_wgsl_parses_and_validates() {
    parse_and_validate("TERRAIN_GBUFFER_WGSL", TERRAIN_GBUFFER_WGSL);
}

#[test]
fn terrain_shadow_wgsl_parses_and_validates() {
    parse_and_validate("TERRAIN_SHADOW_WGSL", TERRAIN_SHADOW_WGSL);
}

#[test]
fn terrain_debug_wgsl_parses_and_validates() {
    parse_and_validate("TERRAIN_DEBUG_WGSL", TERRAIN_DEBUG_WGSL);
}

/// The fragment splatmap sample must resolve the per-tile slot before
/// indexing the splatmap array, otherwise every tile renders slot 0's
/// splat (the slice-5 single-tile bug). The CPU upload writes chunk
/// `c` of slot `s` to array layer `splatmap_layer_index(s, c) =
/// s * SPLATMAP_CHUNKS_PER_TILE + c` (see `upload::splatmap_layer_index`).
/// The fragment shader's `splatmap_array_layer` helper must use the
/// same formula and feed it into the `textureSample(splatmap_tex, ...)`
/// call. This test guards the indexing convention from regressing
/// back to chunk-as-layer (which silently breaks multi-tile splat).
#[test]
fn gbuffer_fragment_resolves_splatmap_slot_per_fragment() {
    let source = TERRAIN_GBUFFER_WGSL;
    assert!(
        source.contains("fn splatmap_array_layer(slot: u32, chunk: u32) -> u32"),
        "missing splatmap_array_layer helper — fragment splatmap sampling must \
         compute `slot * SPLATMAP_CHUNKS_PER_SLOT + chunk` via this helper"
    );
    assert!(
        source.contains("slot * SPLATMAP_CHUNKS_PER_SLOT + chunk"),
        "splatmap_array_layer must implement the same indexing as \
         crate::upload::splatmap_layer_index"
    );
    assert!(
        source.contains("const SPLATMAP_CHUNKS_PER_SLOT: u32 = 4u"),
        "SPLATMAP_CHUNKS_PER_SLOT must mirror crate::upload::SPLATMAP_CHUNKS_PER_TILE = 4"
    );
    assert!(
        source.contains("let splat_slot = lookup_tile_slot(world_xz)"),
        "fragment shader must look up the tile slot per-fragment before \
         sampling splatmap_tex, otherwise multi-tile terrains render slot 0 only"
    );
    assert!(
        source.contains("splatmap_array_layer(splat_slot, chunk)"),
        "fragment splatmap textureSample must use splatmap_array_layer(slot, chunk)"
    );
    // Sanity: SPLATMAP_CHUNKS_PER_TILE (Rust) must equal
    // SPLATMAP_CHUNKS_PER_SLOT (WGSL). The constants are defined in
    // different crates / files so a manual drift would otherwise be
    // invisible until a multi-tile splat test fails at runtime.
    assert_eq!(
        acacia_terrain::SPLATMAP_CHUNKS_PER_TILE,
        4,
        "Rust SPLATMAP_CHUNKS_PER_TILE must equal WGSL SPLATMAP_CHUNKS_PER_SLOT \
         (both 4 per spec §3 Splatmap Format)"
    );
}

/// The `lookup_tile_slot` / `sample_height_multitile` helpers must be
/// visible to both the vertex and the fragment stage of the gbuffer
/// pipeline so the per-fragment normal central-difference and the
/// per-fragment splat sampling agree on the tile slot lookup. The
/// shadow / debug pipelines do not bind the slot map and must not pull
/// in these helpers — guarding against accidentally widening the
/// shared common module to reference `tile_slot_map`.
#[test]
fn slot_map_helpers_live_in_gbuffer_only() {
    assert!(
        TERRAIN_GBUFFER_WGSL.contains("fn lookup_tile_slot(world_xz: vec2<f32>) -> u32"),
        "gbuffer module must declare lookup_tile_slot (shared by vertex and fragment)"
    );
    assert!(
        TERRAIN_GBUFFER_WGSL.contains("fn sample_height_multitile(world_xz: vec2<f32>) -> f32"),
        "gbuffer module must declare sample_height_multitile"
    );
    // Shadow / debug do not bind tile_slot_map. If the helpers were
    // pulled into terrain_common.wgsl they would reference the
    // missing binding and break those pipelines.
    assert!(
        !TERRAIN_SHADOW_WGSL.contains("fn lookup_tile_slot"),
        "shadow pipeline must not pull in lookup_tile_slot — it doesn't bind tile_slot_map"
    );
    assert!(
        !TERRAIN_DEBUG_WGSL.contains("fn lookup_tile_slot"),
        "debug pipeline must not pull in lookup_tile_slot — it doesn't bind tile_slot_map"
    );
}
