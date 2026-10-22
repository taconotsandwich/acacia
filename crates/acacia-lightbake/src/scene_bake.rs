//! Bake a saved scene's probe volumes.
//!
//! The scene loads as the player loads it: node instances expand against
//! the project, meshes and materials come from the project's import store,
//! and only active nodes with enabled components take part. Materials bake
//! as their base colour and emission; textures do not take part.

mod gather;
mod load;

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use acacia_light3d::{LightingBakeProfile, ProbeVolumeData, ProbeVolumeSample, MAX_PROBE_VOLUMES};
use glam::Vec3;
use uuid::Uuid;

use crate::{bake_probes, BakeSceneError, BakeSettings, CpuBackend, ShL1};

/// One probe volume's baked probes and where they belong.
#[derive(Debug, Clone, PartialEq)]
pub struct BakedProbeVolume {
    /// The probe volume's node.
    pub node: Uuid,
    /// `<scene>.lighting.acaciadata/probes/<node>.probes`.
    pub path: PathBuf,
    pub data: ProbeVolumeData,
}

/// A finished bake, not yet written.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneBake {
    pub volumes: Vec<BakedProbeVolume>,
    /// Scene content the bake skipped, one sentence each.
    pub warnings: Vec<String>,
}

impl SceneBake {
    /// Write each volume's data, creating the lighting data directory.
    pub fn write(&self) -> io::Result<()> {
        for volume in &self.volumes {
            if let Some(parent) = volume.path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&volume.path, volume.data.encode())?;
        }
        Ok(())
    }
}

/// Why a scene could not be baked.
#[derive(Debug)]
pub enum SceneBakeError {
    /// The profile traces no paths.
    InvalidProfile,
    /// A file could not be read.
    Read { path: PathBuf, error: io::Error },
    /// The scene, its instances or the project's imports did not load.
    Load(String),
    /// A renderer's mesh is not in the project's import store.
    MissingMesh { node: String },
    /// A mesh did not fit the bake scene.
    Scene { node: String, error: BakeSceneError },
}

impl fmt::Display for SceneBakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidProfile => f.write_str("the lighting bake profile traces no samples"),
            Self::Read { path, error } => write!(f, "failed to read {}: {error}", path.display()),
            Self::Load(error) => f.write_str(error),
            Self::MissingMesh { node } => write!(
                f,
                "the mesh of node '{node}' is not imported; import the project before baking"
            ),
            Self::Scene { node, error } => write!(f, "node '{node}': {error}"),
        }
    }
}

impl std::error::Error for SceneBakeError {}

/// Read a `LightingBakeProfile` `.acaciadata` document. Missing fields
/// keep their defaults; unknown fields are an error.
pub fn parse_lighting_bake_profile(source: &str) -> Result<LightingBakeProfile, String> {
    let mut document: toml::Table = toml::from_str(source).map_err(|error| error.to_string())?;
    match document.remove("type") {
        Some(toml::Value::String(name)) if name == LightingBakeProfile::DATA_TYPE => {}
        _ => {
            return Err(format!(
                "a lighting bake profile needs `type = \"{}\"`",
                LightingBakeProfile::DATA_TYPE
            ))
        }
    }
    let profile: LightingBakeProfile = toml::Value::Table(document)
        .try_into()
        .map_err(|error: toml::de::Error| error.to_string())?;
    if !profile.is_valid() {
        return Err("a lighting bake profile needs at least one sample".to_string());
    }
    Ok(profile)
}

/// Bake every active probe volume of the scene at `scene`, a node file of
/// the project at `project`.
pub fn bake_scene_lighting(
    project: &Path,
    scene: &Path,
    profile: &LightingBakeProfile,
) -> Result<SceneBake, SceneBakeError> {
    if !profile.is_valid() {
        return Err(SceneBakeError::InvalidProfile);
    }
    let mut loaded = load::load_scene(project, scene)?;
    let bake_scene = gather::gather_scene(&loaded.app.world, &loaded.names)?;
    let volumes = gather::gather_volumes(
        &loaded.app.world,
        &loaded.nodes,
        &loaded.names,
        &mut loaded.warnings,
    );
    if volumes.len() > MAX_PROBE_VOLUMES {
        loaded.warnings.push(format!(
            "The scene has {} probe volumes; the probe atlas holds at most {MAX_PROBE_VOLUMES}.",
            volumes.len()
        ));
    }
    let volumes = bake_volumes(&bake_scene, &volumes, profile)
        .into_iter()
        .map(|(node, data)| BakedProbeVolume {
            node,
            path: ProbeVolumeData::baked_path(scene, node),
            data,
        })
        .collect();
    Ok(SceneBake {
        volumes,
        warnings: loaded.warnings,
    })
}

/// Bake `volumes` in one pass over `scene`, so every probe shares the
/// worker threads.
pub(crate) fn bake_volumes(
    scene: &crate::BakeScene,
    volumes: &[gather::VolumeToBake],
    profile: &LightingBakeProfile,
) -> Vec<(Uuid, ProbeVolumeData)> {
    let positions: Vec<Vec3> = volumes
        .iter()
        .flat_map(|volume| {
            volume
                .volume
                .probe_positions()
                .into_iter()
                .map(|local| volume.position + volume.rotation * local)
        })
        .collect();
    let settings = BakeSettings {
        samples: profile.samples,
        bounces: profile.bounces,
        seed: profile.seed,
        threads: 0,
    };
    let probes = bake_probes(scene, &CpuBackend::new(scene), &positions, &settings);
    let mut rest = probes.as_slice();
    volumes
        .iter()
        .map(|volume| {
            let counts = volume.volume.probe_counts();
            let (own, next) = rest.split_at(counts.iter().product::<u32>() as usize);
            rest = next;
            let samples: Vec<ProbeVolumeSample> = own.iter().map(probe_sample).collect();
            let data = ProbeVolumeData::from_samples(counts, &samples)
                .expect("probe counts come from the volume");
            (volume.node, data)
        })
        .collect()
}

/// The radiance a white Lambertian surface reflects, as a probe stores it:
/// the clamped-cosine convolution of the SH divided by pi.
pub(crate) fn probe_sample(sh: &ShL1) -> ProbeVolumeSample {
    const Y0: f32 = 0.282_094_8;
    const Y1: f32 = 0.488_602_5;
    let [c0, c1, c2, c3] = sh.coefficients;
    let band1 = 2.0 / 3.0 * Y1;
    ProbeVolumeSample {
        l0: c0 * Y0,
        l1: [c3 * band1, c1 * band1, c2 * band1],
        validity: 1.0,
    }
}

#[cfg(test)]
#[path = "tests/scene_bake/mod.rs"]
mod tests;
