//! The engine's native tasks in a managed brain: binding a graph's native
//! nodes against the world's `NativeTaskSet`, and the `TaskWorld` the tasks
//! run against.

use acacia_behavior::BehaviorGraph;
use acacia_behavior::engine::{NativeTaskBindings, NativeTaskSet, TaskCommand, TaskWorld};
use acacia_ecs::{World, WorldAccess};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::assets::type_name_for_id;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::script_commands::{is_deferred, push_world_command};

/// Binds the native nodes of `graph` to the world's native task types. A
/// node under `acacia.` names an engine task, which only the world runs, so
/// a world that registers no such type refuses it. A problem fails with
/// `InvalidArgument`, and the last error names every problem.
pub(crate) fn bind_tasks(world: &World, graph: &BehaviorGraph) -> Result<NativeTaskBindings, StatusCode> {
    let registered = world.get_resource::<NativeTaskSet>();
    let unregistered = NativeTaskSet::default();
    let set = registered.as_deref().unwrap_or(&unregistered);
    let asset_type = |asset| type_name_for_id(world, asset).map_err(|error| error.to_string());
    set.bind(graph, &asset_type).map_err(|error| {
        set_last_error(&error.to_string());
        StatusCode::InvalidArgument
    })
}

/// The world native tasks run against. While managed script calls are
/// deferred, the tasks' writes are too: script commands in the order the
/// tasks made them. Otherwise they apply at once.
pub(crate) fn task_world(world: &World) -> TaskWorld<'_> {
    let access = WorldAccess::from_shared(world);
    if is_deferred() {
        TaskWorld::deferred(access, &defer)
    } else {
        TaskWorld::immediate(access)
    }
}

fn defer(command: TaskCommand) {
    push_world_command(command);
}
