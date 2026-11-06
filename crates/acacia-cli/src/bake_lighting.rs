use std::path::Path;

use crate::error::CliError;

/// Bake every enabled probe volume and lightmap target of the scene at `scene`
/// into its canonical baked asset sources, then print each file written.
pub fn cmd_bake_lighting(
    project: &Path,
    scene: &Path,
    profile: Option<&Path>,
) -> Result<(), CliError> {
    let profile = profile
        .map(|path| {
            let source = std::fs::read_to_string(path).map_err(|error| {
                CliError::Other(format!("failed to read {}: {error}", path.display()))
            })?;
            acacia_lightbake::parse_lighting_bake_profile(&source)
                .map_err(|error| CliError::Other(format!("{}: {error}", path.display())))
        })
        .transpose()?
        .unwrap_or_default();
    let control = acacia_lightbake::BakeControl::default();
    let bake = acacia_lightbake::bake_scene_lighting(project, scene, &profile, &control)
        .map_err(|error| CliError::Other(error.to_string()))?;
    for warning in &bake.warnings {
        eprintln!("warning: {warning}");
    }
    if bake.volumes.is_empty() && bake.lightmaps.is_empty() {
        eprintln!(
            "warning: the scene has no enabled probe volumes or lightmap targets; nothing was baked"
        );
    }
    control
        .checkpoint()
        .map_err(|error| CliError::Other(error.to_string()))?;
    bake.write()?;
    for volume in &bake.volumes {
        println!("{}", volume.path.display());
    }
    for lightmap in &bake.lightmaps {
        println!("{}", lightmap.path.display());
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/bake_lighting/mod.rs"]
mod tests;
