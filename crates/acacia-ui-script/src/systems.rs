//! The three passes that put a script on the presentation surface.
//!
//! They run at three fixed points of the frame, and the order is the contract:
//! actions are published before any script's `Update`, the commands a script
//! wrote during `Update` are applied before style, layout and paint see the
//! frame, and the snapshot is published once those passes have settled, so what
//! a script reads next frame is what the player is about to see rather than
//! what the frame started as. A read of geometry is the one command that waits:
//! it is answered when the snapshot is published, after layout, so it reports
//! the box this frame lays out even on the frame a document mounts.

use acacia_ecs::World;
use acacia_ui_api::{UICommandResult, UIPresentationCommand};

use super::apply::{apply_commands, reads_layout};
use super::arena::UIMessageArena;
use super::commands::UIPresentationCommands;
use super::project::{mount_marks, project};
use super::snapshot::{UIPresentationSnapshot, UIScriptCommandResults};
use acacia_events::EngineEventQueue;
use acacia_ui_mount::action_events::UIActionSink;
use acacia_ui_mount::mounted::UIDocumentStore;
use acacia_ui_mount::systems::mount::routing_order;

/// Apply the commands the frame's scripts queued, and hold their results for
/// the snapshot this frame publishes.
///
/// This runs before style, layout and paint, so a command a script wrote during
/// `Update` is part of the frame the player sees rather than of the one after
/// it. Taking the queue leaves it empty: a command is applied once, on the
/// frame it was written. A geometry read is held instead, for the snapshot
/// pass to answer once layout has run.
pub fn ui_script_command_system(world: &mut World) {
    forward_frame_request(world);
    let Some((commands, arena)) = take_commands(world) else {
        return;
    };
    let (now, reads) = defer_reads(commands);
    let (mut results, mut out, mut held_reads) = world
        .get_resource_mut::<UIScriptCommandResults>()
        .map(UIScriptCommandResults::take)
        .unwrap_or_default();
    let order = routing_order(world);
    if !world.resources().contains::<UIDocumentStore>() {
        return;
    }
    let applied = world
        .resource_scope::<UIDocumentStore, _>(|world, store| {
            super::direct::with_optional_queue(world, |world, queue| {
                let mut actions = queue.map(UIActionSink::new);
                apply_commands(
                    world,
                    store,
                    actions.as_mut(),
                    &order,
                    &now,
                    arena.bytes(),
                    &mut out,
                    &mut |_| None,
                )
            })
        })
        .expect("UIDocumentStore presence checked before resource_scope");
    held_reads.extend(
        reads
            .into_iter()
            .map(|(position, read)| (results.len() + position, read)),
    );
    results.extend(applied);
    if let Some(mut pending) = world.resources().borrow_mut::<UIScriptCommandResults>() {
        pending.hold(results, out, held_reads);
    }
}

/// Split `commands` into the ones applied now and the geometry reads held for
/// after layout, each read with how many results answer commands before it.
///
/// A command whose identity cannot be read is dropped here, as applying it
/// would drop it, so the count a read carries is its place among the results.
fn defer_reads(
    commands: Vec<UIPresentationCommand>,
) -> (Vec<UIPresentationCommand>, Vec<(usize, UIPresentationCommand)>) {
    let mut now = Vec::with_capacity(commands.len());
    let mut reads = Vec::new();
    for command in commands {
        if command.command().is_err() {
            continue;
        }
        if reads_layout(&command) {
            reads.push((now.len(), command));
        } else {
            now.push(command);
        }
    }
    (now, reads)
}

/// Answer the geometry reads the command pass held, now that layout has run,
/// and put each answer back in the place its command was written.
///
/// A read names nothing in the command arena, so it is applied against an
/// empty one. It sees every command its frame applied, including the ones
/// written after it: they all shape the one layout the frame produces.
fn answer_reads(
    world: &mut World,
    results: Vec<UICommandResult>,
    reads: Vec<(usize, UIPresentationCommand)>,
    arena: &mut UIMessageArena,
) -> Vec<UICommandResult> {
    if reads.is_empty() {
        return results;
    }
    let (positions, commands): (Vec<usize>, Vec<UIPresentationCommand>) = reads.into_iter().unzip();
    let order = routing_order(world);
    if !world.resources().contains::<UIDocumentStore>() {
        return results;
    }
    let answers = world
        .resource_scope::<UIDocumentStore, _>(|world, store| {
            super::direct::with_optional_queue(world, |world, queue| {
                let mut actions = queue.map(UIActionSink::new);
                apply_commands(
                    world,
                    store,
                    actions.as_mut(),
                    &order,
                    &commands,
                    &[],
                    arena,
                    &mut |_| None,
                )
            })
        })
        .expect("UIDocumentStore presence checked before resource_scope");
    let mut answers = positions.into_iter().zip(answers).peekable();
    let mut merged = Vec::with_capacity(results.len() + commands.len());
    for (index, result) in results.into_iter().enumerate() {
        while let Some((_, answer)) = answers.next_if(|(position, _)| *position == index) {
            merged.push(answer);
        }
        merged.push(result);
    }
    merged.extend(answers.map(|(_, answer)| answer));
    merged
}

/// Hand the host the frame a script asked for ahead of time.
fn forward_frame_request(world: &World) {
    let Some(delay) = world
        .resources()
        .borrow_mut::<UIPresentationCommands>()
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
fn take_commands(world: &World) -> Option<(Vec<UIPresentationCommand>, UIMessageArena)> {
    let mut queued = world.resources().borrow_mut::<UIPresentationCommands>()?;
    if queued.is_empty() {
        return None;
    }
    Some(queued.take())
}

/// Publish the frame's committed presentation state.
///
/// This runs after the passes that settle the frame, so a rectangle it
/// publishes, in a record or in the answer to a held geometry read, is the one
/// the element was laid out at and not the one it had before the frame's own
/// commands were applied. Publication replaces the whole snapshot, so a reader
/// sees one frame or the next and never half of each.
///
/// It runs after the semantics pass too: that pass is what counts the damage a
/// mount recorded, and a frame that retired no command, declared nothing new
/// and moved no mount keeps the documents it already published rather than
/// projecting them again.
pub fn ui_script_snapshot_system(world: &mut World) {
    acacia_ui_mount::systems::selection_actions::flush_world(world);
    let (results, mut arena, reads) = world
        .resources()
        .borrow_mut::<UIScriptCommandResults>()
        .map(|mut pending| pending.take())
        .unwrap_or_default();
    let results = answer_reads(world, results, reads, &mut arena);
    let frame = world
        .resources()
        .borrow::<EngineEventQueue>()
        .map_or(0, |queue| queue.frame());
    let news = {
        let resources = world.resources();
        let (Some(commands), Some(store)) = (
            resources.borrow::<UIPresentationCommands>(),
            resources.borrow::<UIDocumentStore>(),
        ) else {
            return;
        };
        let declared = commands.declared_access();
        let marks = mount_marks(world, &store);
        resources
            .borrow_mut::<UIPresentationSnapshot>()
            .is_some_and(|mut snapshot| {
                if results.is_empty() && snapshot.projected_from(declared, &marks) {
                    snapshot.keep(frame);
                    return false;
                }
                let documents = project(world, &store, declared, &mut arena);
                snapshot.publish(frame, documents, results, arena, declared, marks)
            })
    };
    if news && let Some(demand) = world.get_resource::<acacia_app::FrameDemand>() {
        demand.request_frame();
    }
}
