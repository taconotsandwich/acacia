use std::collections::BTreeMap;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock, Weak};

use acacia_ecs::Resource;

use crate::profile::ProfileData;
use crate::{ZoneError, ZoneErrorCode, ZoneFieldBlock, ZoneSchema};

pub trait ZoneOverride: Clone + Default + Send + Sync + 'static {
    fn schema() -> ZoneSchema;
    fn encode_fields(&self) -> Result<ZoneFieldBlock, ZoneError>;
    fn decode_fields(block: &ZoneFieldBlock) -> Result<Self, ZoneError>;
}

#[derive(Clone, Default)]
pub(crate) struct Inventory {
    pub epoch: u64,
    pub schemas: Vec<Arc<ZoneSchema>>,
    pub owners: BTreeMap<String, String>,
}

impl Inventory {
    pub fn slot(&self, name: &str) -> Option<usize> {
        self.schemas.binary_search_by(|s| s.type_name.as_str().cmp(name)).ok()
    }
}

pub(crate) struct RegistryState {
    pub inventory: Arc<Inventory>,
    pub published_epoch: Arc<AtomicU64>,
    pub profiles: Vec<Weak<RwLock<ProfileData>>>,
    pub allow_unknown_types: bool,
    pending: Option<Pending>,
    next_batch: u64,
}

impl RegistryState {
    fn with_unknown_types(allow_unknown_types: bool) -> Self {
        Self {
            inventory: Arc::default(),
            published_epoch: Arc::new(AtomicU64::new(0)),
            profiles: Vec::new(),
            allow_unknown_types,
            pending: None,
            next_batch: 0,
        }
    }
}

impl Default for RegistryState {
    fn default() -> Self {
        Self::with_unknown_types(cfg!(feature = "authoring"))
    }
}

struct Pending {
    id: u64,
    owner: String,
    schemas: BTreeMap<String, Arc<ZoneSchema>>,
    bindings: Vec<(String, Arc<BindingState>)>,
}

#[derive(Default)]
struct BindingState {
    epoch: AtomicU64,
    slot: AtomicUsize,
}

pub struct ZoneType<T> {
    pub(crate) registry: Arc<RwLock<RegistryState>>,
    published_epoch: Arc<AtomicU64>,
    schema: Arc<ZoneSchema>,
    state: Arc<BindingState>,
    marker: PhantomData<fn() -> T>,
    pub(crate) encode: fn(&T) -> Result<ZoneFieldBlock, ZoneError>,
    pub(crate) decode: fn(ZoneFieldBlock) -> Result<T, ZoneError>,
    pub(crate) decode_ref: fn(&ZoneFieldBlock) -> Result<T, ZoneError>,
}

impl<T> Clone for ZoneType<T> {
    fn clone(&self) -> Self {
        Self {
            registry: self.registry.clone(),
            published_epoch: self.published_epoch.clone(),
            schema: self.schema.clone(),
            state: self.state.clone(),
            marker: PhantomData,
            encode: self.encode,
            decode: self.decode,
            decode_ref: self.decode_ref,
        }
    }
}

impl<T> ZoneType<T> {
    pub fn schema(&self) -> Result<&ZoneSchema, ZoneError> {
        self.checked_slot()?;
        Ok(&self.schema)
    }

    pub(crate) fn schema_unchecked(&self) -> &ZoneSchema {
        &self.schema
    }

    pub(crate) fn schema_arc(&self) -> &Arc<ZoneSchema> {
        &self.schema
    }

    pub(crate) fn checked_slot_with(&self, state: &RegistryState) -> Result<usize, ZoneError> {
        let epoch = self.state.epoch.load(Ordering::Acquire);
        if epoch == 0 || state.inventory.epoch != epoch {
            return Err(
                ZoneError::new(ZoneErrorCode::StaleBinding, "schema binding is pending or stale")
                    .context(&self.schema.type_name, None),
            );
        }
        Ok(self.state.slot.load(Ordering::Relaxed))
    }

    pub(crate) fn checked_slot(&self) -> Result<usize, ZoneError> {
        self.checked_epoch_and_slot().map(|(_, slot)| slot)
    }

    pub(crate) fn checked_epoch_and_slot(&self) -> Result<(u64, usize), ZoneError> {
        let epoch = self.state.epoch.load(Ordering::Acquire);
        let published = self.published_epoch.load(Ordering::Acquire);
        if epoch == 0 || published != epoch {
            return Err(
                ZoneError::new(ZoneErrorCode::StaleBinding, "schema binding is pending or stale")
                    .context(&self.schema.type_name, None),
            );
        }
        Ok((epoch, self.state.slot.load(Ordering::Relaxed)))
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub(crate) fn encode_value(&self, value: &T) -> Result<ZoneFieldBlock, ZoneError> {
        (self.encode)(value)
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub(crate) fn decode_value(&self, block: ZoneFieldBlock) -> Result<T, ZoneError> {
        (self.decode)(block)
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub(crate) fn decode_block_ref(&self, block: &ZoneFieldBlock) -> Result<T, ZoneError> {
        (self.decode_ref)(block)
    }

    fn typed<U: ZoneOverride>(self) -> ZoneType<U> {
        ZoneType {
            registry: self.registry,
            published_epoch: self.published_epoch,
            schema: self.schema,
            state: self.state,
            marker: PhantomData,
            encode: U::encode_fields,
            decode: |block| U::decode_fields(&block),
            decode_ref: U::decode_fields,
        }
    }
}

#[derive(Clone, Default)]
pub struct ZoneOverrideRegistry {
    pub(crate) state: Arc<RwLock<RegistryState>>,
}
impl Resource for ZoneOverrideRegistry {}

impl ZoneOverrideRegistry {
    #[doc(hidden)]
    pub fn new_runtime() -> Self {
        Self {
            state: Arc::new(RwLock::new(RegistryState::with_unknown_types(false))),
        }
    }

    #[doc(hidden)]
    pub fn new_authoring() -> Self {
        Self {
            state: Arc::new(RwLock::new(RegistryState::with_unknown_types(true))),
        }
    }

    pub fn begin_registration(&self, owner: &str) -> Result<ZoneRegistration, ZoneError> {
        if owner.trim().is_empty() {
            return Err(ZoneError::new(
                ZoneErrorCode::InvalidSchema,
                "registration needs a stable owner",
            ));
        }
        let mut state = self.state.write().expect("zone registry poisoned");
        if state.pending.is_some() {
            return Err(ZoneError::new(
                ZoneErrorCode::SchemaConflict,
                "another registration is pending",
            ));
        }
        state.next_batch = state.next_batch.checked_add(1).expect("zone batch ids exhausted");
        let id = state.next_batch;
        state.pending = Some(Pending {
            id,
            owner: owner.into(),
            schemas: BTreeMap::new(),
            bindings: Vec::new(),
        });
        Ok(ZoneRegistration {
            registry: self.clone(),
            id,
            finished: false,
        })
    }

    pub fn register<T: ZoneOverride>(&self) -> Result<ZoneType<T>, ZoneError> {
        let id = self
            .state
            .read()
            .expect("zone registry poisoned")
            .pending
            .as_ref()
            .map(|p| p.id);
        match id {
            Some(id) => self.stage(id, T::schema()).map(ZoneType::typed),
            None => self.bind_typed::<T>(),
        }
    }

    pub fn bind(&self, type_name: &str) -> Result<ZoneType<ZoneFieldBlock>, ZoneError> {
        let state = self.state.read().expect("zone registry poisoned");
        let inventory = &state.inventory;
        let slot = inventory.slot(type_name).ok_or_else(|| {
            ZoneError::new(ZoneErrorCode::UnknownType, "type is not registered").context(type_name, None)
        })?;
        Ok(ZoneType {
            registry: self.state.clone(),
            published_epoch: state.published_epoch.clone(),
            schema: inventory.schemas[slot].clone(),
            state: Arc::new(BindingState {
                epoch: AtomicU64::new(inventory.epoch),
                slot: AtomicUsize::new(slot),
            }),
            marker: PhantomData,
            encode: |block| Ok(block.clone()),
            decode: Ok,
            decode_ref: |block| Ok(block.clone()),
        })
    }

    pub fn schemas(&self) -> Vec<ZoneSchema> {
        self.state
            .read()
            .expect("zone registry poisoned")
            .inventory
            .schemas
            .iter()
            .map(|s| (**s).clone())
            .collect()
    }

    pub fn unregister(&self, owner: &str) -> Result<(), ZoneError> {
        self.begin_registration(owner)?.commit()
    }

    pub(crate) fn bind_typed<T: ZoneOverride>(&self) -> Result<ZoneType<T>, ZoneError> {
        let schema = T::schema();
        let binding = self.bind(&schema.type_name)?;
        if binding.schema.as_ref() != &schema {
            return Err(ZoneError::new(
                ZoneErrorCode::SchemaConflict,
                "codec does not match the registered schema",
            )
            .context(&schema.type_name, None));
        }
        Ok(binding.typed())
    }

    fn stage(&self, id: u64, schema: ZoneSchema) -> Result<ZoneType<ZoneFieldBlock>, ZoneError> {
        schema.validate()?;
        let mut state = self.state.write().expect("zone registry poisoned");
        let pending = state
            .pending
            .as_mut()
            .filter(|p| p.id == id)
            .ok_or_else(|| ZoneError::new(ZoneErrorCode::StaleHandle, "registration has ended"))?;
        if pending.schemas.contains_key(&schema.type_name) {
            return Err(
                ZoneError::new(ZoneErrorCode::SchemaConflict, "owner declares a type twice")
                    .context(&schema.type_name, None),
            );
        }
        let schema = Arc::new(schema);
        let binding = Arc::new(BindingState::default());
        pending.bindings.push((schema.type_name.clone(), binding.clone()));
        pending.schemas.insert(schema.type_name.clone(), schema.clone());
        Ok(ZoneType {
            registry: self.state.clone(),
            published_epoch: state.published_epoch.clone(),
            schema,
            state: binding,
            marker: PhantomData,
            encode: |block| Ok(block.clone()),
            decode: Ok,
            decode_ref: |block| Ok(block.clone()),
        })
    }
}

pub struct ZoneRegistration {
    registry: ZoneOverrideRegistry,
    id: u64,
    finished: bool,
}

impl ZoneRegistration {
    pub fn register<T: ZoneOverride>(&self) -> Result<ZoneType<T>, ZoneError> {
        self.registry.stage(self.id, T::schema()).map(ZoneType::typed)
    }

    pub fn register_schema(&self, schema: ZoneSchema) -> Result<ZoneType<ZoneFieldBlock>, ZoneError> {
        self.registry.stage(self.id, schema)
    }

    pub fn commit(mut self) -> Result<(), ZoneError> {
        let mut state = self.registry.state.write().expect("zone registry poisoned");
        if !state.pending.as_ref().is_some_and(|p| p.id == self.id) {
            return Err(ZoneError::new(ZoneErrorCode::StaleHandle, "registration has ended"));
        }
        let pending = state.pending.take().expect("checked matching pending registration");
        self.finished = true;
        let mut schemas: BTreeMap<_, _> = state
            .inventory
            .schemas
            .iter()
            .filter(|schema| state.inventory.owners[&schema.type_name] != pending.owner)
            .map(|schema| (schema.type_name.clone(), schema.clone()))
            .collect();
        let mut owners = state.inventory.owners.clone();
        owners.retain(|_, owner| owner != &pending.owner);
        for (name, schema) in &pending.schemas {
            if schemas.contains_key(name) {
                return Err(ZoneError::new(
                    ZoneErrorCode::SchemaConflict,
                    "stable type name already has another owner",
                )
                .context(name, None));
            }
            schemas.insert(name.clone(), schema.clone());
            owners.insert(name.clone(), pending.owner.clone());
        }
        let schemas: Vec<_> = schemas.into_values().collect();
        let changed =
            schemas != state.inventory.schemas || owners != state.inventory.owners || !pending.bindings.is_empty();
        let epoch = if changed {
            state.inventory.epoch.checked_add(1).expect("zone epoch exhausted")
        } else {
            state.inventory.epoch
        };
        let inventory = Arc::new(Inventory { epoch, schemas, owners });
        state.profiles.retain(|profile| profile.strong_count() > 0);
        let allow_unknown_types = state.allow_unknown_types;
        let mut replacements = Vec::new();
        for profile in state.profiles.iter().filter_map(Weak::upgrade) {
            let replacement = profile
                .read()
                .expect("zone profile poisoned")
                .recompile(inventory.clone(), allow_unknown_types)?;
            replacements.push((profile, replacement));
        }
        for (profile, replacement) in replacements {
            *profile.write().expect("zone profile poisoned") = replacement;
        }
        state.inventory = inventory.clone();
        for (name, binding) in pending.bindings {
            binding
                .slot
                .store(inventory.slot(&name).expect("staged type published"), Ordering::Relaxed);
            binding.epoch.store(epoch, Ordering::Release);
        }
        state.published_epoch.store(epoch, Ordering::Release);
        Ok(())
    }

    pub fn abort(mut self) {
        self.clear();
    }

    fn clear(&mut self) {
        if !self.finished {
            let mut state = self.registry.state.write().expect("zone registry poisoned");
            if state.pending.as_ref().is_some_and(|p| p.id == self.id) {
                state.pending = None;
            }
            self.finished = true;
        }
    }
}

impl Drop for ZoneRegistration {
    fn drop(&mut self) {
        self.clear();
    }
}

impl<T: ZoneOverride> TryFrom<ZoneType<ZoneFieldBlock>> for ZoneType<T> {
    type Error = ZoneError;
    fn try_from(binding: ZoneType<ZoneFieldBlock>) -> Result<Self, Self::Error> {
        if binding.schema()? != &T::schema() {
            return Err(ZoneError::new(
                ZoneErrorCode::SchemaConflict,
                "codec does not match the registered schema",
            ));
        }
        Ok(binding.typed())
    }
}
