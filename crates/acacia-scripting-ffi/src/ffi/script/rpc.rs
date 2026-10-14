use acacia_scripting_core::{
    error_buffer::set_last_error,
    ffi::access::write_resource_optional,
    script_rpc::{ScriptRpcDirection, ScriptRpcMethod},
    FfiScriptTypeId, ScriptTypeMap, StatusCode,
};

#[no_mangle]
pub extern "C" fn acacia_script_register_network_contract(
    script_type: FfiScriptTypeId,
    network_type: u64,
) -> StatusCode {
    match write_resource_optional::<ScriptTypeMap, _>(|types| {
        types.register_network_contract(
            acacia_scripting_core::ScriptTypeId(script_type.0),
            network_type,
        )
    }) {
        Some(Some(Ok(()))) => StatusCode::Ok,
        Some(Some(Err(error))) => {
            set_last_error(error);
            StatusCode::InvalidArgument
        }
        Some(None) => StatusCode::ScriptNotFound,
        None => StatusCode::InternalError,
    }
}

#[no_mangle]
pub extern "C" fn acacia_script_register_rpc(
    script_type: FfiScriptTypeId,
    method: u64,
    signature: u64,
    direction: u8,
    require_owner: u8,
    predict: u8,
) -> StatusCode {
    let direction = match direction {
        0 => ScriptRpcDirection::Server,
        1 => ScriptRpcDirection::Client,
        _ => {
            set_last_error("invalid RPC direction");
            return StatusCode::InvalidArgument;
        }
    };
    if require_owner > 1 || predict > 1 {
        set_last_error("invalid RPC ownership policy");
        return StatusCode::InvalidArgument;
    }
    match write_resource_optional::<ScriptTypeMap, _>(|types| {
        types.register_rpc(ScriptRpcMethod {
            id: method,
            script_type: script_type.0,
            signature,
            direction,
            require_owner: require_owner != 0,
            predict: predict != 0,
        })
    }) {
        Some(Some(Ok(()))) => StatusCode::Ok,
        Some(Some(Err(error))) => {
            set_last_error(error);
            StatusCode::InvalidArgument
        }
        Some(None) => {
            set_last_error("script registration is missing");
            StatusCode::ScriptNotFound
        }
        None => {
            set_last_error("world is unavailable");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;
    use acacia_scripting_core::{ffi::world_ptr::enter_world_ptr, CallbackMask, ScriptTypeId};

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
            ScriptTypeId(u64::MAX),
            "Game.Actor".into(),
            3,
            CallbackMask::NONE,
        );
        world.insert_resource(types);
        let _guard = enter_world_ptr(&mut world).unwrap();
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
        let methods: Vec<_> = world.resource::<ScriptTypeMap>().rpc_methods().collect();
        assert_eq!(methods.len(), 1);
        assert_eq!(methods[0].id, u64::MAX);
        assert_eq!(methods[0].signature, u64::MAX - 1);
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
                ScriptTypeId(id),
                format!("Game.Actor{id}"),
                3,
                CallbackMask::NONE,
            );
        }
        world.insert_resource(types);
        let _guard = enter_world_ptr(&mut world).unwrap();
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
        assert_eq!(
            world
                .resource::<ScriptTypeMap>()
                .get(ScriptTypeId(1))
                .unwrap()
                .network_type_id,
            u64::MAX
        );
    }
}
