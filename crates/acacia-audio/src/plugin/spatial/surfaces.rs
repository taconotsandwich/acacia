//! Surface materials named by scene components, read from a bank or loaded on
//! first use.

use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_core::AssetId;
use acacia_loader::{AssetServer, Handle, HandleState};

use crate::{AudioBanks, AudioSurfaceMaterial, OcclusionParams};

/// Each material reference the asset server answered so far. A reference that
/// cannot resolve yet is tried again on its next use; a handle stays, whatever
/// becomes of its load. A bank entry is never kept here: it wins over the server
/// on every use, holds no lease, and goes when its bank unloads.
#[derive(Default)]
pub(in crate::plugin) struct SurfaceMaterials {
    pub(super) resolved: BTreeMap<String, Result<Handle<AudioSurfaceMaterial>, String>>,
}

impl acacia_ecs::Resource for SurfaceMaterials {}

impl SurfaceMaterials {
    fn material(
        &mut self,
        reference: &str,
        banks: &AudioBanks,
        assets: Option<&AssetServer>,
    ) -> Option<Arc<AudioSurfaceMaterial>> {
        if reference.is_empty() {
            return None;
        }
        if let Some(resident) = banks.resolve::<AudioSurfaceMaterial>(reference) {
            return match resident {
                Ok(handle) => {
                    self.resolved.remove(reference);
                    handle.get()
                }
                Err(error) => {
                    self.resolved
                        .insert(reference.to_owned(), Err(error.to_string()));
                    None
                }
            };
        }
        if !matches!(self.resolved.get(reference), Some(Ok(_))) {
            self.resolved
                .insert(reference.to_owned(), resolve(reference, assets));
        }
        self.resolved.get(reference)?.as_ref().ok()?.get()
    }

    /// The loss through a material. `None` until it loads, and if it cannot.
    pub(in crate::plugin) fn transmission(
        &mut self,
        reference: &str,
        banks: &AudioBanks,
        assets: Option<&AssetServer>,
    ) -> Option<OcclusionParams> {
        let material = self.material(reference, banks, assets)?;
        Some(material.transmission).filter(|value| value.validate().is_ok())
    }

    /// The energy a bounce off a material takes, its three bands as one number.
    /// `None` until it loads, and if it cannot.
    pub(in crate::plugin) fn absorption(
        &mut self,
        reference: &str,
        banks: &AudioBanks,
        assets: Option<&AssetServer>,
    ) -> Option<f32> {
        let material = self.material(reference, banks, assets)?;
        let [low, mid, high] = material.absorption;
        Some((low + mid + high) / 3.0).filter(|value| (0.0..=1.0).contains(value))
    }

    /// The references that failed, and why.
    pub(super) fn issues(&self) -> impl Iterator<Item = String> + '_ {
        self.resolved.iter().filter_map(|(reference, resolved)| {
            let reason = match resolved {
                Err(reason) => reason.as_str(),
                Ok(handle) => match handle.state() {
                    HandleState::Failed | HandleState::Missing => "it could not be loaded",
                    _ => return None,
                },
            };
            Some(format!("surface material '{reference}': {reason}"))
        })
    }
}

fn resolve(
    reference: &str,
    assets: Option<&AssetServer>,
) -> Result<Handle<AudioSurfaceMaterial>, String> {
    let assets = assets.ok_or("no asset server resolves this reference")?;
    if let Ok(id) = reference.parse::<AssetId>() {
        return Ok(assets.load(id));
    }
    assets
        .load_key(reference)
        .map_err(|error| error.to_string())
}
