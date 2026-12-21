use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use acacia_binary::Value;
use acacia_core::{Asset, AssetId, Resource, SettingBlock};
use acacia_ecs::World;
use acacia_loader::{AssetServer, Handle};

use crate::profile_document::{decode_document, encode_document};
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
    pub allow_unknown_types: bool,
    pub revision: u64,
}

impl ProfileData {
    pub fn recompile(&self, inventory: Arc<Inventory>, allow_unknown_types: bool) -> Result<Self, ZoneError> {
        let mut blocks = vec![None; inventory.schemas.len()];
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
            blocks[slot] = Some(crate::profile_document::decode_fields(
                inventory.schemas[slot].clone(),
                fields,
            )?);
        }
        Ok(Self {
            raw: self.raw.clone(),
            inventory,
            blocks: Arc::new(blocks),
            allow_unknown_types,
            revision: next_profile_revision(),
        })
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
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with<T>(mut self, binding: &ZoneType<T>, value: T) -> Result<Self, ZoneError> {
        self.insert(binding, value)?;
        Ok(self)
    }

    pub fn insert<T>(&mut self, binding: &ZoneType<T>, value: T) -> Result<(), ZoneError> {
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
            let fields = crate::profile_document::encode_fields(&block)?;
            let mut data = self.data.write().expect("zone profile poisoned");
            let mut compiled = data.recompile(state.inventory.clone(), state.allow_unknown_types)?;
            compiled.raw.insert(block.schema().type_name.clone(), fields);
            Arc::make_mut(&mut compiled.blocks)[slot] = Some(block);
            compiled.revision = next_profile_revision();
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
        let fields = crate::profile_document::encode_fields(&block)?;
        let mut data = self.data.write().expect("zone profile poisoned");
        data.raw.insert(block.schema().type_name.clone(), fields);
        Arc::make_mut(&mut data.blocks)[slot] = Some(block);
        data.revision = next_profile_revision();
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

    pub fn remove<T>(&mut self, binding: &ZoneType<T>) -> Result<bool, ZoneError> {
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
    ) -> Result<(u64, CompiledBlocks), ZoneError> {
        let data = self.data.read().expect("zone profile poisoned");
        if data.inventory.epoch == inventory.epoch && Arc::ptr_eq(&data.inventory, inventory) {
            return Ok((data.revision, data.blocks.clone()));
        }
        if data.raw.is_empty() {
            return Ok((data.revision, Arc::default()));
        }
        let recompiled = data.recompile(inventory.clone(), allow_unknown_types)?;
        Ok((data.revision, recompiled.blocks))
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

    pub fn validate(&self) -> Result<(), ZoneError> {
        let data = self.data.read().expect("zone profile poisoned");
        data.recompile(data.inventory.clone(), data.allow_unknown_types)?;
        Ok(())
    }

    #[cfg(any(feature = "authoring", test))]
    pub fn encode(&self) -> Result<Vec<u8>, ZoneError> {
        self.encode_bytes()
    }

    pub(crate) fn decode_bytes(bytes: &[u8], registry: &ZoneOverrideRegistry) -> Result<Self, ZoneError> {
        let raw = decode_document(bytes)?;
        let mut profile = Self::new();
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

    fn encode_bytes(&self) -> Result<Vec<u8>, ZoneError> {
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
