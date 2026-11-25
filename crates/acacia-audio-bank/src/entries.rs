use acacia_audio_clock::ports::ControlHost;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_core::{Asset, AssetId};
use acacia_loader::Handle;

use super::{
    AudioBankAsset, AudioBankAssetKind, AudioBankId, AudioBanks, Registry, invalid, validate_name,
};
use acacia_audio_core::AudioError;
use acacia_audio_core::memory::table::Table;
use acacia_audio_event_model::schema::AudioLanguageVariants;
test_access! {

pub(super) struct Entry {
#[cfg(feature="test-support")]
    pub id: AssetId,
#[cfg(not(feature="test-support"))]
    pub(super) id: AssetId,
    _name_storage: acacia_audio_core::memory::MemoryReservation,
}
}

pub(super) struct ResidentAsset<H: ControlHost> {
    pub(super) value: AudioBankAsset<H>,
    pub(super) owners: Table<AudioBankId, ()>,
}

impl<H: ControlHost> AudioBanks<H> {
    /// Retain an immutable loaded asset version under its original identity.
    /// Banks may share that version, but cannot publish conflicting versions
    /// of one identity or use multiple entry names for the same identity.
    pub fn insert(
        &self,
        id: AudioBankId,
        name: &str,
        asset: AudioBankAsset<H>,
    ) -> Result<(), AudioError> {
        validate_name(name)?;
        asset.validate()?;
        self.lock().insert_asset(id, name, asset)
    }

    /// Return a loaded snapshot handle. Reloading or clearing it cannot change
    /// the version retained by any bank.
    pub fn asset<T: Asset>(&self, id: AudioBankId, name: &str) -> Result<Handle<T>, AudioError> {
        self.lookup(id, name)?.typed()
    }

    pub fn asset_kind(
        &self,
        id: AudioBankId,
        name: &str,
    ) -> Result<AudioBankAssetKind, AudioError> {
        Ok(self.lookup(id, name)?.kind())
    }

    pub fn asset_names(&self, id: AudioBankId) -> Result<Vec<String>, AudioError> {
        Ok(self
            .lock()
            .bank(id)?
            .entries
            .iter()
            .map(|(name, _)| name.clone())
            .collect())
    }

    /// Explicit bank reference for runtime-authored definitions. Imported
    /// definitions may continue using their original asset UUIDs.
    pub fn asset_reference(&self, id: AudioBankId, name: &str) -> Result<String, AudioError> {
        self.lookup(id, name)?;
        Ok(format!("bank:{}/{}", id.0, name))
    }

    /// Resolve a bank entry or a resident original asset UUID. `None` leaves an
    /// ordinary asset reference to the caller's asset server. Explicit missing
    /// bank references and type mismatches are errors rather than fallbacks.
    /// Asked for anything but a language document, a language document resolves
    /// to what it means in the current language.
    pub fn resolve<T: Asset>(&self, reference: &str) -> Option<Result<Handle<T>, AudioError>> {
        let mut registry = self.lock();
        let (mut asset, mut bank) = match registry.reference(reference)? {
            Ok(value) => value,
            Err(error) => return Some(Err(error)),
        };
        registry.mark_used(asset, bank);
        if T::TYPE_NAME != AudioLanguageVariants::TYPE_NAME
            && let Some(target) = registry.language_target(asset)
        {
            (asset, bank) = match target {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            registry.mark_used(asset, bank);
        }
        let value = registry.assets[asset.uuid().as_bytes()].value.clone();
        drop(registry);
        Some(value.typed())
    }

    pub fn remove_asset(&self, id: AudioBankId, name: &str) -> Result<(), AudioError> {
        let mut registry = self.lock();
        let bank = registry
            .banks
            .get_mut(&id)
            .ok_or_else(|| invalid("unknown bank"))?;
        if bank.residency_leases != 0 {
            return Err(invalid("bank entries are retained by residency leases"));
        }
        let asset = bank
            .entries
            .remove(name)
            .ok_or_else(|| invalid("unknown bank asset"))?;
        registry.release_asset(id, asset.id);
        registry.memory.samples();
        Ok(())
    }

    pub(super) fn lookup(
        &self,
        id: AudioBankId,
        name: &str,
    ) -> Result<AudioBankAsset<H>, AudioError> {
        let mut registry = self.lock();
        let asset = registry
            .bank(id)?
            .entries
            .get(name)
            .ok_or_else(|| invalid("unknown bank asset"))?
            .id;
        let value = registry.assets[asset.uuid().as_bytes()].value.clone();
        let used = registry.touch();
        registry
            .banks
            .get_mut(&id)
            .expect("validated bank")
            .last_used = used;
        Ok(value)
    }
}

impl<H: ControlHost> Registry<H> {
    pub(super) fn insert_asset(
        &mut self,
        id: AudioBankId,
        name: &str,
        asset: AudioBankAsset<H>,
    ) -> Result<(), AudioError> {
        self.bank(id)?.can_insert(name)?;
        let identity = asset.id();
        let key = *identity.uuid().as_bytes();
        if let Some(resident) = self.assets.get(&key) {
            if !resident.value.same_version(&asset) {
                return Err(invalid(
                    "another version of this asset identity is resident",
                ));
            }
            if resident.owners.contains_key(&id) {
                return Err(invalid("bank already contains this asset identity"));
            }
        }
        let memory = self.memory.clone();
        let name_storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            name.len() as u64,
        )?;
        let used = self.touch();
        let bank = self.banks.get_mut(&id).expect("validated bank");
        let entry = bank.entries.prepare_insert(name, &memory)?;
        let name = name.to_owned();
        if let Some(resident) = self.assets.get_mut(&key) {
            let owner = resident.owners.prepare_insert(&id, &memory)?;
            memory.admit(asset.clip())?;
            owner.commit(std::iter::once((id, ())));
        } else {
            let resident = self.assets.prepare_insert(&key, &memory)?;
            let mut owners = Table::default();
            let owner = owners.prepare_insert(&id, &memory)?;
            memory.admit(asset.clip())?;
            owner.commit(std::iter::once((id, ())));
            resident.commit(std::iter::once((
                key,
                ResidentAsset {
                    value: asset,
                    owners,
                },
            )));
        }
        entry.commit(std::iter::once((
            name,
            Entry {
                id: identity,
                _name_storage: name_storage,
            },
        )));
        bank.last_used = used;
        Ok(())
    }

    fn mark_used(&mut self, asset: AssetId, bank: Option<AudioBankId>) {
        let used = self.touch();
        if let Some(id) = bank {
            self.banks.get_mut(&id).expect("resolved bank").last_used = used;
        } else {
            let Registry { banks, assets, .. } = self;
            for (&id, _) in assets[asset.uuid().as_bytes()].owners.iter() {
                banks.get_mut(&id).expect("resident asset owner").last_used = used;
            }
        }
    }

    pub(super) fn remove_bank(&mut self, id: AudioBankId) {
        let bank = self.banks.remove(&id).expect("validated bank");
        for asset in bank.entries.values() {
            self.release_asset(id, asset.id);
        }
    }

    fn release_asset(&mut self, id: AudioBankId, asset: AssetId) {
        let resident = self
            .assets
            .get_mut(asset.uuid().as_bytes())
            .expect("bank retains its assets");
        assert!(resident.owners.remove(&id).is_some(), "bank owns its asset");
        if resident.owners.is_empty() {
            self.assets.remove(asset.uuid().as_bytes());
        }
    }

    pub(super) fn reference(
        &self,
        reference: &str,
    ) -> Option<Result<(AssetId, Option<AudioBankId>), AudioError>> {
        if let Some(reference) = reference.strip_prefix("bank:") {
            return Some((|| {
                let (id, name) = reference
                    .split_once('/')
                    .ok_or_else(|| invalid("invalid bank asset reference"))?;
                let id = AudioBankId(
                    id.parse()
                        .map_err(|_| invalid("invalid bank asset identity"))?,
                );
                let asset = self
                    .bank(id)?
                    .entries
                    .get(name)
                    .ok_or_else(|| invalid("unknown bank asset"))?
                    .id;
                Ok((asset, Some(id)))
            })());
        }
        let id = reference.parse::<AssetId>().ok()?;
        self.assets
            .contains_key(id.uuid().as_bytes())
            .then_some(Ok((id, None)))
    }
}
