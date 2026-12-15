use super::*;
use acacia_ecs::World;
use acacia_scripting_core::{CallbackMask, ScriptTypeId, ffi::world_ptr::enter_world};

#[test]
fn rpc_registration_rejects_invalid_flags_without_entering_the_world() {
    assert_eq!(
        acacia_script_register_rpc(FfiScriptTypeId(1), 2, 3, 2, 0, 0),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_script_register_rpc(FfiScriptTypeId(1), 2, 3, 0, 2, 0),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_script_register_rpc(FfiScriptTypeId(1), 2, 3, 0, 1, 2),
        StatusCode::InvalidArgument
    );
}

#[test]
fn rpc_registration_preserves_full_width_metadata_and_rejects_conflicts() {
    let mut world = World::new();
    let mut types = ScriptTypeMap::new();
    types.register(
        ScriptTypeId::from_raw_unchecked(u64::MAX),
        "Game.Actor".into(),
        3,
        CallbackMask::NONE,
    );
    world.insert_resource(types);
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_script_register_rpc(FfiScriptTypeId(u64::MAX), u64::MAX, u64::MAX - 1, 0, 1, 0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_script_register_rpc(FfiScriptTypeId(u64::MAX), u64::MAX, 5, 0, 1, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_script_register_rpc(FfiScriptTypeId(1), 1, 2, 0, 1, 0),
            StatusCode::InvalidArgument
        );
        let methods: Vec<_> = scope.with_mut(|world| world.resource::<ScriptTypeMap>().rpc_methods().collect());
        assert_eq!(methods.len(), 1);
        assert_eq!(methods[0].id, u64::MAX);
        assert_eq!(methods[0].signature, u64::MAX - 1);
    })
    .expect("no world is bound");
}

#[test]
fn rpc_registration_requires_an_active_world() {
    assert_eq!(
        acacia_script_register_rpc(FfiScriptTypeId(1), 2, 3, 0, 1, 0),
        StatusCode::InternalError
    );
}
#[test]
fn network_contract_registration_preserves_full_width_ids_and_rejects_duplicates() {
    let mut world = World::new();
    let mut types = ScriptTypeMap::new();
    for id in [1, 2] {
        types.register(
            ScriptTypeId::from_raw_unchecked(id),
            format!("Game.Actor{id}"),
            3,
            CallbackMask::NONE,
        );
    }
    world.insert_resource(types);
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_script_register_network_contract(FfiScriptTypeId(1), u64::MAX),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_script_register_network_contract(FfiScriptTypeId(2), u64::MAX),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_script_register_network_contract(FfiScriptTypeId(2), 0),
            StatusCode::InvalidArgument
        );
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .resource::<ScriptTypeMap>()
                    .get(ScriptTypeId::from_raw_unchecked(1))
                    .unwrap()
                    .network_type_id,
                u64::MAX
            );
        });
    })
    .expect("no world is bound");
}
