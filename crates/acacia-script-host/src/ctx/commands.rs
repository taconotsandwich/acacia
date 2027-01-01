//! Deferred structural commands.
//!
//! Every structural mutation a script requests rides the *same* thread-local
//! command queue the managed C# packets use
//! ([`acacia_scripting_core::script_commands`]); this module never invents a
//! parallel buffer. When dispatch runs in deferred mode
//! ([`CommandSeam::is_deferred`]) each command is pushed and applied later
//! at the host's flush point. Callback dispatch always opens that scope.
//!
//! # Why the verbs go through a seam
//!
//! The command queue is a `thread_local!` in `acacia-scripting-core`, which is
//! linked statically into the host *and* into every plugin cdylib, so each image
//! owns a separate queue. A plugin script calling its own copy therefore reads
//! `deferred_depth == 0` while the host's scope is wide open on that very
//! thread, and pushes into a buffer the host never drains. [`CommandSeam`] is
//! the fix and follows the identity seams next door
//! ([`ScriptSeams`](super::ScriptSeams)): the host fills it with pointers to its
//! own queue functions, hands it to every context, and a script's verb is an
//! ordinary in-process indirect call into the image that owns the queue.
//!
//! The seam names the *verbs* rather than forwarding a [`CoreCommand`]:
//! the enum's shape depends on `acacia-scripting-core`'s feature set, which
//! differs between the two images (the host builds it with `managed` and both
//! dimensions, a plugin with neither), so the value cannot cross. The verbs are
//! feature-independent, and the enum is built on the far side of the pointer,
//! in the image that owns the queue.
//!
//! [`ScriptCtx::set_script_enabled`] sits here as the odd one out: it is not a
//! structural mutation but a flip of the instance's ECS enable bit. It buffers
//! the write until the component borrow ends or the node flushes. See
//! its docs for the per-arm timing.

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::engine::ToGlam;
use acacia_core::engine::ToScript;
use alloc::boxed::Box;

use acacia_core::{NodePose2D, NodePose3D};
use acacia_ecs::{Entity, World};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::script_commands::{self, CoreCommand};
use acacia_scripting_core::spawn::SpawnOptions;
use glam::{Quat, Vec2, Vec3};

use super::{INSTANTIATE_GUIDANCE, ScriptCtx};

#[cfg(test)]
#[path = "../tests/ctx/commands/mod.rs"]
mod tests;

/// How [`ScriptCtx::reparent`] treats the node's pose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReparentMode {
    /// Keep the local pose, so the node moves with its new parent.
    KeepLocalPose,
    /// Keep the world pose, so the node stays where it is.
    KeepWorldPose,
}

/// One deferred world mutation pushed through [`CommandSeam`].
pub(crate) type WorldCommandOp = Box<dyn FnOnce(&mut World) + Send + Sync>;

/// Seam function pointer enqueueing a world mutation.
pub(crate) type PushWorldCommandFn = fn(WorldCommandOp);

/// The structural operations a [`ScriptCtx`] issues, as pointers into the image
/// that owns the world and deferred-command queue.
///
/// One is carried by every [`ScriptSeams`](super::ScriptSeams), so a context
/// always has one and a plugin author cannot forget to install it. Its layout
/// and the meaning of each entry are part of the script plugin contract, like
/// the rest of the seams a `ScriptCtx` points at, so changing either bumps
/// [`SCRIPT_ABI_REVISION`](acacia_script_manifest::SCRIPT_ABI_REVISION).
///
/// The entries are plain Rust `fn` pointers, not `extern "C"` ones: host and
/// plugin are built by the same compiler from the same sources, which is the
/// premise the whole `ScriptCtx` boundary already rests on. Every argument
/// passed by value is feature-independent; the preflight's world crosses only
/// by shared reference and is interpreted by the host function. The calls are
/// therefore sound even though the two images' `CoreCommand` layouts differ.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct CommandSeam {
    /// Whether the owning queue is inside a deferred callback scope.
    is_deferred: fn() -> bool,
    /// Validate a recursive clone in the image that owns the world.
    preflight_recursive_clone: fn(&World, Entity) -> StatusCode,
    /// Enqueue a recursive despawn of `entity`.
    destroy: fn(Entity),
    /// Enqueue a delayed recursive despawn of `entity` after `delay_secs`; the
    /// subtree is collected when the command applies.
    destroy_delayed: fn(Entity, f32),
    /// Enqueue a reparent of `child` under `parent`.
    set_parent: fn(Entity, Entity),
    /// Enqueue making `child` a root.
    remove_parent: fn(Entity),
    /// Enqueue a reparent of `child` under `parent`, or to a root when it is
    /// `None`, that keeps `child`'s world pose.
    reparent_keeping_world_pose: fn(Entity, Option<Entity>),
    /// Enqueue a teleport of `entity`'s local 2D pose; refused where the
    /// owning image has no 2D package.
    teleport_2d: fn(Entity, NodePose2D) -> StatusCode,
    /// Enqueue a teleport of `entity`'s local 3D pose; refused where the
    /// owning image has no 3D package.
    teleport_3d: fn(Entity, NodePose3D) -> StatusCode,
    /// Reserve a blank node of a dimension wire code, with an optional name,
    /// and enqueue its creation; refused where the owning image has no node
    /// stack.
    create_node: fn(&World, Option<&str>, u8, SpawnOptions) -> Result<Entity, StatusCode>,
    /// Enqueue an activeness flip on `entity`.
    set_active: fn(Entity, bool),
    /// Enqueue a deep clone of `source`'s subtree onto the reserved `root`.
    clone_recursive_into: fn(Entity, Entity),
    /// Enqueue a world mutation.
    push_world_command: PushWorldCommandFn,
}

impl CommandSeam {
    /// The seam for the image that owns the world and queue: every entry points
    /// at this crate's own copy of [`script_commands`].
    ///
    /// The host builds its seams here, so the pointers it hands a plugin name
    /// the host's queue. Built in the host image the calls are ordinary local
    /// ones, so the host path costs an indirect jump and gains no lock.
    pub fn local() -> Self {
        Self {
            is_deferred: script_commands::is_deferred,
            preflight_recursive_clone: script_commands::preflight_recursive_clone,
            destroy: |entity| script_commands::push_command(CoreCommand::DespawnRecursive(entity)),
            destroy_delayed: |entity, delay_secs| {
                script_commands::push_command(CoreCommand::DespawnRecursiveDelayed { entity, delay_secs })
            },
            set_parent: |child, parent| script_commands::push_command(CoreCommand::SetParent { child, parent }),
            remove_parent: |child| script_commands::push_command(CoreCommand::RemoveParent(child)),
            reparent_keeping_world_pose: |child, parent| {
                script_commands::push_command(CoreCommand::ReparentKeepingWorldPose { child, parent })
            },
            teleport_2d: local_teleport_2d,
            teleport_3d: local_teleport_3d,
            #[cfg(feature = "assets")]
            create_node: acacia_scripting_ffi::script_spawn::enqueue_node,
            #[cfg(not(feature = "assets"))]
            create_node: |_, _, _, _| Err(StatusCode::NotReady),
            set_active: |entity, active| script_commands::push_command(CoreCommand::SetActive { entity, active }),
            clone_recursive_into: |source, root| {
                script_commands::push_command(CoreCommand::CloneRecursiveInto { source, root })
            },
            push_world_command: |command| {
                if !script_commands::is_deferred() {
                    panic!("structural commands require a deferred callback scope");
                }
                script_commands::push_world_command(command);
            },
        }
    }

    /// Whether the owning queue is inside a deferred callback scope.
    pub fn is_deferred(&self) -> bool {
        (self.is_deferred)()
    }

    #[cfg(feature = "ui")]
    pub(crate) fn push_world_command_fn(&self) -> PushWorldCommandFn {
        self.push_world_command
    }

    fn preflight_recursive_clone(&self, world: &World, source: Entity) -> StatusCode {
        (self.preflight_recursive_clone)(world, source)
    }
}

/// The local arm of [`CommandSeam::teleport_2d`].
#[cfg(feature = "dimension-2d")]
fn local_teleport_2d(entity: Entity, pose: NodePose2D) -> StatusCode {
    let transform = acacia_ecs::transform2d::Transform2D::identity()
        .with_local_position(pose.position.to_glam())
        .with_local_rotation(pose.rotation)
        .with_local_scale(pose.scale.to_glam());
    script_commands::push_command(CoreCommand::TeleportTransform2D { entity, transform });
    StatusCode::Ok
}

/// The local arm of [`CommandSeam::teleport_2d`] in an image with no 2D
/// package, where no node has a 2D pose to teleport.
#[cfg(not(feature = "dimension-2d"))]
fn local_teleport_2d(_entity: Entity, _pose: NodePose2D) -> StatusCode {
    StatusCode::DimensionMismatch
}

/// The local arm of [`CommandSeam::teleport_3d`].
#[cfg(feature = "dimension-3d")]
fn local_teleport_3d(entity: Entity, pose: NodePose3D) -> StatusCode {
    let transform = acacia_ecs::transform3d::Transform3D::identity()
        .with_local_position(pose.position.to_glam())
        .with_local_rotation(pose.rotation.to_glam())
        .with_local_scale(pose.scale.to_glam());
    script_commands::push_command(CoreCommand::TeleportTransform { entity, transform });
    StatusCode::Ok
}

/// The local arm of [`CommandSeam::teleport_3d`] in an image with no 3D
/// package, where no node has a 3D pose to teleport.
#[cfg(not(feature = "dimension-3d"))]
fn local_teleport_3d(_entity: Entity, _pose: NodePose3D) -> StatusCode {
    StatusCode::DimensionMismatch
}

impl Default for CommandSeam {
    fn default() -> Self {
        Self::local()
    }
}

#[cfg(feature = "node-components")]
impl super::World {
    /// Reserve a blank node of `dimension` and enqueue its creation, placed and
    /// parented as `options` says. Like [`World::spawn`](super::World::spawn)
    /// the node is pending until this exclusive callback's flush barrier:
    /// commands aimed at it queue behind it, and reads see it unspawned.
    ///
    /// Placement must be of the node's own dimension, so a general node, which
    /// has no transform, takes none; any other answers
    /// [`StatusCode::DimensionMismatch`]. A placed node, or one asked to keep
    /// its world pose, lands under its parent at that world pose.
    pub fn create_node(
        ctx: &mut ScriptCtx<'_>,
        dimension: acacia_node::NodeDimension,
        options: SpawnOptions,
    ) -> Result<Entity, StatusCode> {
        enqueue_created_node(ctx, "World::create_node", None, dimension, options)
    }

    /// [`create_node`](Self::create_node), naming the node `name`. An empty or
    /// blank name is refused with [`StatusCode::InvalidArgument`].
    pub fn create_node_named(
        ctx: &mut ScriptCtx<'_>,
        name: &str,
        dimension: acacia_node::NodeDimension,
        options: SpawnOptions,
    ) -> Result<Entity, StatusCode> {
        if name.trim().is_empty() {
            return Err(StatusCode::InvalidArgument);
        }
        enqueue_created_node(ctx, "World::create_node_named", Some(name), dimension, options)
    }
}

/// Reserve and enqueue a blank node through the context's seam. Reserving an
/// entity mutates the allocator, so a declared script raises the designed
/// violation [`instantiate`](ScriptCtx::instantiate) raises.
#[cfg(feature = "node-components")]
fn enqueue_created_node(
    ctx: &mut ScriptCtx<'_>,
    operation: &'static str,
    name: Option<&str>,
    dimension: acacia_node::NodeDimension,
    options: SpawnOptions,
) -> Result<Entity, StatusCode> {
    if let Some(view) = ctx.declared_view() {
        view.structural_violation(operation, INSTANTIATE_GUIDANCE);
    }
    let seam = *ctx.seams().commands();
    if !seam.is_deferred() {
        return Err(StatusCode::InvalidArgument);
    }
    (seam.create_node)(
        ctx.world_ref(),
        name,
        acacia_node::engine::node_dimension_as_u8(dimension),
        options,
    )
}

impl ScriptCtx<'_> {
    /// Queue `command` in the image that owns the world.
    pub(crate) fn push_world_command(&self, command: WorldCommandOp) {
        (self.seams().commands().push_world_command)(command);
    }

    /// Instantiate `prototype`: reserve a fresh entity id - returned immediately,
    /// already alive and usable this frame - and enqueue a deep clone of the
    /// prototype's subtree onto it.
    ///
    /// The reservation is a non-structural allocator operation, safe mid-callback
    /// even in deferred mode. The clone itself is structural, so it lands at the
    /// host's flush point via [`CoreCommand::CloneRecursiveInto`], deep-copying
    /// heap-owning script state through each column's clone thunk. The returned
    /// entity is stable: the clone materializes onto
    /// that exact id.
    ///
    /// # Declared-access scripts: designed violation
    ///
    /// This is the **one** operation with no sound declared form. Reserving an
    /// entity genuinely mutates the allocator (`free_list` / `entities` /
    /// `alive_count`) - it is neither atomic nor lock-free - so a concurrent
    /// declared node reading the allocator for liveness would race it. Widening
    /// the node to an allocator *write* would serialize it against every other
    /// declared node, collapsing the parallelism the declared path exists for;
    /// deferring the reservation would break the "usable id this frame" contract
    /// this method guarantees. So a declared script that calls `instantiate`
    /// raises the designed structural violation ([`INSTANTIATE_GUIDANCE`]),
    /// pointing the author at a world-exclusive callback or at making the script
    /// exclusive.
    pub fn instantiate(&mut self, prototype: Entity) -> Result<Entity, StatusCode> {
        // Declared arm: a designed violation with actionable guidance. Raised
        // before any allocator touch, so nothing is half-done.
        if let Some(view) = self.declared_view() {
            view.structural_violation("instantiate", INSTANTIATE_GUIDANCE);
        }
        // Exclusive callback dispatch keeps the world structurally stable until
        // deferred commands flush after the callback, so the preflight sees the
        // prototype it will clone.
        let status = self
            .seams()
            .commands()
            .preflight_recursive_clone(self.world_ref(), prototype);
        if status != StatusCode::Ok {
            return Err(status);
        }
        // The exclusive context owns entity-allocator access.
        let root = self.world_access().reserve_entity();
        self.enqueue(|seam| (seam.clone_recursive_into)(prototype, root));
        Ok(root)
    }

    /// Move `node` under `parent`, or make it a root when `parent` is `None`.
    ///
    /// Deferred like every command here; the apply arm validates the edge
    /// before wiring it, so a cycle or a 2D node under a 3D parent (or the
    /// reverse) wires nothing. [`ReparentMode::KeepWorldPose`] reads the world
    /// pose at the flush, after every command queued ahead of it, and gives
    /// `node` the local pose that keeps it there; a general node has no pose
    /// and reparents plainly, and under a general parent the world pose
    /// becomes the local pose.
    pub fn reparent(&mut self, node: Entity, parent: Option<Entity>, mode: ReparentMode) {
        match (mode, parent) {
            (ReparentMode::KeepLocalPose, Some(parent)) => self.enqueue(|seam| (seam.set_parent)(node, parent)),
            (ReparentMode::KeepLocalPose, None) => self.enqueue(|seam| (seam.remove_parent)(node)),
            (ReparentMode::KeepWorldPose, parent) => {
                self.enqueue(|seam| (seam.reparent_keeping_world_pose)(node, parent))
            }
        }
    }

    /// Set `node`'s local 2D pose without its jump contributing object motion
    /// or physics interpolation.
    ///
    /// Deferred like every command here: the pose lands at the flush barrier,
    /// which refuses a node of another dimension and a teleport after the
    /// render motion snapshot is sealed. A host with no 2D package answers
    /// [`StatusCode::DimensionMismatch`] at once.
    pub fn teleport_2d(&mut self, node: Entity, position: Vec2, rotation: f32, scale: Vec2) -> Result<(), StatusCode> {
        let seam = *self.seams().commands();
        if !seam.is_deferred() {
            panic!("structural commands require a deferred callback scope");
        }
        match (seam.teleport_2d)(node, NodePose2D::new(position.to_script(), rotation, scale.to_script())) {
            StatusCode::Ok => Ok(()),
            status => Err(status),
        }
    }

    /// Set `node`'s local 3D pose without its jump contributing object motion.
    ///
    /// Deferred like every command here: the pose lands at the flush barrier,
    /// which refuses a node of another dimension and a teleport after the
    /// render motion snapshot is sealed. A host with no 3D package answers
    /// [`StatusCode::DimensionMismatch`] at once.
    pub fn teleport_3d(&mut self, node: Entity, position: Vec3, rotation: Quat, scale: Vec3) -> Result<(), StatusCode> {
        let seam = *self.seams().commands();
        if !seam.is_deferred() {
            panic!("structural commands require a deferred callback scope");
        }
        match (seam.teleport_3d)(
            node,
            NodePose3D::new(position.to_script(), rotation.to_script(), scale.to_script()),
        ) {
            StatusCode::Ok => Ok(()),
            status => Err(status),
        }
    }

    /// Destroy `node` and its descendants.
    ///
    /// Mirrors the managed `destroy_runtime_node`: the enqueued
    /// [`CoreCommand::DespawnRecursive`]'s apply arm skips entities already
    /// retiring through managed teardown, and - like every command here - runs
    /// at the callback flush point.
    pub fn destroy(&mut self, node: Entity) {
        self.enqueue(|seam| (seam.destroy)(node));
    }

    /// Destroy `node` and its descendants after `seconds`.
    ///
    /// A positive, finite delay mirrors the managed
    /// `acacia_node_destroy_deferred`: it enqueues one
    /// [`CoreCommand::DespawnRecursiveDelayed`] for `node`, and the subtree is
    /// collected when that command applies at the flush, not at this call. So
    /// children spawned or reparented under `node` earlier in the same callback
    /// get timers too; the despawns fire when the world ticks the timers down.
    /// Any other delay (zero, negative, NaN or infinite) cannot be scheduled, so
    /// it destroys `node` at the callback flush through
    /// [`destroy`](Self::destroy).
    ///
    /// # Declared-access scripts
    ///
    /// Available to a declared script with no extra declaration: the call reads
    /// no component, so it needs no `read(Children)`, and the command applies at
    /// the flush barrier with exclusive world access. Every node in the subtree
    /// gets the same delay in the same frame, so the end-state is identical
    /// across callback access modes.
    pub fn destroy_delayed(&mut self, node: Entity, seconds: f32) {
        // A NaN or infinite timer would never fire, and a non-positive one has
        // nothing to wait for, so those delays take the managed zero-delay
        // branch and destroy at the callback flush.
        if !seconds.is_finite() || seconds <= 0.0 {
            self.destroy(node);
            return;
        }
        // One command for the root: its apply arm collects the subtree at the
        // flush, after every command queued ahead of it.
        self.enqueue(|seam| (seam.destroy_delayed)(node, seconds));
    }

    /// Enable or disable `node`. Deferred like every command here.
    pub fn set_enabled(&mut self, node: Entity, enabled: bool) {
        self.enqueue(|seam| (seam.set_active)(node, enabled));
    }

    /// Toggle this script's ECS enable bit. Exclusive callbacks apply the
    /// change when their component borrow ends; declared callbacks apply it
    /// at the node's flush barrier. `OnEnable` / `OnDisable` fire where the
    /// change lands, before the next script callback runs.
    pub fn set_script_enabled(&mut self, enabled: bool) {
        let entity = self.entity;
        let Some(cid) = self.self_cid.or(self.behavior_owner) else {
            panic!("set_script_enabled is only available inside a script callback dispatch");
        };
        match self.declared_view() {
            // Exclusive arm: wait until the callback releases its borrow.
            None => {
                let mut states = self
                    .native_script_states_mut()
                    .expect("NativeScriptStates must be installed before callback dispatch");
                states.queue_enable(entity, cid, enabled);
            }
            // Declared arm: buffer for the flush barrier (no write access here).
            Some(_) => crate::lifecycle::push_declared_toggle(entity, cid, enabled),
        }
    }

    /// Whether this script's ECS enable bit is set, counting a toggle this
    /// dispatch issued that has not landed yet.
    #[expect(clippy::disallowed_methods, reason = "the script lifecycle owns script enable state")]
    pub fn is_script_enabled(&self) -> bool {
        let entity = self.entity;
        let Some(cid) = self.self_cid.or(self.behavior_owner) else {
            panic!("is_script_enabled is only available inside a script callback dispatch");
        };
        let pending = match self.declared_view() {
            None => self
                .native_script_states()
                .and_then(|states| states.pending_enable(entity, cid)),
            Some(_) => crate::lifecycle::declared_toggle(entity, cid),
        };
        pending.unwrap_or_else(|| self.world_access().world().is_instance_enabled_by_id(entity, cid, 0))
    }

    /// Whether `node` carries an enabled `T` and is active in the hierarchy.
    #[expect(
        clippy::disallowed_methods,
        reason = "`T` resolves to an id by name across script libraries"
    )]
    pub(crate) fn component_is_active<T: acacia_ecs::Component>(&self, node: Entity) -> bool {
        self.resolve::<T>().is_some_and(|cid| {
            let access = self.world_access();
            access.has_component_by_id(node, cid)
                && access.world().is_instance_enabled_by_id(node, cid, 0)
                && access.is_active_in_hierarchy(node)
        })
    }

    /// Toggle a component on a node at the callback or declared-node barrier.
    pub fn set_component_enabled<T: acacia_ecs::Component + acacia_ecs::EnableableComponent>(
        &mut self,
        node: Entity,
        enabled: bool,
    ) -> bool {
        const { assert!(T::ENABLEABLE, "EnableableComponent requires #[component(enableable)]") };
        let Some(cid) = self.resolve::<T>() else {
            return false;
        };
        if !self.world_access().has_component_by_id(node, cid)
            || !self.world_access().world().component_is_enableable(cid)
        {
            return false;
        }
        match self.declared_view() {
            None => self
                .native_script_states_mut()
                .expect("native lifecycle state must be installed before dispatch")
                .queue_enable(node, cid, enabled),
            Some(_) => crate::lifecycle::push_declared_toggle(node, cid, enabled),
        }
        true
    }

    /// Route one structural command through the queue-owning image's
    /// [`CommandSeam`], which every context carries.
    ///
    /// Both the deferred check and the push go through the *same* seam, so a
    /// plugin script asks the host whether the host's scope is open and then
    /// pushes into that same host queue. Reading `script_commands` directly here
    /// would consult the calling image's own thread-local, which is a different
    /// queue in a plugin.
    ///
    /// # Panics
    ///
    /// If no deferred scope is open. Callback dispatch always opens one, so this
    /// is unreachable from a script callback.
    fn enqueue(&mut self, push: impl FnOnce(&CommandSeam)) {
        let seam = *self.seams().commands();
        if !seam.is_deferred() {
            panic!("structural commands require a deferred callback scope");
        }
        push(&seam);
    }
}
