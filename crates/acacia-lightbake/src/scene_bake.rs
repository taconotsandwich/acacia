//! Bake a saved scene's probe volumes.
//!
//! The scene loads as the player loads it: node instances expand against
//! the project, meshes and materials come from the project's import store,
//! and only active nodes with enabled components take part. Materials bake
//! as their base colour and emission; textures do not take part. Probes
//! stuck in geometry move out of it where they can, and otherwise take the
//! light of the probes around them.

mod gather;
mod lightmap_denoise;
mod lightmap_raster;
pub use lightmap_raster::{LightmapDensity, lightmap_density};
mod lightmaps;
mod load;
mod placement;
mod sky_visibility;

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use acacia_light3d::{LightingBakeProfile, LightmapData, MAX_PROBE_VOLUMES, ProbeVolumeData, ProbeVolumeSample};
use glam::Vec3;
use uuid::Uuid;

use crate::{BakeCancelled, BakeControl, BakeSceneError, BakeSettings, CpuBackend, ShL1, bake_probes};

/// One probe volume's baked probes and where they belong.
#[derive(Debug, Clone, PartialEq)]
pub struct BakedProbeVolume {
    /// The probe volume's node.
    pub node: Uuid,
    /// The canonical `.acaciadata` source file for this scene and node.
    pub path: PathBuf,
    pub data: ProbeVolumeData,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BakedLightmap {
    pub node: Uuid,
    pub path: PathBuf,
    pub data: LightmapData,
}

/// A finished bake, not yet written.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneBake {
    pub volumes: Vec<BakedProbeVolume>,
    pub lightmaps: Vec<BakedLightmap>,
    /// Scene content the bake skipped, one sentence each.
    pub warnings: Vec<String>,
}

impl SceneBake {
    /// Publish each result as a typed `.acaciadata` TOML source file.
    pub fn write(&self) -> io::Result<()> {
        for volume in &self.volumes {
            if let Some(parent) = volume.path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&volume.path, volume.data.to_source().map_err(io::Error::other)?)?;
        }
        for lightmap in &self.lightmaps {
            if let Some(parent) = lightmap.path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&lightmap.path, lightmap.data.to_source().map_err(io::Error::other)?)?;
        }
        Ok(())
    }
}

/// Why a scene could not be baked.
#[derive(Debug)]
pub enum SceneBakeError {
    Cancelled,
    /// The profile traces no paths.
    InvalidProfile,
    /// A file could not be read.
    Read {
        path: PathBuf,
        error: io::Error,
    },
    /// The scene, its instances or the project's imports did not load.
    SceneLoad(String),
    /// A renderer's mesh is not in the project's import store.
    MissingMesh {
        node: String,
    },
    /// A mesh did not fit the bake scene.
    Scene {
        node: String,
        error: BakeSceneError,
    },
    /// An imported output the scene reads does not decode, as when an older
    /// engine wrote it under the same import action. It names the published
    /// object, for the import service to import it again from source.
    Undecodable(acacia_asset::FailedLoad),
}

impl fmt::Display for SceneBakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("Lighting bake cancelled."),
            Self::InvalidProfile => f.write_str("the lighting bake profile has invalid samples or lightmap resolution"),
            Self::Read { path, error } => write!(f, "failed to read {}: {error}", path.display()),
            Self::SceneLoad(error) => f.write_str(error),
            Self::MissingMesh { node } => write!(
                f,
                "the mesh of node '{node}' is not imported; import the project before baking"
            ),
            Self::Scene { node, error } => write!(f, "node '{node}': {error}"),
            Self::Undecodable(failed) => f.write_str(&failed.message),
        }
    }
}

impl std::error::Error for SceneBakeError {}
impl From<BakeCancelled> for SceneBakeError {
    fn from(_: BakeCancelled) -> Self {
        Self::Cancelled
    }
}

/// Error returned when parsing a [`LightingBakeProfile`] `.acaciadata` document.
#[derive(Debug)]
pub enum LightingBakeProfileError {
    ParseToml(toml::de::Error),
    InvalidType { expected: &'static str },
    Deserialize(toml::de::Error),
    InvalidValues,
}

impl fmt::Display for LightingBakeProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ParseToml(error) | Self::Deserialize(error) => write!(f, "{error}"),
            Self::InvalidType { expected } => write!(f, "a lighting bake profile needs `type = \"{expected}\"`"),
            Self::InvalidValues => f.write_str(
                "a lighting bake profile needs positive samples and texel density, with lightmap size from 1 to 2048",
            ),
        }
    }
}

impl std::error::Error for LightingBakeProfileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ParseToml(error) | Self::Deserialize(error) => Some(error),
            Self::InvalidType { .. } | Self::InvalidValues => None,
        }
    }
}

/// Read a `LightingBakeProfileAsset` `.acaciadata` document. Missing fields
/// keep their defaults; unknown fields are an error.
pub fn parse_lighting_bake_profile(source: &str) -> Result<LightingBakeProfile, LightingBakeProfileError> {
    let mut document: toml::Table = toml::from_str(source).map_err(LightingBakeProfileError::ParseToml)?;
    match document.remove("type") {
        Some(toml::Value::String(name)) if name == acacia_light3d::engine::LIGHTING_BAKE_PROFILE_DATA_TYPE => {}
        _ => {
            return Err(LightingBakeProfileError::InvalidType {
                expected: acacia_light3d::engine::LIGHTING_BAKE_PROFILE_DATA_TYPE,
            });
        }
    }
    let profile: LightingBakeProfile = toml::Value::Table(document)
        .try_into()
        .map_err(LightingBakeProfileError::Deserialize)?;
    if !acacia_light3d::engine::lighting_bake_profile_is_valid(&profile) {
        return Err(LightingBakeProfileError::InvalidValues);
    }
    Ok(profile)
}

/// Bake every active probe volume and lightmap target of the scene at `scene`,
/// a node file of the project at `project`.
pub fn bake_scene_lighting(
    project: &Path,
    scene: &Path,
    profile: &LightingBakeProfile,
    control: &BakeControl,
) -> Result<SceneBake, SceneBakeError> {
    control.checkpoint()?;
    if !acacia_light3d::engine::lighting_bake_profile_is_valid(profile) {
        return Err(SceneBakeError::InvalidProfile);
    }
    control.phase("Loading scene").report(0, 1);
    let mut loaded = load::load_scene(project, scene)?;
    control.checkpoint()?;
    let bake_scene = gather::gather_scene(&loaded.app.world, &loaded.names)?;
    let volumes = gather::gather_volumes(&loaded.app.world, &loaded.nodes, &loaded.names, &mut loaded.warnings);
    if volumes.len() > MAX_PROBE_VOLUMES {
        loaded.warnings.push(format!(
            "The scene has {} probe volumes; the probe atlas holds at most {MAX_PROBE_VOLUMES}.",
            volumes.len()
        ));
    }
    let volumes = bake_volumes(&bake_scene, &volumes, profile, control)?
        .into_iter()
        .map(|(node, data)| BakedProbeVolume {
            node,
            path: ProbeVolumeData::baked_path(scene, node),
            data,
        })
        .collect();
    let lightmaps = lightmaps::bake(&loaded.app.world, &loaded.nodes, scene, &bake_scene, profile, control)?;
    control.checkpoint()?;
    Ok(SceneBake {
        volumes,
        lightmaps,
        warnings: loaded.warnings,
    })
}

/// Place the probes of `volumes`, then bake them in one pass over `scene`,
/// so every probe shares the worker threads.
pub(crate) fn bake_volumes(
    scene: &crate::BakeScene,
    volumes: &[gather::VolumeToBake],
    profile: &LightingBakeProfile,
    control: &BakeControl,
) -> Result<Vec<(Uuid, ProbeVolumeData)>, SceneBakeError> {
    control.checkpoint()?;
    let backend = CpuBackend::new(scene);
    let mut placed = Vec::new();
    for volume in volumes {
        control.checkpoint()?;
        let grid: Vec<Vec3> = acacia_light3d::engine::probe_volume_positions(&volume.volume)
            .into_iter()
            .map(|local| volume.position + volume.rotation * local)
            .collect();
        let cells = Vec3::from_array(volume.volume.probe_counts().map(|n| (n - 1) as f32));
        let step = (volume.volume.size() / cells).min_element();
        placed.extend(placement::place_probes(scene, &backend, &grid, step, control)?);
    }
    let positions: Vec<Vec3> = placed.iter().map(|probe| probe.position).collect();
    let settings = BakeSettings {
        samples: profile.samples,
        bounces: profile.bounces,
        seed: profile.seed,
        threads: 0,
    };
    let mut static_scene = scene.clone();
    static_scene.environment = Vec3::ZERO;
    let probes = bake_probes(
        &static_scene,
        &backend,
        &positions,
        &settings,
        &control.phase("Probe volumes"),
    )?;
    let sky = sky_visibility::bake(&backend, &positions, settings.samples, &control.phase("Sky visibility"))?;
    let mut rest = probes.iter().zip(&placed).zip(&sky);
    Ok(volumes
        .iter()
        .map(|volume| {
            let counts = volume.volume.probe_counts();
            let mut samples: Vec<ProbeVolumeSample> = rest
                .by_ref()
                .take(counts.iter().product::<u32>() as usize)
                .map(|((sh, probe), sky)| {
                    let mut sample = probe_sample(sh, probe.validity);
                    sample.sky_visibility = *sky;
                    sample
                })
                .collect();
            placement::dilate(counts, &mut samples);
            let data = acacia_light3d::engine::probe_volume_data_from_samples(counts, &samples)
                .expect("probe counts come from the volume");
            (volume.node, data)
        })
        .collect())
}

/// The radiance a white Lambertian surface reflects, as a probe stores it:
/// the clamped-cosine convolution of the SH divided by pi.
pub(crate) fn probe_sample(sh: &ShL1, validity: f32) -> ProbeVolumeSample {
    const Y0: f32 = 0.282_094_8;
    const Y1: f32 = 0.488_602_5;
    let [c0, c1, c2, c3] = sh.coefficients;
    let band1 = 2.0 / 3.0 * Y1;
    ProbeVolumeSample {
        l0: c0 * Y0,
        l1: [c3 * band1, c1 * band1, c2 * band1],
        validity,
        sky_visibility: [0.0; 4],
    }
}

#[cfg(test)]
#[path = "tests/scene_bake/mod.rs"]
mod tests;
