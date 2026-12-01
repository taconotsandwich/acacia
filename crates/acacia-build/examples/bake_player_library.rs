//! Bake the engine player shader library for a package set and one backend,
//! the library `acacia build` embeds through `ACACIA_SHADER_LIBRARY_PATH`.
//!
//! cargo run -p acacia-build --example bake_player_library -- <backend> <output> <package>...

use std::path::PathBuf;

use acacia_core::ShaderBackend;
use acacia_shader_aot::{build_shader_library, player_shader_registries};
use acacia_shader_groups::ShaderRegistry;

#[path = "../src/package_shaders.rs"]
mod package_shaders;

const USAGE: &str = "usage: bake_player_library <wgpu|metal|ash> <output> <package>...";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let backend = args.next().ok_or(USAGE)?;
    let backend = ShaderBackend::ALL
        .iter()
        .copied()
        .find(|candidate| candidate.name() == backend)
        .ok_or(USAGE)?;
    let output = PathBuf::from(args.next().ok_or(USAGE)?);
    let packages: Vec<String> = args.collect();

    let mut registry = ShaderRegistry::default();
    package_shaders::register(&mut registry);
    let registries = player_shader_registries(&registry.groups, &packages);
    let library = build_shader_library(&registries, &[backend])?;
    std::fs::write(&output, library.encode()?)?;
    Ok(())
}
