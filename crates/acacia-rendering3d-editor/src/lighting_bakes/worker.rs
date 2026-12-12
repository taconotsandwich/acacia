use super::input::Input;
use acacia_light3d::{LightingBakeProfile, ReflectionProbeData};
use acacia_lightbake::{BakeControl, SceneBake, SceneBakeError};
use std::sync::mpsc;
use std::thread::JoinHandle;
use uuid::Uuid;

pub(super) enum Failure {
    Cancelled,
    Failed(String),
    /// An imported output the bake read does not decode.
    Undecodable(acacia_asset::FailedLoad),
}

pub(super) enum Publication {
    Scene(SceneBake),
    Reflections(Vec<(Uuid, ReflectionProbeData)>),
}

pub(super) fn trace(
    input: Input,
    profile: LightingBakeProfile,
    control: BakeControl,
) -> (JoinHandle<()>, mpsc::Receiver<Result<SceneBake, Failure>>) {
    let (sender, receiver) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            acacia_lightbake::bake_scene_lighting(&input.project, &input.scene, &profile, &control).map_err(|error| {
                match error {
                    SceneBakeError::Cancelled => Failure::Cancelled,
                    SceneBakeError::Undecodable(failed) => Failure::Undecodable(failed),
                    error => Failure::Failed(error.to_string()),
                }
            })
        }))
        .unwrap_or_else(|_| Err(Failure::Failed("The lighting bake worker panicked.".into())));
        let _ = sender.send(result);
    });
    (thread, receiver)
}

pub(super) fn publish(
    input: Input,
    publication: Publication,
) -> (JoinHandle<()>, mpsc::Receiver<Result<usize, String>>) {
    let (sender, receiver) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if !input.source_unchanged() {
                return Err("The saved world changed before publication.".into());
            }
            match publication {
                Publication::Scene(bake) => {
                    let count = bake.volumes.len() + bake.lightmaps.len();
                    bake.write()
                        .map_err(|error| format!("Lighting source publication failed: {error}"))?;
                    Ok(count)
                }
                Publication::Reflections(probes) => {
                    let count = probes.len();
                    for (node, data) in probes {
                        let source = data.to_source().map_err(|error| error.to_string())?;
                        let path = ReflectionProbeData::baked_path(&input.scene, node);
                        std::fs::write(path, source)
                            .map_err(|error| format!("Reflection source publication failed: {error}"))?;
                    }
                    Ok(count)
                }
            }
        }))
        .unwrap_or_else(|_| Err("The lighting publication worker panicked.".into()));
        let _ = sender.send(result);
    });
    (thread, receiver)
}
