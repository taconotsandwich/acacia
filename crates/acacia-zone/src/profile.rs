use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use acacia_binary::Value;
use acacia_core::{Asset, AssetId, Resource, SettingBlock};
use acacia_ecs::World;
use acacia_loader::{AssetServer, Handle};

use crate::profile_document::{
    DroppedValue, conflict_error, conflicting_overrides, decode_document, decode_valid_fields, encode_document,
};
use crate::registry::{Inventory, RegistryState};
use crate::{ZoneError, ZoneErrorCode, ZoneOverrideRegistry, ZoneType};

static NEXT_PROFILE_REVISION: AtomicU64 = AtomicU64::new(1);

fn next_profile_revision() -> u64 {
    NEXT_PROFILE_REVISION.fetch_add(1, Ordering::Relaxed)
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(crate) type CompiledBlocks = Arc<Vec<Option<SettingBlock>>>;

#[derive(Clone)]
pub(crate) struct ProfileData {
    pub raw: BTreeMap<String, Vec<Value>>,
    pub inventory: Arc<Inventory>,
    pub blocks: Arc<Vec<Option<SettingBlock>>>,
    /// The values of `raw` the blocks go without.
    pub dropped: Arc<Vec<DroppedValue>>,
    pub allow_unknown_types: bool,
    pub revision: u64,
}

impl ProfileData {
    pub fn recompile(&self, inventory: Arc<Inventory>, allow_unknown_types: bool) -> Result<Self, ZoneError> {
        let mut blocks = vec![None; inventory.schemas.len()];
        let mut dropped = Vec::new();
        for (name, fields) in &self.raw {
            let Some(slot) = inventory.slot(name) else {
                if allow_unknown_types {
                    continue;
                }
                return Err(ZoneError::new(
                    ZoneErrorCode::UnavailableContent,
                    "profile requires an unavailable type",
                )
                .context(name, None));
            };
            blocks[slot] = Some(decode_valid_fields(
                inventory.schemas[slot].clone(),
                fields,
                inventory.conflicts[slot],
                &mut dropped,
            )?);
        }
        Ok(Self {
            raw: self.raw.clone(),
            inventory,
            blocks: Arc::new(blocks),
            dropped: Arc::new(dropped),
            allow_unknown_types,
            revision: next_profile_revision(),
        })
    }

    /// The first value of a type this data already knew that only
    /// `replacement` goes without. A schema that would take a good value out
    /// of a live profile is refused.
    pub fn newly_dropped(&self, replacement: &Self) -> Option<ZoneError> {
        let same = |a: &ZoneError, b: &ZoneError| a.type_name == b.type_name && a.field == b.field;
        let known = |error: &ZoneError| {
            let type_name = error.type_name.as_deref();
            type_name.is_some_and(|name| self.inventory.slot(name).is_some())
        };
        replacement
            .dropped
            .iter()
            .map(|value| &value.error)
            .find(|error| known(error) && !self.dropped.iter().any(|value| same(&value.error, error)))
            .cloned()
    }

    fn set_block(&mut self, slot: usize, block: SettingBlock, fields: Vec<Value>) {
        let type_name = &block.schema().type_name;
        self.forget_dropped(type_name);
        self.raw.insert(type_name.clone(), fields);
        Arc::make_mut(&mut self.blocks)[slot] = Some(block);
        self.revision = next_profile_revision();
    }

    fn forget_dropped(&mut self, type_name: &str) {
        let of_type = |value: &DroppedValue| value.error.type_name.as_deref() == Some(type_name);
        if self.dropped.iter().any(of_type) {
            Arc::make_mut(&mut self.dropped).retain(|value| !of_type(value));
        }
    }
}

fn check_conflicts(inventory: &Inventory, slot: usize, block: &SettingBlock) -> Result<(), ZoneError> {
    match inventory.conflicts[slot].and_then(|conflicts| conflicting_overrides(block, conflicts)) {
        Some(names) => Err(conflict_error(names).context(&block.schema().type_name, names.first().copied())),
        None => Ok(()),
    }
}

pub struct ZoneProfile {
    pub(crate) data: Arc<RwLock<ProfileData>>,
    pub(crate) registry: Option<Arc<RwLock<RegistryState>>>,
}

impl Resource for ZoneProfile {}
impl Asset for ZoneProfile {
    const TYPE_NAME: &'static str = "acacia.zone.zoneprofile";
}

impl Default for ZoneProfile {
    fn default() -> Self {
        Self {
            data: Arc::new(RwLock::new(ProfileData {
                raw: BTreeMap::new(),
                inventory: Arc::default(),
                blocks: Arc::default(),
                dropped: Arc::default(),
                allow_unknown_types: cfg!(feature = "authoring"),
                revision: next_profile_revision(),
            })),
            registry: None,
        }
    }
}

impl Clone for ZoneProfile {
    fn clone(&self) -> Self {
        let state_guard = self
            .registry
            .as_ref()
            .map(|r| r.write().expect("zone registry poisoned"));
        let mut cloned = self.data.read().expect("zone profile poisoned").clone();
        cloned.revision = next_profile_revision();
        let data = Arc::new(RwLock::new(cloned));
        if let Some(mut state) = state_guard {
            state.profiles.push(Arc::downgrade(&data));
        }
        Self {
            data,
            registry: self.registry.clone(),
        }
    }
}

impl ZoneProfile {
    pub(crate) fn insert<T>(&mut self, binding: &ZoneType<T>, value: T) -> Result<(), ZoneError> {
        self.check_world(&binding.registry)?;
        let block = (binding.encode)(&value)?;
        if self.registry.is_none() {
            let mut state = binding.registry.write().expect("zone registry poisoned");
            let slot = binding.checked_slot_with(&state)?;
            if block.schema() != binding.schema_unchecked() {
                return Err(ZoneError::new(
                    ZoneErrorCode::SchemaConflict,
                    "field block does not match the binding",
                ));
            }
            let block = SettingBlock::with_values(binding.schema_arc().clone(), block.values().to_vec())?;
            check_conflicts(&state.inventory, slot, &block)?;
            let fields = crate::profile_document::encode_fields(&block)?;
            let mut data = self.data.write().expect("zone profile poisoned");
            let mut compiled = data.recompile(state.inventory.clone(), state.allow_unknown_types)?;
            compiled.set_block(slot, block, fields);
            *data = compiled;
            state.profiles.push(Arc::downgrade(&self.data));
            self.registry = Some(binding.registry.clone());
            return Ok(());
        }
        let state = binding.registry.read().expect("zone registry poisoned");
        let slot = binding.checked_slot_with(&state)?;
        if block.schema() != binding.schema_unchecked() {
            return Err(ZoneError::new(
                ZoneErrorCode::SchemaConflict,
                "field block does not match the binding",
            ));
        }
        let block = SettingBlock::with_values(binding.schema_arc().clone(), block.values().to_vec())?;
        check_conflicts(&state.inventory, slot, &block)?;
        let fields = crate::profile_document::encode_fields(&block)?;
        let mut data = self.data.write().expect("zone profile poisoned");
        data.set_block(slot, block, fields);
        Ok(())
    }

    pub fn get<T>(&self, binding: &ZoneType<T>) -> Result<Option<T>, ZoneError> {
        self.check_world(&binding.registry)?;
        let state = binding.registry.read().expect("zone registry poisoned");
        let slot = binding.checked_slot_with(&state)?;
        let data = self.data.read().expect("zone profile poisoned");
        data.blocks
            .get(slot)
            .and_then(Option::as_ref)
            .map(binding.decode_ref)
            .transpose()
    }

    pub(crate) fn remove<T>(&mut self, binding: &ZoneType<T>) -> Result<bool, ZoneError> {
        self.check_world(&binding.registry)?;
        let state = binding.registry.read().expect("zone registry poisoned");
        let slot = binding.checked_slot_with(&state)?;
        let type_name = &binding.schema_unchecked().type_name;
        let mut data = self.data.write().expect("zone profile poisoned");
        let removed = data.raw.remove(type_name).is_some();
        if data.blocks.get(slot).is_some_and(Option::is_some) {
            Arc::make_mut(&mut data.blocks)[slot] = None;
        }
        if removed {
            data.forget_dropped(type_name);
            data.revision = next_profile_revision();
        }
        Ok(removed)
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub(crate) fn snapshot_revision(&self) -> u64 {
        self.data.read().expect("zone profile poisoned").revision
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub(crate) fn snapshot_blocks(
        &self,
        inventory: &Arc<Inventory>,
        allow_unknown_types: bool,
    ) -> Result<(CompiledBlocks, Arc<Vec<DroppedValue>>), ZoneError> {
        let data = self.data.read().expect("zone profile poisoned");
        if data.inventory.epoch == inventory.epoch && Arc::ptr_eq(&data.inventory, inventory) {
            return Ok((data.blocks.clone(), data.dropped.clone()));
        }
        if data.raw.is_empty() {
            return Ok(Default::default());
        }
        let recompiled = data.recompile(inventory.clone(), allow_unknown_types)?;
        Ok((recompiled.blocks, recompiled.dropped))
    }

    pub fn type_names(&self) -> impl Iterator<Item = String> {
        self.data
            .read()
            .expect("zone profile poisoned")
            .raw
            .keys()
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
    }

    /// Fails with the first value its type cannot take. A profile that loads
    /// with one goes on without it.
    pub fn validate(&self) -> Result<(), ZoneError> {
        let data = self.data.read().expect("zone profile poisoned");
        let compiled = data.recompile(data.inventory.clone(), data.allow_unknown_types)?;
        compiled
            .dropped
            .first()
            .map_or(Ok(()), |value| Err(value.error.clone()))
    }

    pub(crate) fn decode_bytes(bytes: &[u8], registry: &ZoneOverrideRegistry) -> Result<Self, ZoneError> {
        let raw = decode_document(bytes)?;
        let mut profile = Self::default();
        profile.data.write().expect("zone profile poisoned").raw = raw;
        profile.attach(&registry.state)?;
        Ok(profile)
    }

    pub(crate) fn load(world: &World, asset_id: AssetId) -> Handle<Self> {
        if asset_id == AssetId::NIL {
            return Handle::new(asset_id);
        }
        world
            .get_resource::<AssetServer>()
            .map_or_else(|| Handle::new(asset_id), |server| server.load(asset_id))
    }

    pub(crate) fn publish(&self, world: &World, asset_id: AssetId) -> Result<Handle<Self>, ZoneError> {
        self.validate()?;
        let server = world
            .get_resource::<AssetServer>()
            .ok_or_else(|| ZoneError::new(ZoneErrorCode::UnavailableContent, "world has no asset server"))?;
        let id = if asset_id == AssetId::NIL {
            AssetId::new()
        } else {
            asset_id
        };
        let bytes = self.encode_bytes()?;
        let handle = if let Some(handle) = server.get_handle::<Self>(id) {
            server
                .perform_reload(id, &bytes)
                .map_err(|e| ZoneError::new(ZoneErrorCode::InvalidValue, e.to_string()))?;
            handle
        } else {
            server.load_from_bytes::<Self>(id, &bytes)
        };
        if handle.get().is_none() {
            return Err(ZoneError::new(
                ZoneErrorCode::UnavailableContent,
                "profile could not be published",
            ));
        }
        Ok(handle)
    }

    pub(crate) fn encode_bytes(&self) -> Result<Vec<u8>, ZoneError> {
        self.validate()?;
        encode_document(&self.data.read().expect("zone profile poisoned").raw)
    }

    fn check_world(&self, registry: &Arc<RwLock<RegistryState>>) -> Result<(), ZoneError> {
        if self.registry.as_ref().is_some_and(|own| !Arc::ptr_eq(own, registry)) {
            return Err(ZoneError::new(
                ZoneErrorCode::StaleBinding,
                "binding belongs to another world",
            ));
        }
        Ok(())
    }

    fn attach(&mut self, registry: &Arc<RwLock<RegistryState>>) -> Result<(), ZoneError> {
        self.check_world(registry)?;
        let mut state = registry.write().expect("zone registry poisoned");
        let mut data = self.data.write().expect("zone profile poisoned");
        let compiled = data.recompile(state.inventory.clone(), state.allow_unknown_types)?;
        *data = compiled;
        if self.registry.is_none() {
            state.profiles.push(Arc::downgrade(&self.data));
            self.registry = Some(registry.clone());
        }
        Ok(())
    }
}

impl fmt::Debug for ZoneProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZoneProfile")
            .field("types", &self.type_names().collect::<Vec<_>>())
            .finish()
    }
}
