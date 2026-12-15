use super::*;
use crate::script_rpc::{ScriptRpcDirection, ScriptRpcMethod};

fn method(id: u64) -> ScriptRpcMethod {
    ScriptRpcMethod {
        id,
        script_type: 1,
        signature: 9,
        direction: ScriptRpcDirection::Server,
        require_owner: true,
        predict: false,
    }
}

fn register_type(types: &mut ScriptTypeMap) {
    types.register(
        ScriptTypeId::from_raw_unchecked(1),
        "Game.Actor".into(),
        2,
        CallbackMask::NONE,
    );
}

#[test]
fn rpc_metadata_commits_and_unloads_with_the_script_registration_set() {
    let mut types = ScriptTypeMap::new();
    register_type(&mut types);
    types.register_rpc(method(3)).unwrap();
    let revision = types.active_revision();
    types.begin_registration_set();
    register_type(&mut types);
    types.register_rpc(method(4)).unwrap();
    assert_eq!(types.rpc_methods().collect::<Vec<_>>(), [method(3)]);
    types.abort_registration_set();
    assert_eq!(types.active_revision(), revision);
    types.begin_registration_set();
    register_type(&mut types);
    types.register_rpc(method(4)).unwrap();
    types.commit_registration_set();
    assert_eq!(types.rpc_methods().collect::<Vec<_>>(), [method(4)]);
    assert_ne!(types.active_revision(), revision);
    types.begin_registration_set();
    types.commit_registration_set();
    assert_eq!(types.rpc_methods().count(), 0);
}

#[test]
fn malformed_rpc_registrations_leave_the_active_contract_unchanged() {
    let mut types = ScriptTypeMap::new();
    register_type(&mut types);
    types.register_rpc(method(3)).unwrap();
    let revision = types.active_revision();
    for invalid in [
        ScriptRpcMethod { id: 0, ..method(3) },
        ScriptRpcMethod {
            script_type: 2,
            ..method(3)
        },
        ScriptRpcMethod {
            signature: 0,
            ..method(3)
        },
        ScriptRpcMethod {
            signature: 99,
            ..method(3)
        },
        ScriptRpcMethod {
            direction: ScriptRpcDirection::Client,
            ..method(3)
        },
    ] {
        assert!(types.register_rpc(invalid).is_err());
    }
    assert_eq!(types.active_revision(), revision);
    assert_eq!(types.rpc_methods().collect::<Vec<_>>(), [method(3)]);
}

#[test]
fn identical_rpc_registration_does_not_restart_the_contract() {
    let mut types = ScriptTypeMap::new();
    register_type(&mut types);
    types.register_rpc(method(3)).unwrap();
    let revision = types.active_revision();
    types.begin_registration_set();
    register_type(&mut types);
    types.register_rpc(method(3)).unwrap();
    types.commit_registration_set();
    assert_eq!(types.active_revision(), revision);
}

#[test]
fn network_contract_commits_atomically_and_only_changes_active_revision() {
    let mut types = ScriptTypeMap::new();
    register_type(&mut types);
    types
        .register_network_contract(ScriptTypeId::from_raw_unchecked(1), u64::MAX)
        .unwrap();
    let revision = types.active_revision();
    let dispatch = types.dispatch_revision();
    types.begin_registration_set();
    register_type(&mut types);
    types
        .register_network_contract(ScriptTypeId::from_raw_unchecked(1), u64::MAX - 1)
        .unwrap();
    assert_eq!(
        types.get(ScriptTypeId::from_raw_unchecked(1)).unwrap().network_type_id,
        u64::MAX
    );
    types.abort_registration_set();
    assert_eq!(types.active_revision(), revision);
    types.begin_registration_set();
    register_type(&mut types);
    types
        .register_network_contract(ScriptTypeId::from_raw_unchecked(1), u64::MAX)
        .unwrap();
    types.commit_registration_set();
    assert_eq!(types.active_revision(), revision);
    types
        .register_network_contract(ScriptTypeId::from_raw_unchecked(1), u64::MAX - 1)
        .unwrap();
    assert_ne!(types.active_revision(), revision);
    assert_eq!(types.dispatch_revision(), dispatch);
}

#[test]
fn network_contract_rejects_missing_zero_and_duplicate_ids_without_mutation() {
    let mut types = ScriptTypeMap::new();
    register_type(&mut types);
    types.register(
        ScriptTypeId::from_raw_unchecked(2),
        "Game.Other".into(),
        2,
        CallbackMask::NONE,
    );
    types
        .register_network_contract(ScriptTypeId::from_raw_unchecked(1), u64::MAX)
        .unwrap();
    let revision = types.active_revision();
    for (script, contract) in [(1, 0), (2, u64::MAX), (3, u64::MAX - 1)] {
        assert!(
            types
                .register_network_contract(ScriptTypeId::from_raw_unchecked(script), contract)
                .is_err()
        );
    }
    assert_eq!(types.active_revision(), revision);
    assert_eq!(
        types.get(ScriptTypeId::from_raw_unchecked(2)).unwrap().network_type_id,
        2
    );
}
