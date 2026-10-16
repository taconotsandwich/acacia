//! The three passes that put a script on the presentation surface.
//!
//! They run at three fixed points of the frame, and the order is the contract:
//! actions are published before any script's `Update`, the commands a script
//! wrote during `Update` are applied before style, layout and paint see the
//! frame, and the snapshot is published once those passes have settled, so what
//! a script reads next frame is what the player is about to see rather than
//! what the frame started as.

use acacia_ecs::World;
use acacia_ui_api::{UiActionCursor, UiActionCursorOverrun};

use super::action::{UiActionEvent, UiScriptActionCursor};
use super::apply::apply_commands;
use super::arena::UiMessageArena;
use super::commands::UiPresentationCommands;
use super::project::{mount_marks, project};
use super::snapshot::{UiPresentationSnapshot, UiScriptCommandResults};
use crate::action_stream::UiActionStream;
use crate::mounted::UiDocumentStore;

/// Publish the actions the stream has produced since this consumer last read
/// it, as ECS events a script reads in the same frame.
///
/// The queue is swapped here rather than at the frame boundary, because a
/// consumer that only ever saw the previous frame's actions could not answer a
/// click before the frame that follows it. Swapping once, after this frame's
/// input has published, puts exactly this frame's actions in front of every
/// reader that runs after it.
pub fn ui_script_action_publish_system(world: &mut World) {
    crate::systems::selection_actions::flush_world(world);
    if world.events().read_queue::<UiActionEvent>().is_none() {
        return;
    }
    let published = collect_actions(world);
    let mut queue = world.events().send_queue::<UiActionEvent>();
    for action in published {
        queue.send(action);
    }
    queue.swap();
}

/// Everything the stream holds from this consumer's cursor onwards, copied out
/// of the frames that produced it.
fn collect_actions(world: &World) -> Vec<UiActionEvent> {
    let resources = world.resources();
    let Some(stream) = resources.borrow::<UiActionStream>() else {
        return Vec::new();
    };
    let Some(mut cursor) = resources.borrow_mut::<UiScriptActionCursor>() else {
        return Vec::new();
    };
    // A cursor behind the oldest action the stream still holds has lost the
    // actions in between. It is told so, and the read restarts from the oldest
    // one there is rather than answering with nothing.
    let oldest = stream.oldest_cursor();
    let mut from = cursor.cursor().get();
    let mut overrun = None;
    if from < oldest {
        overrun = Some(UiActionCursorOverrun {
            oldest_available: UiActionCursor::new(oldest),
            oldest_frame: stream.oldest_frame(),
        });
        from = oldest;
    }
    let published = stream
        .iter_with_arena()
        .filter(|(record, _)| record.event.sequence >= from)
        .map(|(record, arena)| UiActionEvent::copied(record, arena))
        .collect();
    cursor.read(stream.next_cursor(), overrun);
    published
}

/// Apply the commands the frame's scripts queued, and hold their results for
/// the snapshot this frame publishes.
///
/// This runs before style, layout and paint, so a command a script wrote during
/// `Update` is part of the frame the player sees rather than of the one after
/// it. Taking the queue leaves it empty: a command is applied once, on the
/// frame it was written.
pub fn ui_script_command_system(world: &mut World) {
    forward_frame_request(world);
    let Some((commands, arena)) = take_commands(world) else {
        return;
    };
    let mut out = UiMessageArena::new();
    let results = {
        let resources = world.resources();
        let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
            return;
        };
        let mut stream = resources.borrow_mut::<UiActionStream>();
        apply_commands(
            world,
            &mut store,
            stream.as_deref_mut(),
            &commands,
            arena.bytes(),
            &mut out,
        )
    };
    if let Some(mut pending) = world.resources().borrow_mut::<UiScriptCommandResults>() {
        pending.hold(results, out);
    }
}

/// Hand the host the frame a script asked for ahead of time.
fn forward_frame_request(world: &World) {
    let Some(delay) = world
        .resources()
        .borrow_mut::<UiPresentationCommands>()
        .and_then(|mut commands| commands.take_frame_request())
    else {
        return;
    };
    if let Some(demand) = world.get_resource::<acacia_app::FrameDemand>() {
        demand.request_frame_after(delay);
    }
}

/// The frame's queued commands and the arena they name, or `None` when nothing
/// was queued.
fn take_commands(
    world: &World,
) -> Option<(Vec<acacia_ui_api::UiPresentationCommand>, UiMessageArena)> {
    let mut queued = world.resources().borrow_mut::<UiPresentationCommands>()?;
    if queued.is_empty() {
        return None;
    }
    Some(queued.take())
}

/// Publish the frame's committed presentation state.
///
/// This runs after the passes that settle the frame, so a rectangle it
/// publishes is the one the element was laid out at and not the one it had
/// before the frame's own commands were applied. Publication replaces the whole
/// snapshot, so a reader sees one frame or the next and never half of each.
///
/// It runs after the semantics pass too: that pass is what counts the damage a
/// mount recorded, and a frame that retired no command, declared nothing new
/// and moved no mount keeps the documents it already published rather than
/// projecting them again.
pub fn ui_script_snapshot_system(world: &mut World) {
    crate::systems::selection_actions::flush_world(world);
    let (results, mut arena) = world
        .resources()
        .borrow_mut::<UiScriptCommandResults>()
        .map(|mut pending| pending.take())
        .unwrap_or_default();
    let frame = world
        .resources()
        .borrow::<UiActionStream>()
        .map_or(0, |stream| stream.frame());
    let news = {
        let resources = world.resources();
        let (Some(commands), Some(store)) = (
            resources.borrow::<UiPresentationCommands>(),
            resources.borrow::<UiDocumentStore>(),
        ) else {
            return;
        };
        let declared = commands.declared_access();
        let marks = mount_marks(world, &store);
        resources
            .borrow_mut::<UiPresentationSnapshot>()
            .is_some_and(|mut snapshot| {
                if results.is_empty() && snapshot.projected_from(declared, &marks) {
                    snapshot.keep(frame);
                    return false;
                }
                let documents = project(world, &store, declared, &mut arena);
                snapshot.publish(frame, documents, results, arena, declared, marks)
            })
    };
    // A script reads this snapshot, and the actions raised since this frame's
    // publication, on the next frame. When either holds news, that frame is
    // asked for rather than waiting for input that may never come.
    if news || has_unread_actions(world) {
        if let Some(demand) = world.get_resource::<acacia_app::FrameDemand>() {
            demand.request_frame();
        }
    }
}

/// Whether the stream holds actions the script consumer has not been handed,
/// which are the ones raised after this frame's actions were published.
fn has_unread_actions(world: &World) -> bool {
    if world.events().read_queue::<UiActionEvent>().is_none() {
        return false;
    }
    let resources = world.resources();
    let (Some(stream), Some(cursor)) = (
        resources.borrow::<UiActionStream>(),
        resources.borrow::<UiScriptActionCursor>(),
    ) else {
        return false;
    };
    stream.next_cursor() > cursor.cursor().get()
}
