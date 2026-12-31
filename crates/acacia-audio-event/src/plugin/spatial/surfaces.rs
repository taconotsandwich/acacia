//! Surface materials named by scene components, read from a bank or loaded on
//! first use.

use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_core::engine::Validate;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use acacia_core::AssetId;
use acacia_core::AssetState;
use acacia_ecs::{Active, Query, ResMut};
use acacia_loader::{AssetServer, Handle};

use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_device::{AudioBankLease, AudioBanks};
use acacia_audio_spatial::engine::surface_material_definition;
use acacia_audio_spatial::{
    schema::AudioRoom, schema::AudioSurface, schema::AudioSurfaceMaterial, spatial::occlusion::AudioOcclusion,
};

/// Each material reference the asset server answered so far, and each the scene
/// took from a bank. A reference that cannot resolve yet is tried again on its
/// next use; a handle stays, whatever becomes of its load. A bank entry wins over
/// the server, and its first use leases its bank, so neither a trim nor an
/// unload takes it while the scene names it.
#[derive(Default)]
pub(in crate::plugin) struct SurfaceMaterials {
    pub(super) resolved: BTreeMap<String, Result<Handle<AudioSurfaceMaterial>, String>>,
    leased: BTreeMap<String, Leased>,
}

/// A bank entry in scene use, and what keeps its bank resident.
struct Leased {
    material: Arc<AudioSurfaceMaterial>,
    _leases: DspBuffer<Arc<AudioBankLease>>,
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
        if let Some(leased) = self.leased.get(reference) {
            return Some(Arc::clone(&leased.material));
        }
        if let Some(resident) = banks.resolve::<AudioSurfaceMaterial>(reference) {
            self.resolved.remove(reference);
            let leased = resident.and_then(|handle| {
                let leases = banks.retain_references([reference], &[])?;
                Ok(handle.get().map(|material| Leased {
                    material,
                    _leases: leases,
                }))
            });
            return match leased {
                Ok(Some(leased)) => {
                    let material = Arc::clone(&leased.material);
                    self.leased.insert(reference.to_owned(), leased);
                    Some(material)
                }
                Ok(None) => None,
                Err(error) => {
                    self.resolved.insert(reference.to_owned(), Err(error.to_string()));
                    None
                }
            };
        }
        if !matches!(self.resolved.get(reference), Some(Ok(_))) {
            self.resolved.insert(reference.to_owned(), resolve(reference, assets));
        }
        self.resolved.get(reference)?.as_ref().ok()?.get()
    }

    /// The loss through a material. `None` until it loads, and if it cannot.
    pub(in crate::plugin) fn transmission(
        &mut self,
        reference: &str,
        banks: &AudioBanks,
        assets: Option<&AssetServer>,
    ) -> Option<AudioOcclusion> {
        let material = self.material(reference, banks, assets)?;
        Some(surface_material_definition(&material).transmission).filter(|value| value.validate().is_ok())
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
        let [low, mid, high] = surface_material_definition(&material).absorption;
        Some((low + mid + high) / 3.0).filter(|value| (0.0..=1.0).contains(value))
    }

    /// The references that failed, and why.
    pub(super) fn issues(&self) -> impl Iterator<Item = String> + '_ {
        self.resolved.iter().filter_map(|(reference, resolved)| {
            let reason = match resolved {
                Err(reason) => reason.as_str(),
                Ok(handle) => match handle.state() {
                    AssetState::Failed | AssetState::Missing => "it could not be loaded",
                    _ => return None,
                },
            };
            Some(format!("surface material '{reference}': {reason}"))
        })
    }

    /// Release the bank entries no reference in `named` uses any more.
    fn keep_named<'a>(&mut self, named: impl Iterator<Item = &'a str>) {
        if self.leased.is_empty() {
            return;
        }
        let named: BTreeSet<&str> = named.collect();
        self.leased.retain(|reference, _| named.contains(reference.as_str()));
    }
}

/// Let go of the bank materials the scene no longer names on a wall of an active
/// room or an active surface, so an unload waiting on them can finish.
pub(super) fn release_unnamed_materials(
    rooms: Query<'_, &'static AudioRoom, Active>,
    surfaces: Query<'_, &'static AudioSurface, Active>,
    mut materials: ResMut<'_, SurfaceMaterials>,
) {
    materials.keep_named(
        rooms
            .iter()
            .filter_map(|room| room.wall_material.as_deref())
            .chain(surfaces.iter().map(|surface| surface.material.as_str())),
    );
}

fn resolve(reference: &str, assets: Option<&AssetServer>) -> Result<Handle<AudioSurfaceMaterial>, String> {
    let assets = assets.ok_or("no asset server resolves this reference")?;
    if let Ok(id) = reference.parse::<AssetId>() {
        return Ok(assets.load(id));
    }
    assets.load_key(reference).map_err(|error| error.to_string())
}
