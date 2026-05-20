//! Static validation: the embedded WGSL shader source parses and validates
//! against naga without GPU access.
//!
//! Catches WGSL syntax errors and basic semantic errors (undeclared
//! identifiers, type mismatches, malformed bind-group layouts) without
//! requiring a wgpu adapter. The full GPU pipeline + draw smoke test
//! lives in `tests/pixel_snapshot.rs`.

use acacia_tilemap::TILEMAP_SHADER_SRC;
use naga::valid::{Capabilities, ValidationFlags, Validator};

#[test]
fn tilemap_shader_source_parses_under_naga() {
    naga::front::wgsl::parse_str(TILEMAP_SHADER_SRC)
        .unwrap_or_else(|err| panic!("tilemap.wgsl failed to parse: {err}"));
}

#[test]
fn tilemap_shader_source_validates_under_naga() {
    let module = naga::front::wgsl::parse_str(TILEMAP_SHADER_SRC)
        .unwrap_or_else(|err| panic!("tilemap.wgsl failed to parse: {err}"));
    let mut validator = Validator::new(ValidationFlags::all(), Capabilities::all());
    validator
        .validate(&module)
        .unwrap_or_else(|err| panic!("tilemap.wgsl failed naga validation: {err}"));
}
