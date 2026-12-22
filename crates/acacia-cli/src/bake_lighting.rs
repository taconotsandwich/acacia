use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use acacia_editor_protocol::routes::api;
use clap::Subcommand;
use serde::{Deserialize, Serialize};

use crate::{
    error::CliError,
    routes::{self, RouteCall, RouteReport},
};

/// What `acacia build` makes besides the player.
#[derive(Subcommand)]
pub enum BuildAction {
    /// Bake a scene's probe volumes and lightmap targets. Import the project
    /// first.
    ///
    /// Writes `<scene>.lighting-probes-<node>.acaciadata` and
    /// `<scene>.lighting-lightmap-<node>.acaciadata` beside the scene.
    Lighting {
        /// The scene's `.acacia` node file.
        #[arg(long)]
        scene: PathBuf,

        /// Path to the project directory.
        #[arg(long, default_value = ".")]
        project: PathBuf,

        /// A `LightingBakeProfileAsset` `.acaciadata` file. Defaults to 256
        /// samples and 3 bounces.
        #[arg(long)]
        profile: Option<PathBuf>,
    },
}

/// The arguments of the lighting bake route.
#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct BakeArguments {
    pub scene: Option<PathBuf>,
    pub profile: Option<PathBuf>,
}

/// What a bake wrote and what it warned of.
#[derive(Deserialize, Serialize)]
struct BakeReport {
    message: String,
    written: Vec<String>,
    warnings: Vec<String>,
}

/// Bake every enabled probe volume and lightmap target of the scene at `scene`
/// into its canonical baked asset sources, then print each file written. A
/// relative `scene` or `profile` is taken from the working directory.
pub fn cmd_bake_lighting(project: &Path, scene: &Path, profile: Option<&Path>) -> Result<(), CliError> {
    let arguments = BakeArguments {
        scene: Some(std::path::absolute(scene)?),
        profile: profile.map(std::path::absolute).transpose()?,
    };
    routes::run_in_foreground(
        api::PROJECT_LIGHTING_BAKE,
        Some(project),
        serde_json::to_value(arguments)?,
    )?
    .finish(|value| {
        let report: BakeReport = serde_json::from_value(value)?;
        for warning in &report.warnings {
            eprintln!("warning: {warning}");
        }
        for path in &report.written {
            println!("{path}");
        }
        Ok(())
    })
}

/// The lighting bake route.
pub(crate) fn run(call: &RouteCall) -> Result<RouteReport, CliError> {
    let project = call.required_project()?;
    call.ensure_running()?;
    let arguments: BakeArguments = serde_json::from_value(call.arguments.clone())?;
    let scene = project.join(arguments.scene.ok_or(CliError::LightingSceneRequired)?);
    let profile = arguments
        .profile
        .map(|path| {
            let path = project.join(path);
            let source = std::fs::read_to_string(&path).map_err(|source| CliError::LightingProfileRead {
                path: path.clone(),
                source,
            })?;
            acacia_lightbake::parse_lighting_bake_profile(&source).map_err(|source| CliError::LightingProfileParse {
                path,
                source: Box::new(source),
            })
        })
        .transpose()?
        .unwrap_or_default();
    let control = acacia_lightbake::BakeControl::with_cancellation(Arc::clone(&call.cancellation));
    let bake = acacia_lightbake::bake_scene_lighting(project, &scene, &profile, &control)?;
    let mut warnings = bake.warnings.clone();
    if bake.volumes.is_empty() && bake.lightmaps.is_empty() {
        warnings.push("the scene has no enabled probe volumes or lightmap targets; nothing was baked".to_owned());
    }
    control.checkpoint()?;
    bake.write()?;
    let written = bake
        .volumes
        .iter()
        .map(|volume| &volume.path)
        .chain(bake.lightmaps.iter().map(|lightmap| &lightmap.path))
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>();
    Ok(RouteReport {
        value: serde_json::to_value(BakeReport {
            message: format!("Baked {} files.", written.len()),
            written,
            warnings,
        })?,
        failure: None,
    })
}

#[cfg(test)]
#[path = "tests/bake_lighting/mod.rs"]
mod tests;
