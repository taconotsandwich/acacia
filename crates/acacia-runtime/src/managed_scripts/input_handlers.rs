use acacia_ecs::World;

pub use acacia_script_cs::hosting::bridge::InputHandlerInfo;

/// Error inspecting managed input action subscriptions in the current play session.
#[derive(Debug, thiserror::Error)]
pub enum ManagedInputHandlersError {
    #[error("input handler inspection requires the CoreCLR play host")]
    RequiresCoreClrHost,
    #[error("{0}")]
    InvalidPlayOwner(#[from] super::ManagedPlayOwnerError),
    #[error("{0}")]
    Inspection(#[from] acacia_script_cs::hosting::bridge::InputHandlerInspectionError),
}

/// Inspect the action subscriptions of this world's owned CoreCLR session.
/// Worlds without managed play return an empty list.
pub fn managed_input_handlers(world: &World) -> Result<Vec<InputHandlerInfo>, ManagedInputHandlersError> {
    let Some(runtime) = world.get_resource::<super::coreclr::ManagedCoreClrRuntimeResource>() else {
        if world.get_resource::<super::play::ManagedPlaySessionOwner>().is_some() {
            return Err(ManagedInputHandlersError::RequiresCoreClrHost);
        }
        return Ok(Vec::new());
    };
    super::play::validate_managed_play_owner(world, "inspect input handlers")
        .map_err(ManagedInputHandlersError::InvalidPlayOwner)?;
    Ok(runtime.host.input_handlers(&runtime.engine_dll)?)
}
