use std::collections::BTreeMap;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock, Weak};

use acacia_core::{SettingBlock, SettingSchema};
use acacia_ecs::Resource;

use crate::profile::ProfileData;
use crate::{ZoneError, ZoneErrorCode, ZoneResolveMode};

pub trait ZoneOverride: Clone + Default + Send + Sync + 'static {
    fn schema() -> SettingSchema;
    fn resolve_mode() -> ZoneResolveMode;
    /// The check that names the fields of a value that do not work together,
    /// such as a minimum above its maximum, or none when every mix of valid
    /// fields works. Profiles and resolution drop the fields it names.
    fn conflicts() -> Option<fn(&Self) -> &'static [&'static str]> {
        None
    }
    fn encode_fields(&self) -> Result<SettingBlock, ZoneError>;
    fn decode_fields(block: &SettingBlock) -> Result<Self, ZoneError>;
}

/// The conflicting fields of a block of one type, see
/// [`ZoneOverride::conflicts`].
pub(crate) type BlockConflicts = fn(&SettingBlock) -> &'static [&'static str];

fn block_conflicts<T: ZoneOverride>(block: &SettingBlock) -> &'static [&'static str] {
    let Some(conflicts) = T::conflicts() else {
        return &[];
    };
    T::decode_fields(block).map_or(&[], |value| conflicts(&value))
}

#[derive(Clone)]
struct Entry {
    schema: Arc<SettingSchema>,
    mode: ZoneResolveMode,
    conflicts: Option<BlockConflicts>,
}

#[derive(Clone, Default)]
pub(crate) struct Inventory {
    pub epoch: u64,
    pub schemas: Vec<Arc<SettingSchema>>,
    pub modes: Vec<ZoneResolveMode>,
    pub conflicts: Vec<Option<BlockConflicts>>,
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
    schemas: BTreeMap<String, Entry>,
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
    schema: Arc<SettingSchema>,
    resolve_mode: ZoneResolveMode,
    state: Arc<BindingState>,
    marker: PhantomData<fn() -> T>,
    pub(crate) encode: fn(&T) -> Result<SettingBlock, ZoneError>,
    pub(crate) decode: fn(SettingBlock) -> Result<T, ZoneError>,
    pub(crate) decode_ref: fn(&SettingBlock) -> Result<T, ZoneError>,
}

impl<T> Clone for ZoneType<T> {
    fn clone(&self) -> Self {
        Self {
            registry: self.registry.clone(),
            published_epoch: self.published_epoch.clone(),
            schema: self.schema.clone(),
            resolve_mode: self.resolve_mode,
            state: self.state.clone(),
            marker: PhantomData,
            encode: self.encode,
            decode: self.decode,
            decode_ref: self.decode_ref,
        }
    }
}

impl<T> ZoneType<T> {
    pub fn schema(&self) -> Result<&SettingSchema, ZoneError> {
        self.checked_slot()?;
        Ok(&self.schema)
    }

    pub fn resolve_mode(&self) -> ZoneResolveMode {
        self.resolve_mode
    }

    pub(crate) fn schema_unchecked(&self) -> &SettingSchema {
        &self.schema
    }

    pub(crate) fn schema_arc(&self) -> &Arc<SettingSchema> {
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
    pub(crate) fn encode_value(&self, value: &T) -> Result<SettingBlock, ZoneError> {
        (self.encode)(value)
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub(crate) fn decode_value(&self, block: SettingBlock) -> Result<T, ZoneError> {
        (self.decode)(block)
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub(crate) fn decode_block_ref(&self, block: &SettingBlock) -> Result<T, ZoneError> {
        (self.decode_ref)(block)
    }

    fn typed<U: ZoneOverride>(self) -> ZoneType<U> {
        ZoneType {
            registry: self.registry,
            published_epoch: self.published_epoch,
            schema: self.schema,
            resolve_mode: self.resolve_mode,
            state: self.state,
            marker: PhantomData,
            encode: U::encode_fields,
            decode: |block| U::decode_fields(&block),
            decode_ref: U::decode_fields,
        }
    }
}

/// The world's override types: every registered schema, by type name, with
/// its owner. A script reaches it as a resource to bind the override types it
/// declares.
#[derive(Clone, Default)]
pub struct ZoneOverrideRegistry {
    pub(crate) state: Arc<RwLock<RegistryState>>,
}
impl Resource for ZoneOverrideRegistry {}

impl ZoneOverrideRegistry {
    pub(crate) fn new_runtime() -> Self {
        Self {
            state: Arc::new(RwLock::new(RegistryState::with_unknown_types(false))),
        }
    }

    pub(crate) fn new_authoring() -> Self {
        Self {
            state: Arc::new(RwLock::new(RegistryState::with_unknown_types(true))),
        }
    }

    pub(crate) fn begin_registration(&self, owner: &str) -> Result<ZoneRegistration, ZoneError> {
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

    /// The binding of override type `T`. Inside a pending registration batch
    /// this stages `T`'s schema; otherwise it binds the registered type of
    /// `T`'s name, which fails with `UnknownType` when nobody registered it and
    /// with `SchemaConflict` when its schema differs from `T`'s.
    pub fn register<T: ZoneOverride>(&self) -> Result<ZoneType<T>, ZoneError> {
        let id = self
            .state
            .read()
            .expect("zone registry poisoned")
            .pending
            .as_ref()
            .map(|p| p.id);
        match id {
            Some(id) => self.stage_typed::<T>(id),
            None => self.bind_typed::<T>(),
        }
    }

    pub(crate) fn bind(&self, type_name: &str) -> Result<ZoneType<SettingBlock>, ZoneError> {
        let state = self.state.read().expect("zone registry poisoned");
        let inventory = &state.inventory;
        let slot = inventory.slot(type_name).ok_or_else(|| {
            ZoneError::new(ZoneErrorCode::UnknownType, "type is not registered").context(type_name, None)
        })?;
        Ok(ZoneType {
            registry: self.state.clone(),
            published_epoch: state.published_epoch.clone(),
            schema: inventory.schemas[slot].clone(),
            resolve_mode: inventory.modes[slot],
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

    pub(crate) fn schemas(&self) -> Vec<(SettingSchema, ZoneResolveMode)> {
        let state = self.state.read().expect("zone registry poisoned");
        let inventory = &state.inventory;
        inventory
            .schemas
            .iter()
            .zip(&inventory.modes)
            .map(|(schema, mode)| ((**schema).clone(), *mode))
            .collect()
    }

    pub(crate) fn unregister(&self, owner: &str) -> Result<(), ZoneError> {
        self.begin_registration(owner)?.commit()
    }

    pub(crate) fn bind_typed<T: ZoneOverride>(&self) -> Result<ZoneType<T>, ZoneError> {
        let schema = T::schema();
        let binding = self.bind(&schema.type_name)?;
        if binding.schema.as_ref() != &schema || binding.resolve_mode != T::resolve_mode() {
            return Err(ZoneError::new(
                ZoneErrorCode::SchemaConflict,
                "codec does not match the registered schema",
            )
            .context(&schema.type_name, None));
        }
        Ok(binding.typed())
    }

    fn stage_typed<T: ZoneOverride>(&self, id: u64) -> Result<ZoneType<T>, ZoneError> {
        let conflicts = T::conflicts().map(|_| block_conflicts::<T> as BlockConflicts);
        self.stage(id, T::schema(), T::resolve_mode(), conflicts)
            .map(ZoneType::typed)
    }

    fn stage(
        &self,
        id: u64,
        schema: SettingSchema,
        resolve_mode: ZoneResolveMode,
        conflicts: Option<BlockConflicts>,
    ) -> Result<ZoneType<SettingBlock>, ZoneError> {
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
        pending.schemas.insert(
            schema.type_name.clone(),
            Entry {
                schema: schema.clone(),
                mode: resolve_mode,
                conflicts,
            },
        );
        Ok(ZoneType {
            registry: self.state.clone(),
            published_epoch: state.published_epoch.clone(),
            schema,
            resolve_mode,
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
    /// The binding of override type `T`. Inside a pending registration batch
    /// this stages `T`'s schema; otherwise it binds the registered type of
    /// `T`'s name, which fails with `UnknownType` when nobody registered it and
    /// with `SchemaConflict` when its schema differs from `T`'s.
    pub fn register<T: ZoneOverride>(&self) -> Result<ZoneType<T>, ZoneError> {
        self.registry.stage_typed::<T>(self.id)
    }

    pub fn register_schema(
        &self,
        schema: SettingSchema,
        resolve_mode: ZoneResolveMode,
    ) -> Result<ZoneType<SettingBlock>, ZoneError> {
        self.registry.stage(self.id, schema, resolve_mode, None)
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
            .zip(&state.inventory.modes)
            .zip(&state.inventory.conflicts)
            .filter(|((schema, _), _)| state.inventory.owners[&schema.type_name] != pending.owner)
            .map(|((schema, mode), conflicts)| {
                let entry = Entry {
                    schema: schema.clone(),
                    mode: *mode,
                    conflicts: *conflicts,
                };
                (schema.type_name.clone(), entry)
            })
            .collect();
        let mut owners = state.inventory.owners.clone();
        owners.retain(|_, owner| owner != &pending.owner);
        for (name, entry) in &pending.schemas {
            if schemas.contains_key(name) {
                return Err(ZoneError::new(
                    ZoneErrorCode::SchemaConflict,
                    "stable type name already has another owner",
                )
                .context(name, None));
            }
            schemas.insert(name.clone(), entry.clone());
            owners.insert(name.clone(), pending.owner.clone());
        }
        let conflicts = schemas.values().map(|entry| entry.conflicts).collect();
        let (schemas, modes): (Vec<_>, Vec<_>) = schemas.into_values().map(|entry| (entry.schema, entry.mode)).unzip();
        let changed = schemas != state.inventory.schemas
            || modes != state.inventory.modes
            || owners != state.inventory.owners
            || !pending.bindings.is_empty();
        let epoch = if changed {
            state.inventory.epoch.checked_add(1).expect("zone epoch exhausted")
        } else {
            state.inventory.epoch
        };
        let inventory = Arc::new(Inventory {
            epoch,
            schemas,
            modes,
            conflicts,
            owners,
        });
        state.profiles.retain(|profile| profile.strong_count() > 0);
        let allow_unknown_types = state.allow_unknown_types;
        let mut replacements = Vec::new();
        for profile in state.profiles.iter().filter_map(Weak::upgrade) {
            let current = profile.read().expect("zone profile poisoned");
            let replacement = current.recompile(inventory.clone(), allow_unknown_types)?;
            if let Some(error) = current.newly_dropped(&replacement) {
                return Err(error);
            }
            drop(current);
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

impl<T: ZoneOverride> TryFrom<ZoneType<SettingBlock>> for ZoneType<T> {
    type Error = ZoneError;
    fn try_from(binding: ZoneType<SettingBlock>) -> Result<Self, ZoneError> {
        if binding.schema()? != &T::schema() || binding.resolve_mode != T::resolve_mode() {
            return Err(ZoneError::new(
                ZoneErrorCode::SchemaConflict,
                "codec does not match the registered schema",
            ));
        }
        Ok(binding.typed())
    }
}
