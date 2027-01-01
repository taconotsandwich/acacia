use super::*;

fn script_key(type_id: u64) -> LogicalAccessKey {
    LogicalAccessKey::new(MANAGED_SCRIPT_STATE_DOMAIN, type_id)
}

#[test]
fn registration_set_commits_atomically() {
    let mut registry = ManagedLifecycleRegistry::new();
    registry
        .register(
            ScriptTypeId::from_raw_unchecked(1),
            CallbackMask::CB_UPDATE,
            ManagedLifecycleDescriptor::declared(Vec::new(), vec![script_key(1)]).unwrap(),
        )
        .unwrap();
    let original_revision = registry.revision();

    registry.begin_registration_set();
    registry
        .register(
            ScriptTypeId::from_raw_unchecked(2),
            CallbackMask::CB_START,
            ManagedLifecycleDescriptor::world_exclusive(),
        )
        .unwrap();

    assert!(
        registry
            .descriptor(ScriptTypeId::from_raw_unchecked(1), CallbackMask::CB_UPDATE)
            .is_some()
    );
    assert!(
        registry
            .descriptor(ScriptTypeId::from_raw_unchecked(2), CallbackMask::CB_START)
            .is_none()
    );
    assert_eq!(registry.revision(), original_revision);

    registry.commit_registration_set();
    assert!(
        registry
            .descriptor(ScriptTypeId::from_raw_unchecked(1), CallbackMask::CB_UPDATE)
            .is_none()
    );
    assert!(
        registry
            .descriptor(ScriptTypeId::from_raw_unchecked(2), CallbackMask::CB_START)
            .is_some()
    );
    assert_ne!(registry.revision(), original_revision);
}

#[test]
fn aborted_registration_preserves_active_descriptors() {
    let mut registry = ManagedLifecycleRegistry::new();
    registry
        .register(
            ScriptTypeId::from_raw_unchecked(1),
            CallbackMask::CB_UPDATE,
            ManagedLifecycleDescriptor::world_exclusive(),
        )
        .unwrap();
    let original_revision = registry.revision();

    registry.begin_registration_set();
    registry
        .register(
            ScriptTypeId::from_raw_unchecked(2),
            CallbackMask::CB_UPDATE,
            ManagedLifecycleDescriptor::world_exclusive(),
        )
        .unwrap();
    registry.abort_registration_set();

    assert!(
        registry
            .descriptor(ScriptTypeId::from_raw_unchecked(1), CallbackMask::CB_UPDATE)
            .is_some()
    );
    assert!(
        registry
            .descriptor(ScriptTypeId::from_raw_unchecked(2), CallbackMask::CB_UPDATE)
            .is_none()
    );
    assert_eq!(registry.revision(), original_revision);
}

#[test]
fn clearing_drops_active_and_staged_descriptors_and_changes_the_revision() {
    let mut registry = ManagedLifecycleRegistry::new();
    registry
        .register(
            ScriptTypeId::from_raw_unchecked(1),
            CallbackMask::CB_UPDATE,
            ManagedLifecycleDescriptor::world_exclusive(),
        )
        .unwrap();
    registry.begin_registration_set();
    registry
        .register(
            ScriptTypeId::from_raw_unchecked(2),
            CallbackMask::CB_START,
            ManagedLifecycleDescriptor::world_exclusive(),
        )
        .unwrap();
    let before = registry.revision();

    registry.clear();

    assert!(
        registry
            .descriptor(ScriptTypeId::from_raw_unchecked(1), CallbackMask::CB_UPDATE)
            .is_none()
    );
    assert!(!registry.registration_set_active());
    assert_ne!(registry.revision(), before);
    registry.commit_registration_set();
    assert!(
        registry
            .descriptor(ScriptTypeId::from_raw_unchecked(2), CallbackMask::CB_START)
            .is_none()
    );
}

#[test]
fn missing_descriptor_is_world_exclusive() {
    let registry = ManagedLifecycleRegistry::new();
    let descriptor = registry.descriptor_or_fallback(ScriptTypeId::from_raw_unchecked(99), CallbackMask::CB_FIXED);
    assert_eq!(descriptor.access_mode(), ManagedLifecycleAccessMode::WorldExclusive);
    assert!(descriptor.reads().is_empty());
    assert!(descriptor.writes().is_empty());
}

#[test]
fn declared_access_rejects_duplicate_and_conflicting_keys() {
    let key = script_key(3);
    assert_eq!(
        ManagedLifecycleDescriptor::declared(vec![key, key], Vec::new()),
        Err(ManagedLifecycleRegistryError::DuplicateAccessKey)
    );
    assert_eq!(
        ManagedLifecycleDescriptor::declared(vec![key], vec![key]),
        Err(ManagedLifecycleRegistryError::ConflictingAccessKey)
    );
}

#[test]
fn registration_rejects_non_lifecycle_bits() {
    let mut registry = ManagedLifecycleRegistry::new();
    assert_eq!(
        registry.register(
            ScriptTypeId::from_raw_unchecked(1),
            0,
            ManagedLifecycleDescriptor::world_exclusive(),
        ),
        Err(ManagedLifecycleRegistryError::InvalidCallbackBit(0))
    );
    assert_eq!(
        registry.register(
            ScriptTypeId::from_raw_unchecked(1),
            CallbackMask::CB_START | CallbackMask::CB_UPDATE,
            ManagedLifecycleDescriptor::world_exclusive(),
        ),
        Err(ManagedLifecycleRegistryError::InvalidCallbackBit(
            CallbackMask::CB_START | CallbackMask::CB_UPDATE
        ))
    );
    assert_eq!(
        registry.register(
            ScriptTypeId::from_raw_unchecked(1),
            1 << 31,
            ManagedLifecycleDescriptor::world_exclusive(),
        ),
        Err(ManagedLifecycleRegistryError::InvalidCallbackBit(1 << 31))
    );
}
