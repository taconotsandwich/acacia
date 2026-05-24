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
