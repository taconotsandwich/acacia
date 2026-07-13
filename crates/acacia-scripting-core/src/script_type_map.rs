use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_core::ComponentTypeId;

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
    /// The ECS `ComponentTypeId` allocated for this script type's `ScriptSlot`.
    pub component_id: ComponentTypeId,
    /// Optional ECS `ComponentTypeId` for authoritative fixed serialized fields.
    /// `None` if the script type has no fixed fields.
    pub field_blob_component_id: Option<ComponentTypeId>,
    /// Total size in bytes of the field blob (user serialized fields, aligned).
    /// Zero when `field_blob_component_id` is `None`.
    pub field_blob_size: usize,
    /// Size in bytes of the user-defined fields only (before alignment padding).
    pub user_field_size: usize,
    /// Script types that must be present on an entity when this script is attached.
    /// Each entry is the `ScriptTypeId` of a required script type.
    pub required_components: Vec<ScriptTypeId>,
    /// When true, only one instance of this script type may be attached to an entity.
    pub disallow_multiple: bool,
}

/// Maps C# script type identifiers to ECS component type IDs and metadata.
///
/// Replaces the type registry portion of `ScriptHost`. Each script type is
/// assigned a unique `ComponentTypeId` so its `ScriptSlot` can be stored as
/// a real ECS component in archetype columns.
pub struct ScriptTypeMap {
    /// ScriptTypeId -> metadata (including the allocated ComponentTypeId).
    type_map: HashMap<ScriptTypeId, ScriptTypeInfo>,
    /// Flat list of (ComponentTypeId, ScriptTypeId) pairs for dispatch iteration.
    /// Kept in sync with `type_map` insertions.
    script_component_ids: Vec<(ComponentTypeId, ScriptTypeId)>,
    registration_indices: HashMap<ScriptTypeId, u32>,
    /// Fresh registration set being assembled by one managed initial-load or
    /// reload pass. It is invisible to runtime lookups until paired metadata
    /// validates and commits the complete set.
    staged: Option<StagedScriptRegistrations>,
    dispatch_revision: u64,
}

struct StagedScriptRegistrations {
    type_map: HashMap<ScriptTypeId, ScriptTypeInfo>,
    script_component_ids: Vec<(ComponentTypeId, ScriptTypeId)>,
    registration_indices: HashMap<ScriptTypeId, u32>,
}

impl ScriptTypeMap {
    pub fn new() -> Self {
        Self {
            type_map: HashMap::new(),
            script_component_ids: Vec::new(),
            registration_indices: HashMap::new(),
            staged: None,
            dispatch_revision: next_dispatch_revision(),
        }
    }

    /// Begin a fresh transactional managed registration pass.
    pub fn begin_registration_set(&mut self) {
        self.staged = Some(StagedScriptRegistrations {
            type_map: HashMap::new(),
            script_component_ids: Vec::new(),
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
        self.type_map = staged.type_map;
        self.script_component_ids = staged.script_component_ids;
        self.registration_indices = staged.registration_indices;
        self.bump_dispatch_revision();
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

    /// Snapshot the complete canonical set to validate against paired metadata.
    pub fn registration_snapshot(&self) -> Vec<(ScriptTypeId, String, u64)> {
        let source = self
            .staged
            .as_ref()
            .map_or(&self.type_map, |staged| &staged.type_map);
        source
            .iter()
            .map(|(type_id, info)| (*type_id, info.name.clone(), info.layout_fingerprint))
            .collect()
    }

    /// Register a script type, allocating a `ComponentTypeId` for it.
    ///
    /// If the type is already registered, this overwrites name/mask but
    /// keeps the same `ComponentTypeId`.
    pub fn register(
        &mut self,
        script_type_id: ScriptTypeId,
        name: String,
        layout_fingerprint: u64,
        callback_mask: CallbackMask,
        component_id: ComponentTypeId,
    ) {
        debug_assert_ne!(layout_fingerprint, 0);
        if let Some(staged) = self.staged.as_mut() {
            if let Some(existing) = staged.type_map.get_mut(&script_type_id) {
                debug_assert_eq!(
                    existing.component_id, component_id,
                    "re-registering a staged script type must preserve its component id"
                );
                existing.name = name;
                existing.layout_fingerprint = layout_fingerprint;
                existing.callback_mask = callback_mask;
                return;
            }

            let (field_blob_component_id, field_blob_size, user_field_size) = self
                .type_map
                .get(&script_type_id)
                .map_or((None, 0, 0), |existing| {
                    (
                        existing.field_blob_component_id,
                        existing.field_blob_size,
                        existing.user_field_size,
                    )
                });
            let registration_index = staged.script_component_ids.len() as u32;
            staged.type_map.insert(
                script_type_id,
                ScriptTypeInfo {
                    name,
                    layout_fingerprint,
                    callback_mask,
                    execution_order: 0,
                    component_id,
                    field_blob_component_id,
                    field_blob_size,
                    user_field_size,
                    required_components: Vec::new(),
                    disallow_multiple: false,
                },
            );
            staged
                .script_component_ids
                .push((component_id, script_type_id));
            staged
                .registration_indices
                .insert(script_type_id, registration_index);
        } else if let Some(existing) = self.type_map.get_mut(&script_type_id) {
            debug_assert_eq!(
                existing.component_id, component_id,
                "re-registering a script type must preserve its component id"
            );
            existing.name = name;
            existing.layout_fingerprint = layout_fingerprint;
            existing.callback_mask = callback_mask;
            self.bump_dispatch_revision();
        } else {
            let registration_index = self.script_component_ids.len() as u32;
            self.type_map.insert(
                script_type_id,
                ScriptTypeInfo {
                    name,
                    layout_fingerprint,
                    callback_mask,
                    execution_order: 0,
                    component_id,
                    field_blob_component_id: None,
                    field_blob_size: 0,
                    user_field_size: 0,
                    required_components: Vec::new(),
                    disallow_multiple: false,
                },
            );
            self.script_component_ids
                .push((component_id, script_type_id));
            self.registration_indices
                .insert(script_type_id, registration_index);
            self.bump_dispatch_revision();
        }
    }

    /// Look up the `ComponentTypeId` for a script type.
    pub fn component_id(&self, script_type_id: ScriptTypeId) -> Option<ComponentTypeId> {
        self.type_map
            .get(&script_type_id)
            .map(|info| info.component_id)
    }

    /// Return the committed deterministic dispatch position for a script type.
    pub fn dispatch_registration_index(
        &self,
        script_type_id: ScriptTypeId,
        component_id: ComponentTypeId,
    ) -> Option<u32> {
        let info = self.type_map.get(&script_type_id)?;
        if info.component_id != component_id {
            return None;
        }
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
        self.type_map
            .get(&script_type_id)
            .map(|info| info.layout_fingerprint)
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
        if let Some(info) = self.type_map.get_mut(&script_type_id) {
            if info.execution_order != order {
                info.execution_order = order;
                self.bump_dispatch_revision();
            }
        }
    }

    /// Get the execution order for a registered script type.
    pub fn execution_order(&self, script_type_id: ScriptTypeId) -> i32 {
        self.type_map
            .get(&script_type_id)
            .map_or(0, |i| i.execution_order)
    }

    /// Set the required components for a registered script type.
    pub fn set_required_components(
        &mut self,
        script_type_id: ScriptTypeId,
        components: Vec<ScriptTypeId>,
    ) {
        if let Some(staged) = self.staged.as_mut() {
            if let Some(info) = staged.type_map.get_mut(&script_type_id) {
                info.required_components = components;
            }
            return;
        }
        if let Some(info) = self.type_map.get_mut(&script_type_id) {
            info.required_components = components;
        }
    }

    /// Get the required components for a registered script type.
    pub fn required_components(&self, script_type_id: ScriptTypeId) -> &[ScriptTypeId] {
        self.type_map
            .get(&script_type_id)
            .map_or(&[], |i| &i.required_components)
    }

    /// Set whether a script type disallows multiple instances on the same entity.
    pub fn set_disallow_multiple(&mut self, script_type_id: ScriptTypeId, disallow: bool) {
        if let Some(staged) = self.staged.as_mut() {
            if let Some(info) = staged.type_map.get_mut(&script_type_id) {
                info.disallow_multiple = disallow;
            }
            return;
        }
        if let Some(info) = self.type_map.get_mut(&script_type_id) {
            info.disallow_multiple = disallow;
        }
    }

    /// Get whether a script type disallows multiple instances on the same entity.
    pub fn disallow_multiple(&self, script_type_id: ScriptTypeId) -> bool {
        self.type_map
            .get(&script_type_id)
            .is_some_and(|i| i.disallow_multiple)
    }

    /// Register a field blob `ComponentTypeId` for a script type's fields.
    ///
    /// `blob_size` is the total (aligned) blob size holding the user serialized
    /// fields. `user_field_size` is the user-defined field size before padding.
    pub fn register_field_blob(
        &mut self,
        script_type_id: ScriptTypeId,
        blob_component_id: ComponentTypeId,
        blob_size: usize,
        user_field_size: usize,
    ) {
        if let Some(staged) = self.staged.as_mut() {
            if let Some(info) = staged.type_map.get_mut(&script_type_id) {
                info.field_blob_component_id = Some(blob_component_id);
                info.field_blob_size = blob_size;
                info.user_field_size = user_field_size;
            }
            return;
        }
        if let Some(info) = self.type_map.get_mut(&script_type_id) {
            info.field_blob_component_id = Some(blob_component_id);
            info.field_blob_size = blob_size;
            info.user_field_size = user_field_size;
        }
    }

    /// Clear staged/active fixed-field storage metadata for a fieldless type.
    pub fn clear_field_blob(&mut self, script_type_id: ScriptTypeId) {
        if let Some(staged) = self.staged.as_mut() {
            if let Some(info) = staged.type_map.get_mut(&script_type_id) {
                info.field_blob_component_id = None;
                info.field_blob_size = 0;
                info.user_field_size = 0;
            }
            return;
        }
        if let Some(info) = self.type_map.get_mut(&script_type_id) {
            info.field_blob_component_id = None;
            info.field_blob_size = 0;
            info.user_field_size = 0;
        }
    }

    /// Get the fixed-field blob `ComponentTypeId` for a script type, if present.
    pub fn field_blob_component_id(&self, script_type_id: ScriptTypeId) -> Option<ComponentTypeId> {
        self.type_map
            .get(&script_type_id)
            .and_then(|info| info.field_blob_component_id)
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

    /// Iterate over all registered script type (ComponentTypeId, ScriptTypeId) pairs.
    /// Used by the dispatch system to find all script columns across archetypes.
    pub fn iter_script_components(&self) -> impl Iterator<Item = &(ComponentTypeId, ScriptTypeId)> {
        self.script_component_ids.iter()
    }

    pub fn dispatch_revision(&self) -> u64 {
        self.dispatch_revision
    }

    fn bump_dispatch_revision(&mut self) {
        self.dispatch_revision = next_dispatch_revision();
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
mod tests {
    use super::*;

    const LAYOUT_FINGERPRINT: u64 = 0x9a6d_4467_667b_832d;

    fn make_id(n: u64) -> ScriptTypeId {
        ScriptTypeId(n)
    }

    #[test]
    fn register_and_lookup() {
        let mut map = ScriptTypeMap::new();
        let comp_id = ComponentTypeId(100);
        map.register(
            make_id(1),
            "Player".to_owned(),
            LAYOUT_FINGERPRINT,
            CallbackMask::ALL,
            comp_id,
        );

        assert!(map.is_registered(make_id(1)));
        assert!(!map.is_registered(make_id(2)));
        assert_eq!(map.component_id(make_id(1)), Some(comp_id));
        assert_eq!(map.type_name(make_id(1)), Some("Player"));
        assert_eq!(map.callback_mask(make_id(1)), Some(CallbackMask::ALL));
    }

    #[test]
    fn register_overwrites_dispatch_metadata_and_preserves_native_metadata() {
        let mut map = ScriptTypeMap::new();
        let comp_id = ComponentTypeId(100);
        let blob_id = ComponentTypeId(200);
        map.register(
            make_id(1),
            "Old".to_owned(),
            LAYOUT_FINGERPRINT,
            CallbackMask::ALL,
            comp_id,
        );
        map.set_execution_order(make_id(1), 17);
        map.set_required_components(make_id(1), vec![make_id(2)]);
        map.set_disallow_multiple(make_id(1), true);
        map.register_field_blob(make_id(1), blob_id, 24, 20);
        map.register(
            make_id(1),
            "New".to_owned(),
            LAYOUT_FINGERPRINT,
            CallbackMask::NONE,
            comp_id,
        );

        assert_eq!(map.type_name(make_id(1)), Some("New"));
        assert_eq!(map.callback_mask(make_id(1)), Some(CallbackMask::NONE));
        assert_eq!(map.component_id(make_id(1)), Some(comp_id));
        assert_eq!(map.execution_order(make_id(1)), 17);
        assert_eq!(map.required_components(make_id(1)), &[make_id(2)]);
        assert!(map.disallow_multiple(make_id(1)));
        assert_eq!(map.field_blob_component_id(make_id(1)), Some(blob_id));
        assert_eq!(map.field_blob_size(make_id(1)), 24);
        assert_eq!(map.user_field_size(make_id(1)), 20);
        assert_eq!(map.script_component_ids.len(), 1);
    }

    #[test]
    fn unregistered_returns_none() {
        let map = ScriptTypeMap::new();
        assert_eq!(map.component_id(make_id(99)), None);
        assert_eq!(map.type_name(make_id(99)), None);
        assert_eq!(map.callback_mask(make_id(99)), None);
        assert_eq!(map.get(make_id(99)), None);
    }

    #[test]
    fn execution_order_defaults_to_zero() {
        let mut map = ScriptTypeMap::new();
        map.register(
            make_id(1),
            "Test".to_owned(),
            LAYOUT_FINGERPRINT,
            CallbackMask::ALL,
            ComponentTypeId(1),
        );
        assert_eq!(map.execution_order(make_id(1)), 0);
    }

    #[test]
    fn set_execution_order_stores_value() {
        let mut map = ScriptTypeMap::new();
        map.register(
            make_id(1),
            "Test".to_owned(),
            LAYOUT_FINGERPRINT,
            CallbackMask::ALL,
            ComponentTypeId(1),
        );
        map.set_execution_order(make_id(1), -50);
        assert_eq!(map.execution_order(make_id(1)), -50);
    }

    #[test]
    fn set_execution_order_ignores_unregistered() {
        let mut map = ScriptTypeMap::new();
        map.set_execution_order(make_id(99), 42);
        assert_eq!(map.execution_order(make_id(99)), 0);
    }

    #[test]
    fn iter_script_components() {
        let mut map = ScriptTypeMap::new();
        map.register(
            make_id(1),
            "A".to_owned(),
            LAYOUT_FINGERPRINT,
            CallbackMask::ALL,
            ComponentTypeId(10),
        );
        map.register(
            make_id(2),
            "B".to_owned(),
            LAYOUT_FINGERPRINT,
            CallbackMask::ALL,
            ComponentTypeId(20),
        );

        let pairs: Vec<_> = map.iter_script_components().collect();
        assert_eq!(pairs.len(), 2);
        assert!(pairs.contains(&&(ComponentTypeId(10), make_id(1))));
        assert!(pairs.contains(&&(ComponentTypeId(20), make_id(2))));
    }

    #[test]
    fn dispatch_registration_index_tracks_many_types_and_staged_commit_order() {
        const TYPE_COUNT: usize = 4_096;

        let mut map = ScriptTypeMap::new();
        for index in 0..TYPE_COUNT {
            let script_type = make_id(index as u64 + 1);
            let component = ComponentTypeId(10_000 + index);
            map.register(
                script_type,
                format!("Script{index}"),
                LAYOUT_FINGERPRINT,
                CallbackMask::ALL,
                component,
            );
        }
        for index in 0..TYPE_COUNT {
            assert_eq!(
                map.dispatch_registration_index(
                    make_id(index as u64 + 1),
                    ComponentTypeId(10_000 + index),
                ),
                Some(index as u32)
            );
        }
        assert_eq!(
            map.dispatch_registration_index(make_id(1), ComponentTypeId(99)),
            None
        );

        map.begin_registration_set();
        for index in (0..TYPE_COUNT).rev() {
            let script_type = make_id(index as u64 + 1);
            let component = ComponentTypeId(10_000 + index);
            map.register(
                script_type,
                format!("ReloadedScript{index}"),
                LAYOUT_FINGERPRINT,
                CallbackMask::ALL,
                component,
            );
        }
        assert_eq!(
            map.dispatch_registration_index(make_id(1), ComponentTypeId(10_000)),
            Some(0)
        );

        map.commit_registration_set();
        for index in 0..TYPE_COUNT {
            assert_eq!(
                map.dispatch_registration_index(
                    make_id(index as u64 + 1),
                    ComponentTypeId(10_000 + index),
                ),
                Some((TYPE_COUNT - index - 1) as u32)
            );
        }
    }

    #[test]
    fn field_blob_none_by_default() {
        let mut map = ScriptTypeMap::new();
        map.register(
            make_id(1),
            "Test".to_owned(),
            LAYOUT_FINGERPRINT,
            CallbackMask::ALL,
            ComponentTypeId(1),
        );
        assert_eq!(map.field_blob_component_id(make_id(1)), None);
        assert_eq!(map.field_blob_size(make_id(1)), 0);
    }

    #[test]
    fn register_field_blob_stores_values() {
        let mut map = ScriptTypeMap::new();
        map.register(
            make_id(1),
            "Test".to_owned(),
            LAYOUT_FINGERPRINT,
            CallbackMask::ALL,
            ComponentTypeId(1),
        );
        map.register_field_blob(make_id(1), ComponentTypeId(200), 20, 16);

        assert_eq!(
            map.field_blob_component_id(make_id(1)),
            Some(ComponentTypeId(200))
        );
        assert_eq!(map.field_blob_size(make_id(1)), 20);
        assert_eq!(map.user_field_size(make_id(1)), 16);
    }

    #[test]
    fn register_field_blob_ignores_unregistered() {
        let mut map = ScriptTypeMap::new();
        map.register_field_blob(make_id(99), ComponentTypeId(200), 20, 16);
        assert_eq!(map.field_blob_component_id(make_id(99)), None);
        assert_eq!(map.field_blob_size(make_id(99)), 0);
    }

    #[test]
    fn field_blob_preserved_across_register_overwrite() {
        let mut map = ScriptTypeMap::new();
        let comp_id = ComponentTypeId(1);
        map.register(
            make_id(1),
            "Old".to_owned(),
            LAYOUT_FINGERPRINT,
            CallbackMask::ALL,
            comp_id,
        );
        map.register_field_blob(make_id(1), ComponentTypeId(200), 20, 16);

        map.register(
            make_id(1),
            "New".to_owned(),
            LAYOUT_FINGERPRINT,
            CallbackMask::NONE,
            comp_id,
        );
        assert_eq!(
            map.field_blob_component_id(make_id(1)),
            Some(ComponentTypeId(200))
        );
        assert_eq!(map.field_blob_size(make_id(1)), 20);
        assert_eq!(map.user_field_size(make_id(1)), 16);
    }

    #[test]
    fn required_components_empty_by_default() {
        let mut map = ScriptTypeMap::new();
        map.register(
            make_id(1),
            "Test".to_owned(),
            LAYOUT_FINGERPRINT,
            CallbackMask::ALL,
            ComponentTypeId(1),
        );
        assert!(map.required_components(make_id(1)).is_empty());
    }

    #[test]
    fn set_required_components_stores_values() {
        let mut map = ScriptTypeMap::new();
        map.register(
            make_id(1),
            "Test".to_owned(),
            LAYOUT_FINGERPRINT,
            CallbackMask::ALL,
            ComponentTypeId(1),
        );
        map.set_required_components(make_id(1), vec![make_id(10), make_id(20)]);
        assert_eq!(
            map.required_components(make_id(1)),
            &[make_id(10), make_id(20)]
        );
    }

    #[test]
    fn set_required_components_ignores_unregistered() {
        let mut map = ScriptTypeMap::new();
        map.set_required_components(make_id(99), vec![make_id(10)]);
        assert!(map.required_components(make_id(99)).is_empty());
    }

    #[test]
    fn disallow_multiple_false_by_default() {
        let mut map = ScriptTypeMap::new();
        map.register(
            make_id(1),
            "Test".to_owned(),
            LAYOUT_FINGERPRINT,
            CallbackMask::ALL,
            ComponentTypeId(1),
        );
        assert!(!map.disallow_multiple(make_id(1)));
    }

    #[test]
    fn set_disallow_multiple_stores_value() {
        let mut map = ScriptTypeMap::new();
        map.register(
            make_id(1),
            "Test".to_owned(),
            LAYOUT_FINGERPRINT,
            CallbackMask::ALL,
            ComponentTypeId(1),
        );
        map.set_disallow_multiple(make_id(1), true);
        assert!(map.disallow_multiple(make_id(1)));
    }

    #[test]
    fn set_disallow_multiple_ignores_unregistered() {
        let mut map = ScriptTypeMap::new();
        map.set_disallow_multiple(make_id(99), true);
        assert!(!map.disallow_multiple(make_id(99)));
    }

    #[test]
    fn disallow_multiple_unregistered_returns_false() {
        let map = ScriptTypeMap::new();
        assert!(!map.disallow_multiple(make_id(99)));
    }

    #[test]
    fn len_and_is_empty() {
        let mut map = ScriptTypeMap::new();
        assert!(map.is_empty());
        assert_eq!(map.len(), 0);

        map.register(
            make_id(1),
            "A".to_owned(),
            LAYOUT_FINGERPRINT,
            CallbackMask::ALL,
            ComponentTypeId(1),
        );
        assert!(!map.is_empty());
        assert_eq!(map.len(), 1);
    }
}
