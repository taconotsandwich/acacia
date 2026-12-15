use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::script_host::{CallbackMask, ScriptTypeId};

static NEXT_DISPATCH_REVISION: AtomicU64 = AtomicU64::new(1);

fn next_dispatch_revision() -> u64 {
    loop {
        let revision = NEXT_DISPATCH_REVISION.fetch_add(1, Ordering::Relaxed);
        if revision != 0 {
            return revision;
        }
    }
}

/// Error returned when registering a network contract on a script type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkContractError {
    ZeroId,
    DuplicateId,
    ScriptNotRegistered,
}

impl core::fmt::Display for NetworkContractError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::ZeroId => f.write_str("network contract ID cannot be zero"),
            Self::DuplicateId => f.write_str("network contract is already assigned to another script"),
            Self::ScriptNotRegistered => f.write_str("script must be registered before its network contract"),
        }
    }
}

impl core::error::Error for NetworkContractError {}

/// Error returned when registering a script RPC method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptRpcRegistrationError {
    InvalidMetadata,
    ScriptNotRegistered,
    ConflictingMethod,
    CapacityExceeded,
}

impl core::fmt::Display for ScriptRpcRegistrationError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidMetadata => f.write_str("invalid script RPC metadata"),
            Self::ScriptNotRegistered => f.write_str("script type must be registered before its RPC methods"),
            Self::ConflictingMethod => f.write_str("conflicting script RPC method"),
            Self::CapacityExceeded => f.write_str("script RPC method capacity exceeded"),
        }
    }
}

impl core::error::Error for ScriptRpcRegistrationError {}

/// Metadata for a registered script type.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptTypeInfo {
    /// Human-readable name of the script type (e.g. "PlayerController").
    pub name: String,
    /// Exact canonical packet layout fingerprint embedded by the weaver.
    pub layout_fingerprint: u64,
    /// Bitmask of lifecycle callbacks this type implements.
    pub callback_mask: CallbackMask,
    /// Execution order (lower runs first).
    pub execution_order: i32,
    /// Total size in bytes of the authoritative fixed field blob.
    pub field_blob_size: usize,
    /// Required alignment of the generated fixed field layout.
    pub field_blob_alignment: usize,
    /// Size in bytes of the user-defined fields only (before alignment padding).
    pub user_field_size: usize,
    /// Script types that must be present on an entity when this script is attached.
    /// Each entry is the `ScriptTypeId` of a required script type.
    pub required_components: Vec<ScriptTypeId>,
    /// Native components that must be present on an entity when this script is
    /// attached, by descriptor key. A key naming a group is met by any member.
    pub required_native_components: Vec<String>,
    pub network_type_id: u64,
    pub rpc_methods: Vec<crate::script_rpc::ScriptRpcMethod>,
}

/// Maps C# script type identifiers to their runtime metadata.
pub struct ScriptTypeMap {
    /// ScriptTypeId -> metadata.
    type_map: HashMap<ScriptTypeId, ScriptTypeInfo>,
    /// Registration-ordered script types used as the deterministic dispatch tie-breaker.
    script_types: Vec<ScriptTypeId>,
    registration_indices: HashMap<ScriptTypeId, u32>,
    /// Fresh registration set being assembled by one managed initial-load or
    /// reload pass. It is invisible to runtime lookups until paired metadata
    /// validates and commits the complete set.
    staged: Option<StagedScriptRegistrations>,
    dispatch_revision: u64,
    active_revision: u64,
}

struct StagedScriptRegistrations {
    type_map: HashMap<ScriptTypeId, ScriptTypeInfo>,
    script_types: Vec<ScriptTypeId>,
    registration_indices: HashMap<ScriptTypeId, u32>,
}

impl ScriptTypeMap {
    pub fn new() -> Self {
        Self {
            type_map: HashMap::new(),
            script_types: Vec::new(),
            registration_indices: HashMap::new(),
            staged: None,
            dispatch_revision: next_dispatch_revision(),
            active_revision: 1,
        }
    }

    /// Begin a fresh transactional managed registration pass.
    pub fn begin_registration_set(&mut self) {
        self.staged = Some(StagedScriptRegistrations {
            type_map: HashMap::new(),
            script_types: Vec::new(),
            registration_indices: HashMap::new(),
        });
    }

    /// Return whether registrations are currently being staged.
    pub fn registration_set_active(&self) -> bool {
        self.staged.is_some()
    }

    /// Discard an incomplete registration pass without changing active types.
    pub fn abort_registration_set(&mut self) {
        self.staged = None;
    }

    /// Atomically replace the active registration set with the validated pass.
    pub fn commit_registration_set(&mut self) {
        let Some(staged) = self.staged.take() else {
            return;
        };
        let dispatch_changed = self.script_types != staged.script_types
            || Self::dispatch_metadata_changed(&self.type_map, &staged.type_map);
        let active_changed = Self::active_metadata_changed(&self.type_map, &staged.type_map);
        self.type_map = staged.type_map;
        self.script_types = staged.script_types;
        self.registration_indices = staged.registration_indices;
        if dispatch_changed {
            self.bump_dispatch_revision();
        }
        if active_changed {
            self.advance_active_revision();
        }
    }

    pub fn register_network_contract(
        &mut self,
        script_type: ScriptTypeId,
        network_type: u64,
    ) -> Result<(), NetworkContractError> {
        if network_type == 0 {
            return Err(NetworkContractError::ZeroId);
        }
        let staged = self.staged.is_some();
        let types = self.staged.as_mut().map_or(&mut self.type_map, |set| &mut set.type_map);
        if types
            .iter()
            .any(|(id, info)| *id != script_type && info.network_type_id == network_type)
        {
            return Err(NetworkContractError::DuplicateId);
        }
        let info = types
            .get_mut(&script_type)
            .ok_or(NetworkContractError::ScriptNotRegistered)?;
        if info.network_type_id == network_type {
            return Ok(());
        }
        info.network_type_id = network_type;
        if !staged {
            self.advance_active_revision();
        }
        Ok(())
    }

    pub fn rpc_methods(&self) -> impl Iterator<Item = crate::script_rpc::ScriptRpcMethod> + '_ {
        self.type_map.values().flat_map(|info| info.rpc_methods.iter().copied())
    }

    pub fn register_rpc(
        &mut self,
        method: crate::script_rpc::ScriptRpcMethod,
    ) -> Result<(), ScriptRpcRegistrationError> {
        if !method.is_valid() {
            return Err(ScriptRpcRegistrationError::InvalidMetadata);
        }
        let staged = self.staged.is_some();
        let types = self.staged.as_mut().map_or(&mut self.type_map, |set| &mut set.type_map);
        let script_type = ScriptTypeId::from_raw_unchecked(method.script_type);
        if !types.contains_key(&script_type) {
            return Err(ScriptRpcRegistrationError::ScriptNotRegistered);
        }
        if let Some(existing) = types
            .values()
            .flat_map(|info| &info.rpc_methods)
            .find(|m| m.id == method.id)
        {
            return if *existing == method {
                Ok(())
            } else {
                Err(ScriptRpcRegistrationError::ConflictingMethod)
            };
        }
        if types.values().map(|info| info.rpc_methods.len()).sum::<usize>() >= 4096 {
            return Err(ScriptRpcRegistrationError::CapacityExceeded);
        }
        let info = types.get_mut(&script_type).unwrap();
        info.rpc_methods.push(method);
        info.rpc_methods.sort_by_key(|method| method.id);
        if !staged {
            self.advance_active_revision();
        }
        Ok(())
    }

    pub const fn active_revision(&self) -> u64 {
        self.active_revision
    }

    fn dispatch_metadata_changed(
        active: &HashMap<ScriptTypeId, ScriptTypeInfo>,
        candidate: &HashMap<ScriptTypeId, ScriptTypeInfo>,
    ) -> bool {
        active.len() != candidate.len()
            || active.iter().any(|(script_type_id, info)| {
                candidate.get(script_type_id).is_none_or(|candidate| {
                    info.callback_mask != candidate.callback_mask || info.execution_order != candidate.execution_order
                })
            })
    }

    fn active_metadata_changed(
        active: &HashMap<ScriptTypeId, ScriptTypeInfo>,
        candidate: &HashMap<ScriptTypeId, ScriptTypeInfo>,
    ) -> bool {
        active.len() != candidate.len()
            || active.iter().any(|(script_type_id, info)| {
                candidate.get(script_type_id).is_none_or(|candidate| {
                    info.network_type_id != candidate.network_type_id
                        || info.layout_fingerprint != candidate.layout_fingerprint
                        || info.execution_order != candidate.execution_order
                        || info.field_blob_size != candidate.field_blob_size
                        || info.field_blob_alignment != candidate.field_blob_alignment
                        || info.user_field_size != candidate.user_field_size
                        || info.required_components != candidate.required_components
                        || info.required_native_components != candidate.required_native_components
                        || info.rpc_methods != candidate.rpc_methods
                })
            })
    }

    /// Return the registration being assembled, falling back to active state
    /// for direct native/test registration outside a managed batch.
    pub fn registration_info(&self, script_type_id: ScriptTypeId) -> Option<&ScriptTypeInfo> {
        self.staged
            .as_ref()
            .and_then(|staged| staged.type_map.get(&script_type_id))
            .or_else(|| self.type_map.get(&script_type_id))
    }

    /// Return only the committed runtime registration for a type.
    pub fn active_info(&self, script_type_id: ScriptTypeId) -> Option<&ScriptTypeInfo> {
        self.type_map.get(&script_type_id)
    }

    /// Return whether a type exists in the current registration target.
    pub fn is_registration_registered(&self, script_type_id: ScriptTypeId) -> bool {
        self.staged.as_ref().map_or_else(
            || self.type_map.contains_key(&script_type_id),
            |staged| staged.type_map.contains_key(&script_type_id),
        )
    }

    /// Drop one staged registration the commit refuses to accept, so the
    /// quarantined type never reaches the active map while the rest of the set
    /// commits. Registration indices stay contiguous in staging order.
    pub fn quarantine_staged_type(&mut self, script_type_id: ScriptTypeId) {
        let Some(staged) = self.staged.as_mut() else {
            return;
        };
        if staged.type_map.remove(&script_type_id).is_none() {
            return;
        }
        staged.script_types.retain(|staged_id| *staged_id != script_type_id);
        staged.registration_indices.clear();
        for (index, staged_id) in staged.script_types.iter().enumerate() {
            staged.registration_indices.insert(*staged_id, index as u32);
        }
    }

    /// Snapshot the complete canonical set to validate against paired metadata.
    pub fn registration_snapshot(&self) -> Vec<(ScriptTypeId, String, u64)> {
        let source = self.staged.as_ref().map_or(&self.type_map, |staged| &staged.type_map);
        source
            .iter()
            .map(|(type_id, info)| (*type_id, info.name.clone(), info.layout_fingerprint))
            .collect()
    }

    /// Register a script type.
    pub fn register(
        &mut self,
        script_type_id: ScriptTypeId,
        name: String,
        layout_fingerprint: u64,
        callback_mask: CallbackMask,
    ) {
        debug_assert_ne!(layout_fingerprint, 0);
        if let Some(staged) = self.staged.as_mut() {
            if let Some(existing) = staged.type_map.get_mut(&script_type_id) {
                existing.name = name;
                existing.layout_fingerprint = layout_fingerprint;
                existing.callback_mask = callback_mask;
                return;
            }

            let (field_blob_size, field_blob_alignment, user_field_size) =
                self.type_map.get(&script_type_id).map_or((0, 1, 0), |existing| {
                    (
                        existing.field_blob_size,
                        existing.field_blob_alignment,
                        existing.user_field_size,
                    )
                });
            let registration_index = staged.script_types.len() as u32;
            staged.type_map.insert(
                script_type_id,
                ScriptTypeInfo {
                    name,
                    layout_fingerprint,
                    callback_mask,
                    execution_order: 0,
                    field_blob_size,
                    field_blob_alignment,
                    user_field_size,
                    required_components: Vec::new(),
                    required_native_components: Vec::new(),
                    network_type_id: script_type_id.value(),
                    rpc_methods: Vec::new(),
                },
            );
            staged.script_types.push(script_type_id);
            staged.registration_indices.insert(script_type_id, registration_index);
        } else if let Some(existing) = self.type_map.get_mut(&script_type_id) {
            let dispatch_changed = existing.callback_mask != callback_mask;
            let active_changed = existing.layout_fingerprint != layout_fingerprint;
            existing.name = name;
            existing.layout_fingerprint = layout_fingerprint;
            existing.callback_mask = callback_mask;
            if dispatch_changed {
                self.bump_dispatch_revision();
            }
            if active_changed {
                self.advance_active_revision();
            }
        } else {
            let registration_index = self.script_types.len() as u32;
            self.type_map.insert(
                script_type_id,
                ScriptTypeInfo {
                    name,
                    layout_fingerprint,
                    callback_mask,
                    execution_order: 0,
                    field_blob_size: 0,
                    field_blob_alignment: 1,
                    user_field_size: 0,
                    required_components: Vec::new(),
                    required_native_components: Vec::new(),
                    network_type_id: script_type_id.value(),
                    rpc_methods: Vec::new(),
                },
            );
            self.script_types.push(script_type_id);
            self.registration_indices.insert(script_type_id, registration_index);
            self.bump_dispatch_revision();
            self.advance_active_revision();
        }
    }

    /// Return the committed deterministic dispatch position for a script type.
    pub fn dispatch_registration_index(&self, script_type_id: ScriptTypeId) -> Option<u32> {
        self.type_map.get(&script_type_id)?;
        self.registration_indices.get(&script_type_id).copied()
    }

    /// Look up the full info for a script type.
    pub fn get(&self, script_type_id: ScriptTypeId) -> Option<&ScriptTypeInfo> {
        self.type_map.get(&script_type_id)
    }

    /// Look up the callback mask for a script type.
    pub fn callback_mask(&self, script_type_id: ScriptTypeId) -> Option<CallbackMask> {
        self.type_map.get(&script_type_id).map(|i| i.callback_mask)
    }

    /// Look up the name of a registered script type.
    pub fn type_name(&self, script_type_id: ScriptTypeId) -> Option<&str> {
        self.type_map.get(&script_type_id).map(|i| i.name.as_str())
    }

    /// Return the exact woven packet layout fingerprint for a script type.
    pub fn layout_fingerprint(&self, script_type_id: ScriptTypeId) -> Option<u64> {
        self.type_map.get(&script_type_id).map(|info| info.layout_fingerprint)
    }

    /// Return true if the given script type has been registered.
    pub fn is_registered(&self, script_type_id: ScriptTypeId) -> bool {
        self.type_map.contains_key(&script_type_id)
    }

    /// Set the execution order for a registered script type.
    pub fn set_execution_order(&mut self, script_type_id: ScriptTypeId, order: i32) {
        if let Some(staged) = self.staged.as_mut() {
            if let Some(info) = staged.type_map.get_mut(&script_type_id) {
                info.execution_order = order;
            }
            return;
        }
        if let Some(info) = self.type_map.get_mut(&script_type_id)
            && info.execution_order != order
        {
            info.execution_order = order;
            self.bump_dispatch_revision();
            self.advance_active_revision();
        }
    }

    /// Get the execution order for a registered script type.
    pub fn execution_order(&self, script_type_id: ScriptTypeId) -> i32 {
        self.type_map.get(&script_type_id).map_or(0, |i| i.execution_order)
    }

    /// Set the required components for a registered script type.
    pub fn set_required_components(&mut self, script_type_id: ScriptTypeId, components: Vec<ScriptTypeId>) {
        if let Some(staged) = self.staged.as_mut() {
            if let Some(info) = staged.type_map.get_mut(&script_type_id) {
                info.required_components = components;
            }
            return;
        }
        let changed = self.type_map.get_mut(&script_type_id).is_some_and(|info| {
            if info.required_components == components {
                return false;
            }
            info.required_components = components;
            true
        });
        if changed {
            self.advance_active_revision();
        }
    }

    /// Get the required components for a registered script type.
    pub fn required_components(&self, script_type_id: ScriptTypeId) -> &[ScriptTypeId] {
        self.type_map
            .get(&script_type_id)
            .map_or(&[], |i| &i.required_components)
    }

    /// Set the native components, by descriptor key, a registered script type
    /// requires.
    pub fn set_required_native_components(&mut self, script_type_id: ScriptTypeId, components: Vec<String>) {
        if let Some(staged) = self.staged.as_mut() {
            if let Some(info) = staged.type_map.get_mut(&script_type_id) {
                info.required_native_components = components;
            }
            return;
        }
        let changed = self.type_map.get_mut(&script_type_id).is_some_and(|info| {
            if info.required_native_components == components {
                return false;
            }
            info.required_native_components = components;
            true
        });
        if changed {
            self.advance_active_revision();
        }
    }

    /// Get the native components, by descriptor key, a registered script type
    /// requires.
    pub fn required_native_components(&self, script_type_id: ScriptTypeId) -> &[String] {
        self.type_map
            .get(&script_type_id)
            .map_or(&[], |i| &i.required_native_components)
    }

    /// Register fixed-field storage metadata for a script type.
    ///
    /// `blob_size` is the total (aligned) blob size holding the user serialized
    /// fields. `user_field_size` is the user-defined field size before padding.
    pub fn register_field_blob(
        &mut self,
        script_type_id: ScriptTypeId,
        blob_size: usize,
        blob_alignment: usize,
        user_field_size: usize,
    ) {
        if let Some(staged) = self.staged.as_mut() {
            if let Some(info) = staged.type_map.get_mut(&script_type_id) {
                info.field_blob_size = blob_size;
                info.field_blob_alignment = blob_alignment;
                info.user_field_size = user_field_size;
            }
            return;
        }
        let changed = self.type_map.get_mut(&script_type_id).is_some_and(|info| {
            if info.field_blob_size == blob_size
                && info.field_blob_alignment == blob_alignment
                && info.user_field_size == user_field_size
            {
                return false;
            }
            info.field_blob_size = blob_size;
            info.field_blob_alignment = blob_alignment;
            info.user_field_size = user_field_size;
            true
        });
        if changed {
            self.advance_active_revision();
        }
    }

    /// Clear staged/active fixed-field storage metadata for a fieldless type.
    pub fn clear_field_blob(&mut self, script_type_id: ScriptTypeId) {
        if let Some(staged) = self.staged.as_mut() {
            if let Some(info) = staged.type_map.get_mut(&script_type_id) {
                info.field_blob_size = 0;
                info.field_blob_alignment = 1;
                info.user_field_size = 0;
            }
            return;
        }
        let changed = self.type_map.get_mut(&script_type_id).is_some_and(|info| {
            if info.field_blob_size == 0 && info.field_blob_alignment == 1 && info.user_field_size == 0 {
                return false;
            }
            info.field_blob_size = 0;
            info.field_blob_alignment = 1;
            info.user_field_size = 0;
            true
        });
        if changed {
            self.advance_active_revision();
        }
    }

    /// Get the total field blob size for a script type. Returns 0 if no blob is registered.
    pub fn field_blob_size(&self, script_type_id: ScriptTypeId) -> usize {
        self.type_map
            .get(&script_type_id)
            .map_or(0, |info| info.field_blob_size)
    }

    /// Get the user-defined field size only. Returns 0 if no blob is registered.
    pub fn user_field_size(&self, script_type_id: ScriptTypeId) -> usize {
        self.type_map
            .get(&script_type_id)
            .map_or(0, |info| info.user_field_size)
    }

    pub fn field_blob_alignment(&self, script_type_id: ScriptTypeId) -> usize {
        self.type_map
            .get(&script_type_id)
            .map_or(1, |info| info.field_blob_alignment)
    }

    /// Iterate over registered script types in registration order.
    pub fn iter_script_types(&self) -> impl Iterator<Item = &ScriptTypeId> {
        self.script_types.iter()
    }

    pub fn dispatch_revision(&self) -> u64 {
        self.dispatch_revision
    }

    fn bump_dispatch_revision(&mut self) {
        self.dispatch_revision = next_dispatch_revision();
    }

    fn advance_active_revision(&mut self) {
        self.active_revision = self
            .active_revision
            .checked_add(1)
            .expect("script registration revision exhausted");
    }

    /// Return the number of registered script types.
    pub fn len(&self) -> usize {
        self.type_map.len()
    }

    /// Return true if no script types are registered.
    pub fn is_empty(&self) -> bool {
        self.type_map.is_empty()
    }
}

impl acacia_ecs::resource::Resource for ScriptTypeMap {}

impl Default for ScriptTypeMap {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/script_type_map/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/script_rpc_registry.rs"]
mod rpc_registry_tests;
