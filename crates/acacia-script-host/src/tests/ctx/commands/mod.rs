//! Which image a structural operation reaches.
//!
//! Every test here pins the *routing*, not the command semantics (those live in
//! `crate::ctx::tests`): queue operations and recursive-clone preflight must use
//! the [`CommandSeam`] the context carries, never this image's own
//! [`script_commands`] or typed ECS identity. The distinction is invisible in a
//! single-image build and is the whole contract in a dlopen'd plugin. The sink
//! stands in for the host image: it answers `is_deferred` independently of the
//! local queue and records what it is given.

#[cfg(not(feature = "std"))]
use crate::test_prelude::*;
use acacia_core::engine::ToGlam;
use core::cell::{Cell, RefCell};
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;
use std::thread_local;

use acacia_core::{NodePose2D, NodePose3D, Vector2, Vector3};
use acacia_ecs::{Children, Entity, Parent, World, WorldAccess};
use glam::{Quat, Vec2, Vec3};

use super::*;
use crate::{ctx::ScriptCtx, ctx::ScriptSeams};

/// One structural seam call, as the sink saw it. Deliberately *not* a
/// [`CoreCommand`]:
/// that enum's shape depends on `acacia-scripting-core`'s feature set, which is
/// exactly what cannot cross the boundary, so the seam carries the arguments and
/// the far side builds the command.
#[derive(Debug, PartialEq)]
enum Recorded {
    Preflight(Entity),
    Destroy(Entity),
    DestroyDelayed(Entity, f32),
    SetParent(Entity, Entity),
    RemoveParent(Entity),
    ReparentKeepingWorldPose(Entity, Option<Entity>),
    Teleport2D(Entity, NodePose2D),
    Teleport3D(Entity, NodePose3D),
    CreateNode(Option<String>, u8, Option<Entity>, bool),
    SetActive(Entity, bool),
    CloneRecursiveInto(Entity, Entity),
}

thread_local! {
    /// What the stand-in "other image" seam received.
    static SINK: RefCell<Vec<Recorded>> = const { RefCell::new(Vec::new()) };
    /// What the stand-in queue answers `is_deferred` with, independently of the
    /// local thread-local's depth.
    static SINK_DEFERRED: Cell<bool> = const { Cell::new(true) };
    /// A second stand-in queue, for proving an install replaces the first.
    static OTHER_SINK: RefCell<Vec<Recorded>> = const { RefCell::new(Vec::new()) };
}

fn record(entry: Recorded) {
    SINK.with(|sink| sink.borrow_mut().push(entry));
}

fn drain_sink() -> Vec<Recorded> {
    SINK.with(|sink| sink.borrow_mut().drain(..).collect())
}

/// A seam standing in for the world/queue-owning image: it reports its own
/// deferred state and records every operation, touching the local queue never.
fn sink_seam() -> CommandSeam {
    CommandSeam {
        is_deferred: || SINK_DEFERRED.with(Cell::get),
        preflight_recursive_clone: |_, entity| {
            record(Recorded::Preflight(entity));
            StatusCode::Ok
        },
        destroy: |entity| record(Recorded::Destroy(entity)),
        destroy_delayed: |entity, delay| record(Recorded::DestroyDelayed(entity, delay)),
        set_parent: |child, parent| record(Recorded::SetParent(child, parent)),
        remove_parent: |child| record(Recorded::RemoveParent(child)),
        reparent_keeping_world_pose: |child, parent| record(Recorded::ReparentKeepingWorldPose(child, parent)),
        teleport_2d: |entity, pose| {
            record(Recorded::Teleport2D(entity, pose));
            StatusCode::Ok
        },
        teleport_3d: |entity, pose| {
            record(Recorded::Teleport3D(entity, pose));
            StatusCode::Ok
        },
        create_node: |world, name, dimension, options| {
            record(Recorded::CreateNode(
                name.map(String::from),
                dimension,
                options.parent,
                options.keep_world_pose,
            ));
            Ok(WorldAccess::from_shared(world).reserve_entity())
        },
        set_active: |entity, active| record(Recorded::SetActive(entity, active)),
        clone_recursive_into: |source, root| record(Recorded::CloneRecursiveInto(source, root)),
        push_world_command: |_| {},
    }
}

/// A distinguishable second seam, feeding [`OTHER_SINK`].
fn other_sink_seam() -> CommandSeam {
    fn record_other(entry: Recorded) {
        OTHER_SINK.with(|sink| sink.borrow_mut().push(entry));
    }
    CommandSeam {
        is_deferred: || true,
        preflight_recursive_clone: |_, _| StatusCode::Ok,
        destroy: |entity| record_other(Recorded::Destroy(entity)),
        destroy_delayed: |entity, delay| record_other(Recorded::DestroyDelayed(entity, delay)),
        set_parent: |child, parent| record_other(Recorded::SetParent(child, parent)),
        remove_parent: |child| record_other(Recorded::RemoveParent(child)),
        reparent_keeping_world_pose: |child, parent| record_other(Recorded::ReparentKeepingWorldPose(child, parent)),
        teleport_2d: |entity, pose| {
            record_other(Recorded::Teleport2D(entity, pose));
            StatusCode::Ok
        },
        teleport_3d: |entity, pose| {
            record_other(Recorded::Teleport3D(entity, pose));
            StatusCode::Ok
        },
        create_node: |_, _, _, _| Err(StatusCode::NotReady),
        set_active: |entity, active| record_other(Recorded::SetActive(entity, active)),
        clone_recursive_into: |source, root| record_other(Recorded::CloneRecursiveInto(source, root)),
        push_world_command: |_| {},
    }
}

/// A world with the hierarchy columns the verbs touch, plus a prototype, a
/// target and the calling entity.
fn world_with_nodes() -> (World, Entity, Entity, Entity) {
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    let prototype = world.spawn();
    let target = world.spawn();
    let caller = world.spawn();
    (world, prototype, target, caller)
}

/// The proof. With **no** local deferred scope open - the state a plugin's own
/// copy of the queue is always in, because the host opened its scope in the
/// host's copy - every verb still reaches the installed seam. Reading the local
/// thread-local instead would panic here, and did.
#[test]
fn verbs_enqueue_through_the_installed_seam_not_the_local_queue() {
    let (world, prototype, target, caller) = world_with_nodes();
    let _ = drain_sink();
    let _ = script_commands::take_commands();
    SINK_DEFERRED.with(|deferred| deferred.set(true));
    assert!(
        !script_commands::is_deferred(),
        "the local queue must be idle: that is the plugin's situation"
    );

    let seams = ScriptSeams::default().with_commands(sink_seam());
    let clone = {
        let mut ctx = ScriptCtx::new(caller, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        ctx.destroy(target);
        ctx.destroy_delayed(target, 2.5);
        ctx.reparent(target, Some(prototype), ReparentMode::KeepLocalPose);
        ctx.set_enabled(target, false);
        ctx.instantiate(prototype).expect("prototype is clonable")
    };

    assert_eq!(
        drain_sink(),
        vec![
            Recorded::Destroy(target),
            Recorded::DestroyDelayed(target, 2.5),
            Recorded::SetParent(target, prototype),
            Recorded::SetActive(target, false),
            Recorded::Preflight(prototype),
            Recorded::CloneRecursiveInto(prototype, clone),
        ]
    );
    assert!(
        script_commands::take_commands().is_empty(),
        "nothing may land in the calling image's own queue"
    );
}

/// The mirror: the deferred *check* is the seam's too. A local scope being open
/// says nothing about the queue the verbs feed, so a seam reporting no scope
/// must raise the missing-scope panic even here.
#[test]
fn the_deferred_check_asks_the_installed_seam_not_the_local_queue() {
    let (world, _prototype, target, caller) = world_with_nodes();
    let _ = drain_sink();
    let _ = script_commands::take_commands();
    SINK_DEFERRED.with(|deferred| deferred.set(false));
    script_commands::enter_deferred();

    let seams = ScriptSeams::default().with_commands(sink_seam());
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut ctx = ScriptCtx::new(caller, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        ctx.destroy(target);
    }));

    script_commands::exit_deferred();
    SINK_DEFERRED.with(|deferred| deferred.set(true));
    let panic = result.expect_err("a seam with no scope open must refuse the command");
    let message = panic
        .downcast_ref::<&str>()
        .copied()
        .unwrap_or_else(|| panic.downcast_ref::<String>().map_or("", String::as_str));
    assert_eq!(message, "structural commands require a deferred callback scope");
    assert!(drain_sink().is_empty(), "the refused command must not be sent");
    assert!(
        script_commands::take_commands().is_empty(),
        "nor may it fall back to the local queue"
    );
}

/// Unchanged in-process behaviour: seams built without an install target this
/// image's own queue, so the host path is the same indirect call to the same
/// buffer it always pushed to.
#[test]
fn seams_default_to_this_images_own_queue() {
    let (world, prototype, target, caller) = world_with_nodes();
    let _ = drain_sink();
    let _ = script_commands::take_commands();
    script_commands::enter_deferred();

    let seams = ScriptSeams::default();
    let clone = {
        let mut ctx = ScriptCtx::new(caller, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        assert!(seams.commands().is_deferred(), "the local scope is open");
        ctx.destroy(target);
        ctx.destroy_delayed(target, 2.5);
        ctx.reparent(target, Some(prototype), ReparentMode::KeepLocalPose);
        ctx.set_enabled(target, false);
        ctx.instantiate(prototype).expect("prototype is clonable")
    };

    let commands = script_commands::take_commands();
    script_commands::exit_deferred();
    assert!(drain_sink().is_empty(), "no seam is installed, so no sink is fed");
    assert_eq!(commands.len(), 5);
    assert!(matches!(commands[0], CoreCommand::DespawnRecursive(entity) if entity == target));
    assert!(matches!(
        commands[1],
        CoreCommand::DespawnRecursiveDelayed { entity, delay_secs }
            if entity == target && delay_secs == 2.5
    ));
    assert!(matches!(
        commands[2],
        CoreCommand::SetParent { child, parent } if child == target && parent == prototype
    ));
    assert!(matches!(
        commands[3],
        CoreCommand::SetActive { entity, active } if entity == target && !active
    ));
    assert!(matches!(
        commands[4],
        CoreCommand::CloneRecursiveInto { source, root } if source == prototype && root == clone
    ));
}

/// Installing is wholesale: the last install owns every verb, including over an
/// earlier install and over the local default. There is no per-verb merge and no
/// fallback to the queue a replaced seam named.
#[test]
fn installing_a_seam_replaces_every_verb() {
    let (world, _prototype, target, caller) = world_with_nodes();
    let _ = drain_sink();
    let _ = script_commands::take_commands();
    OTHER_SINK.with(|sink| sink.borrow_mut().clear());
    SINK_DEFERRED.with(|deferred| deferred.set(true));

    let seams = ScriptSeams::default()
        .with_commands(sink_seam())
        .with_commands(other_sink_seam());
    {
        let mut ctx = ScriptCtx::new(caller, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        ctx.destroy(target);
        ctx.set_enabled(target, true);
    }

    assert_eq!(
        OTHER_SINK.with(|sink| sink.borrow_mut().drain(..).collect::<Vec<_>>()),
        vec![Recorded::Destroy(target), Recorded::SetActive(target, true)]
    );
    assert!(drain_sink().is_empty(), "the replaced seam must receive nothing");
    assert!(script_commands::take_commands().is_empty());
}

/// Each reparent mode reaches its own seam verb: keeping the local pose is the
/// plain edge (or root) write, keeping the world pose is the verb whose apply
/// arm recomputes the local pose at the flush.
#[test]
fn reparent_modes_reach_their_own_seam_verbs() {
    let (world, prototype, target, caller) = world_with_nodes();
    let _ = drain_sink();
    let _ = script_commands::take_commands();
    SINK_DEFERRED.with(|deferred| deferred.set(true));

    let seams = ScriptSeams::default().with_commands(sink_seam());
    {
        let mut ctx = ScriptCtx::new(caller, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        ctx.reparent(target, Some(prototype), ReparentMode::KeepLocalPose);
        ctx.reparent(target, None, ReparentMode::KeepLocalPose);
        ctx.reparent(target, Some(prototype), ReparentMode::KeepWorldPose);
        ctx.reparent(target, None, ReparentMode::KeepWorldPose);
    }

    assert_eq!(
        drain_sink(),
        vec![
            Recorded::SetParent(target, prototype),
            Recorded::RemoveParent(target),
            Recorded::ReparentKeepingWorldPose(target, Some(prototype)),
            Recorded::ReparentKeepingWorldPose(target, None),
        ]
    );
    assert!(script_commands::take_commands().is_empty());
}

/// The teleport reaches the seam with the pose it was given, and the seam's
/// refusal comes back as the error.
#[test]
fn teleport_3d_reaches_the_installed_seam() {
    let (world, _prototype, target, caller) = world_with_nodes();
    let _ = drain_sink();
    let _ = script_commands::take_commands();
    SINK_DEFERRED.with(|deferred| deferred.set(true));
    let pose = NodePose3D::new(
        Vector3::new(1.0, 2.0, 3.0),
        Quat::from_rotation_z(0.25).to_script(),
        Vector3::splat(2.0),
    );

    let seams = ScriptSeams::default().with_commands(sink_seam());
    let result = {
        let mut ctx = ScriptCtx::new(caller, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        ctx.teleport_3d(
            target,
            pose.position.to_glam(),
            pose.rotation.to_glam(),
            pose.scale.to_glam(),
        )
    };

    assert_eq!(result, Ok(()));
    assert_eq!(drain_sink(), vec![Recorded::Teleport3D(target, pose)]);
    assert!(script_commands::take_commands().is_empty());
}

#[test]
fn teleport_2d_reaches_the_installed_seam() {
    let (world, _prototype, target, caller) = world_with_nodes();
    let _ = drain_sink();
    let _ = script_commands::take_commands();
    SINK_DEFERRED.with(|deferred| deferred.set(true));
    let pose = NodePose2D::new(Vector2::new(1.0, 2.0), 0.75, Vector2::new(2.0, 3.0));

    let seams = ScriptSeams::default().with_commands(sink_seam());
    let result = {
        let mut ctx = ScriptCtx::new(caller, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        ctx.teleport_2d(target, pose.position.to_glam(), pose.rotation, pose.scale.to_glam())
    };

    assert_eq!(result, Ok(()));
    assert_eq!(drain_sink(), vec![Recorded::Teleport2D(target, pose)]);
    assert!(script_commands::take_commands().is_empty());
}

#[test]
fn teleport_2d_requires_a_deferred_scope() {
    let (world, _prototype, target, caller) = world_with_nodes();
    let _ = drain_sink();
    SINK_DEFERRED.with(|deferred| deferred.set(false));

    let seams = ScriptSeams::default().with_commands(sink_seam());
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut ctx = ScriptCtx::new(caller, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        let _ = ctx.teleport_2d(target, Vec2::ZERO, 0.0, Vec2::ONE);
    }));

    SINK_DEFERRED.with(|deferred| deferred.set(true));
    assert!(result.is_err(), "a 2D teleport outside a deferred scope must panic");
    assert!(drain_sink().is_empty());
}

#[cfg(feature = "dimension-2d")]
#[test]
fn the_local_teleport_2d_queues_the_teleport_packet() {
    let (world, _prototype, target, caller) = world_with_nodes();
    let _ = script_commands::take_commands();
    script_commands::enter_deferred();
    let position = Vec2::new(4.0, 5.0);

    let seams = ScriptSeams::default();
    let result = {
        let mut ctx = ScriptCtx::new(caller, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        ctx.teleport_2d(target, position, 1.25, Vec2::splat(3.0))
    };

    let commands = script_commands::take_commands();
    script_commands::exit_deferred();
    assert_eq!(result, Ok(()));
    assert_eq!(commands.len(), 1);
    assert!(matches!(
        commands[0],
        CoreCommand::TeleportTransform2D { entity, transform }
            if entity == target
                && transform.local_position().to_glam() == position
                && transform.local_rotation() == 1.25
                && transform.local_scale().to_glam() == Vec2::splat(3.0)
    ));
}

/// Without a deferred scope the teleport is refused before it reaches the seam.
#[test]
fn teleport_3d_requires_a_deferred_scope() {
    let (world, _prototype, target, caller) = world_with_nodes();
    let _ = drain_sink();
    SINK_DEFERRED.with(|deferred| deferred.set(false));

    let seams = ScriptSeams::default().with_commands(sink_seam());
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut ctx = ScriptCtx::new(caller, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        let _ = ctx.teleport_3d(target, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE);
    }));

    SINK_DEFERRED.with(|deferred| deferred.set(true));
    assert!(result.is_err(), "a teleport outside a deferred scope must panic");
    assert!(drain_sink().is_empty());
}

/// The local teleport arm queues the managed packet with the pose as the
/// local transform.
#[cfg(feature = "dimension-3d")]
#[test]
fn the_local_teleport_queues_the_teleport_packet() {
    let (world, _prototype, target, caller) = world_with_nodes();
    let _ = script_commands::take_commands();
    script_commands::enter_deferred();
    let position = Vec3::new(4.0, 5.0, 6.0);

    let seams = ScriptSeams::default();
    let result = {
        let mut ctx = ScriptCtx::new(caller, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        ctx.teleport_3d(target, position, Quat::IDENTITY, Vec3::splat(3.0))
    };

    let commands = script_commands::take_commands();
    script_commands::exit_deferred();
    assert_eq!(result, Ok(()));
    assert_eq!(commands.len(), 1);
    assert!(matches!(
        commands[0],
        CoreCommand::TeleportTransform { entity, transform }
            if entity == target
                && transform.local_position().to_glam() == position
                && transform.local_scale().to_glam() == Vec3::splat(3.0)
    ));
}

/// The local reparent arms queue the commands their modes name.
#[test]
fn the_local_reparent_queues_the_mode_commands() {
    let (world, prototype, target, caller) = world_with_nodes();
    let _ = script_commands::take_commands();
    script_commands::enter_deferred();

    let seams = ScriptSeams::default();
    {
        let mut ctx = ScriptCtx::new(caller, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
        ctx.reparent(target, None, ReparentMode::KeepLocalPose);
        ctx.reparent(target, Some(prototype), ReparentMode::KeepWorldPose);
    }

    let commands = script_commands::take_commands();
    script_commands::exit_deferred();
    assert_eq!(commands.len(), 2);
    assert!(matches!(commands[0], CoreCommand::RemoveParent(entity) if entity == target));
    assert!(matches!(
        commands[1],
        CoreCommand::ReparentKeepingWorldPose { child, parent } if child == target && parent == Some(prototype)
    ));
}
