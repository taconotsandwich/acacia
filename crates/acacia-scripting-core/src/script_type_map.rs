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
    /// When true, only one instance of this script type may be attached to an entity.
    pub disallow_multiple: bool,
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
        self.type_map = staged.type_map;
        self.script_types = staged.script_types;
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

            let (field_blob_size, field_blob_alignment, user_field_size) = self
                .type_map
                .get(&script_type_id)
                .map_or((0, 1, 0), |existing| {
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
                    disallow_multiple: false,
                },
            );
            staged.script_types.push(script_type_id);
            staged
                .registration_indices
                .insert(script_type_id, registration_index);
        } else if let Some(existing) = self.type_map.get_mut(&script_type_id) {
            existing.name = name;
            existing.layout_fingerprint = layout_fingerprint;
            existing.callback_mask = callback_mask;
            self.bump_dispatch_revision();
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
                    disallow_multiple: false,
                },
            );
            self.script_types.push(script_type_id);
            self.registration_indices
                .insert(script_type_id, registration_index);
            self.bump_dispatch_revision();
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
        if let Some(info) = self.type_map.get_mut(&script_type_id) {
            info.field_blob_size = blob_size;
            info.field_blob_alignment = blob_alignment;
            info.user_field_size = user_field_size;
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
        if let Some(info) = self.type_map.get_mut(&script_type_id) {
            info.field_blob_size = 0;
            info.field_blob_alignment = 1;
            info.user_field_size = 0;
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

    fn register(map: &mut ScriptTypeMap, id: u64, name: &str) {
        map.register(
            make_id(id),
            name.to_owned(),
            LAYOUT_FINGERPRINT,
            CallbackMask::ALL,
        );
    }

    #[test]
    fn register_and_lookup() {
        let mut map = ScriptTypeMap::new();
        register(&mut map, 1, "Player");

        assert!(map.is_registered(make_id(1)));
        assert!(!map.is_registered(make_id(2)));
        assert_eq!(map.type_name(make_id(1)), Some("Player"));
        assert_eq!(map.callback_mask(make_id(1)), Some(CallbackMask::ALL));
        assert_eq!(map.layout_fingerprint(make_id(1)), Some(LAYOUT_FINGERPRINT));
        assert_eq!(
            map.iter_script_types().copied().collect::<Vec<_>>(),
            vec![make_id(1)]
        );
    }

    #[test]
    fn register_overwrites_dispatch_metadata_and_preserves_storage_metadata() {
        let mut map = ScriptTypeMap::new();
        register(&mut map, 1, "Old");
        map.set_execution_order(make_id(1), 17);
        map.set_required_components(make_id(1), vec![make_id(2)]);
        map.set_disallow_multiple(make_id(1), true);
        map.register_field_blob(make_id(1), 24, 16, 20);
        map.register(
            make_id(1),
            "New".to_owned(),
            LAYOUT_FINGERPRINT,
            CallbackMask::NONE,
        );

        assert_eq!(map.type_name(make_id(1)), Some("New"));
        assert_eq!(map.callback_mask(make_id(1)), Some(CallbackMask::NONE));
        assert_eq!(map.execution_order(make_id(1)), 17);
        assert_eq!(map.required_components(make_id(1)), &[make_id(2)]);
        assert!(map.disallow_multiple(make_id(1)));
        assert_eq!(map.field_blob_size(make_id(1)), 24);
        assert_eq!(map.field_blob_alignment(make_id(1)), 16);
        assert_eq!(map.user_field_size(make_id(1)), 20);
        assert_eq!(map.iter_script_types().count(), 1);
    }

    #[test]
    fn unregistered_returns_defaults() {
        let map = ScriptTypeMap::new();
        assert_eq!(map.type_name(make_id(99)), None);
        assert_eq!(map.callback_mask(make_id(99)), None);
        assert_eq!(map.get(make_id(99)), None);
        assert_eq!(map.execution_order(make_id(99)), 0);
        assert_eq!(map.field_blob_size(make_id(99)), 0);
        assert_eq!(map.field_blob_alignment(make_id(99)), 1);
        assert_eq!(map.user_field_size(make_id(99)), 0);
        assert!(map.required_components(make_id(99)).is_empty());
        assert!(!map.disallow_multiple(make_id(99)));
    }

    #[test]
    fn runtime_metadata_mutators_store_values() {
        let mut map = ScriptTypeMap::new();
        register(&mut map, 1, "Test");
        map.set_execution_order(make_id(1), -50);
        map.set_required_components(make_id(1), vec![make_id(10), make_id(20)]);
        map.set_disallow_multiple(make_id(1), true);

        assert_eq!(map.execution_order(make_id(1)), -50);
        assert_eq!(
            map.required_components(make_id(1)),
            &[make_id(10), make_id(20)]
        );
        assert!(map.disallow_multiple(make_id(1)));
    }

    #[test]
    fn mutators_ignore_unregistered_types() {
        let mut map = ScriptTypeMap::new();
        map.set_execution_order(make_id(99), 42);
        map.set_required_components(make_id(99), vec![make_id(10)]);
        map.set_disallow_multiple(make_id(99), true);
        map.register_field_blob(make_id(99), 20, 16, 12);

        assert_eq!(map.execution_order(make_id(99)), 0);
        assert!(map.required_components(make_id(99)).is_empty());
        assert!(!map.disallow_multiple(make_id(99)));
        assert_eq!(map.field_blob_size(make_id(99)), 0);
    }

    #[test]
    fn dispatch_registration_index_tracks_many_types_and_staged_commit_order() {
        const TYPE_COUNT: usize = 4_096;

        let mut map = ScriptTypeMap::new();
        for index in 0..TYPE_COUNT {
            register(&mut map, index as u64 + 1, &format!("Script{index}"));
        }
        for index in 0..TYPE_COUNT {
            assert_eq!(
                map.dispatch_registration_index(make_id(index as u64 + 1)),
                Some(index as u32)
            );
        }

        map.begin_registration_set();
        for index in (0..TYPE_COUNT).rev() {
            register(
                &mut map,
                index as u64 + 1,
                &format!("ReloadedScript{index}"),
            );
        }
        assert_eq!(map.dispatch_registration_index(make_id(1)), Some(0));

        map.commit_registration_set();
        for index in 0..TYPE_COUNT {
            assert_eq!(
                map.dispatch_registration_index(make_id(index as u64 + 1)),
                Some((TYPE_COUNT - index - 1) as u32)
            );
        }
    }

    #[test]
    fn field_blob_metadata_registers_and_clears() {
        let mut map = ScriptTypeMap::new();
        register(&mut map, 1, "Test");
        assert_eq!(map.field_blob_size(make_id(1)), 0);
        assert_eq!(map.field_blob_alignment(make_id(1)), 1);

        map.register_field_blob(make_id(1), 20, 16, 12);
        assert_eq!(map.field_blob_size(make_id(1)), 20);
        assert_eq!(map.field_blob_alignment(make_id(1)), 16);
        assert_eq!(map.user_field_size(make_id(1)), 12);

        map.clear_field_blob(make_id(1));
        assert_eq!(map.field_blob_size(make_id(1)), 0);
        assert_eq!(map.field_blob_alignment(make_id(1)), 1);
        assert_eq!(map.user_field_size(make_id(1)), 0);
    }

    #[test]
    fn staged_registration_is_atomic_and_abortable() {
        let mut map = ScriptTypeMap::new();
        register(&mut map, 1, "Active");
        let initial_revision = map.dispatch_revision();

        map.begin_registration_set();
        register(&mut map, 2, "Staged");
        assert!(map.registration_set_active());
        assert!(map.is_registered(make_id(1)));
        assert!(!map.is_registered(make_id(2)));
        assert!(map.is_registration_registered(make_id(2)));
        map.abort_registration_set();
        assert!(!map.registration_set_active());
        assert_eq!(map.dispatch_revision(), initial_revision);

        map.begin_registration_set();
        register(&mut map, 2, "Committed");
        map.set_execution_order(make_id(2), 7);
        map.set_required_components(make_id(2), vec![make_id(3)]);
        map.set_disallow_multiple(make_id(2), true);
        map.register_field_blob(make_id(2), 32, 8, 28);
        assert_eq!(
            map.registration_info(make_id(2)).unwrap().execution_order,
            7
        );
        map.commit_registration_set();

        assert!(!map.is_registered(make_id(1)));
        assert!(map.is_registered(make_id(2)));
        assert_eq!(map.execution_order(make_id(2)), 7);
        assert_eq!(map.required_components(make_id(2)), &[make_id(3)]);
        assert!(map.disallow_multiple(make_id(2)));
        assert_eq!(map.field_blob_size(make_id(2)), 32);
        assert_ne!(map.dispatch_revision(), initial_revision);
    }

    #[test]
    fn len_and_is_empty() {
        let mut map = ScriptTypeMap::new();
        assert!(map.is_empty());

        register(&mut map, 1, "A");
        assert!(!map.is_empty());
        assert_eq!(map.len(), 1);
    }
}
