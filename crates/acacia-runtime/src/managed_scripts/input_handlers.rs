use acacia_ecs::World;

pub use acacia_script_cs::hosting::bridge::InputHandlerInfo;

/// Inspect the action subscriptions of this world's owned CoreCLR session.
/// Worlds without managed play return an empty list.
pub fn managed_input_handlers(world: &World) -> Result<Vec<InputHandlerInfo>, String> {
    let Some(runtime) = world.get_resource::<super::coreclr::ManagedCoreClrRuntimeResource>() else {
        if world.get_resource::<super::play::ManagedPlaySessionOwner>().is_some() {
            return Err("input handler inspection requires the CoreCLR play host".into());
        }
        return Ok(Vec::new());
    };
    super::play::validate_managed_play_owner(world, "inspect input handlers")?;
    runtime
        .host
        .input_handlers(&runtime.engine_dll)
        .map_err(|error| error.to_string())
}
