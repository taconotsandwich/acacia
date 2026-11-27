use acacia_app::App;
use acacia_ecs::{Phase, Resource, World};
use acacia_http::HttpServer;

use crate::HttpPumpCallback;

pub(crate) struct ManagedHttpPump(pub(crate) Option<HttpPumpCallback>);

impl Resource for ManagedHttpPump {}

pub(crate) fn install(app: &mut App) {
    app.add_exclusive_system_to_set(Phase::EarlyUpdate, "http_managed_pump", pump_managed_http);
}

fn pump_managed_http(world: &mut World) {
    if world.get_resource::<HttpServer>().is_none() {
        return;
    }
    let callback = world
        .get_resource::<ManagedHttpPump>()
        .and_then(|pump| pump.0);
    let Some(callback) = callback else {
        return;
    };
    let Some(scope) = world
        .get_resource::<acacia_scripting_core::ScriptDispatchScope>()
        .map(|scope| *scope)
    else {
        tracing::error!("HTTP managed pump requires ScriptDispatchScope");
        return;
    };
    let mut callback_status = None;
    let scope_result = {
        let mut pump = |world: &mut World| {
            let status = acacia_scripting_core::ffi::world_ptr::cross_world(world, || callback());
            callback_status = Some(status);
            if status != 0 {
                acacia_scripting_core::script_fatal::report(
                    acacia_scripting_core::script_fatal::EngineAccessFatal {
                        violation:
                            acacia_scripting_core::script_fatal::EngineAccessViolation::Unknown,
                        entity_bits: 0,
                        script_type_id: 0,
                        message: format!("HTTP managed pump returned fatal status {status}"),
                    },
                );
            }
        };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scope.run(world, &mut pump)))
    };
    let accepted = match scope_result {
        Ok(accepted) => accepted,
        Err(_) => {
            if acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(world) {
                acacia_scripting_core::managed_dispatch::bail_if_managed_dispatch_failed(world);
            }
            tracing::error!("HTTP managed pump panicked");
            return;
        }
    };
    match callback_status {
        Some(0) => {}
        Some(status) => tracing::error!(status, "HTTP managed pump returned an error"),
        None if accepted => {
            tracing::error!("HTTP managed pump ScriptDispatchScope omitted the callback");
        }
        None => tracing::error!("HTTP managed pump ScriptDispatchScope rejected the callback"),
    }
}
