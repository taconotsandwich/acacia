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
//! The seam names the five *verbs* rather than forwarding a [`CoreCommand`]:
//! the enum's shape depends on `acacia-scripting-core`'s feature set, which
//! differs between the two images (the host builds it with `managed` and both
//! dimensions, a plugin with neither), so the value cannot cross. The verbs are
//! feature-independent, and the enum is built on the far side of the pointer,
//! in the image that owns the queue.
//!
//! [`ScriptCtx::set_script_enabled`] sits here as the odd one out: it is not a
//! structural mutation but a flip of the instance's own lifecycle bit, so it
//! takes the lifecycle table's own write path rather than the command queue. See
//! its docs for the per-arm timing.

use alloc::vec;

use acacia_ecs::{Entity, World, WorldAccess};
use acacia_scripting_core::script_commands::{self, CoreCommand};
use acacia_scripting_core::StatusCode;

use super::{ScriptCtx, INSTANTIATE_GUIDANCE};

#[cfg(test)]
#[path = "../tests/ctx/commands/mod.rs"]
mod tests;

/// The structural operations a [`ScriptCtx`] issues, as pointers into the image
/// that owns the world and deferred-command queue.
///
/// One is carried by every [`ScriptSeams`](super::ScriptSeams), so a context
/// always has one and a plugin author cannot forget to install it. Its layout
/// and the meaning of each entry are part of the script plugin contract, like
/// the rest of the seams a `ScriptCtx` points at, so changing either bumps
/// [`SCRIPT_ABI_REVISION`](crate::abi::SCRIPT_ABI_REVISION).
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
    /// Enqueue a delayed recursive despawn of `entity` after `delay_secs`.
    destroy_delayed: fn(Entity, f32),
    /// Enqueue a reparent of `child` under `parent`.
    set_parent: fn(Entity, Entity),
    /// Enqueue an activeness flip on `entity`.
    set_active: fn(Entity, bool),
    /// Enqueue a deep clone of `source`'s subtree onto the reserved `root`.
    clone_recursive_into: fn(Entity, Entity),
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
                script_commands::push_command(CoreCommand::DespawnDelayed { entity, delay_secs })
            },
            set_parent: |child, parent| {
                script_commands::push_command(CoreCommand::SetParent { child, parent })
            },
            set_active: |entity, active| {
                script_commands::push_command(CoreCommand::SetActive { entity, active })
            },
            clone_recursive_into: |source, root| {
                script_commands::push_command(CoreCommand::CloneRecursiveInto { source, root })
            },
        }
    }

    /// Whether the owning queue is inside a deferred callback scope.
    pub fn is_deferred(&self) -> bool {
        (self.is_deferred)()
    }

    fn preflight_recursive_clone(&self, world: &World, source: Entity) -> StatusCode {
        (self.preflight_recursive_clone)(world, source)
    }
}

impl Default for CommandSeam {
    fn default() -> Self {
        Self::local()
    }
}

impl ScriptCtx {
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
        let world = self.world_ptr();
        // SAFETY: exclusive callback dispatch keeps the world structurally
        // stable until deferred commands flush after the callback.
        let status = unsafe {
            let world = &*world;
            self.seams()
                .commands()
                .preflight_recursive_clone(world, prototype)
        };
        if status != StatusCode::Ok {
            return Err(status);
        }
        // SAFETY: the exclusive context owns entity-allocator access.
        let root = unsafe {
            let world = &*world;
            WorldAccess::from_shared(world).reserve_entity()
        };
        self.enqueue(|seam| (seam.clone_recursive_into)(prototype, root));
        Ok(root)
    }

    /// Reparent `node` under `parent`. Deferred like every command here; the
    /// apply arm validates the edge before wiring it.
    pub fn set_parent(&mut self, node: Entity, parent: Entity) {
        self.enqueue(|seam| (seam.set_parent)(node, parent));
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

    /// Destroy `node` and its *current* descendants after `seconds`.
    ///
    /// Mirrors the managed `acacia_node_destroy_deferred`: a non-positive (or
    /// non-finite) delay destroys immediately; otherwise the node and the
    /// descendants captured *now* get delayed-destroy timers, and the despawns
    /// fire when the world ticks the timers down.
    ///
    /// # Declared-access scripts
    ///
    /// The positive-delay path is fully available to a declared script. The
    /// subtree is captured *now* through the gated `Children` reads (the same
    /// pre-pass hierarchy the exclusive arm sees, since every reparent in this
    /// pass is itself deferred), so a declared script must declare
    /// `read(Children)` - else the capture raises the designed violation naming
    /// `Children`. Each captured node's timer is then registered through a
    /// deferred [`CoreCommand::DespawnDelayed`] at the flush barrier instead of
    /// at the callback flush barrier; because every node gets the same delay in
    /// the same frame, the end-state is identical across callback access modes.
    pub fn destroy_delayed(&mut self, node: Entity, seconds: f32) {
        // A non-positive (or non-finite, e.g. NaN) delay is not schedulable, so
        // it destroys immediately - the managed `<= 0` branch. `NaN > 0.0` is
        // false, so NaN also takes this immediate branch.
        if seconds <= 0.0 {
            self.destroy(node);
            return;
        }
        let mut targets = vec![node];
        let mut stack = self.children(node);
        while let Some(next) = stack.pop() {
            targets.push(next);
            stack.extend(self.children(next));
        }
        for target in targets {
            self.enqueue(|seam| (seam.destroy_delayed)(target, seconds));
        }
    }

    /// Enable or disable `node`. Deferred like every command here.
    pub fn set_enabled(&mut self, node: Entity, enabled: bool) {
        self.enqueue(|seam| (seam.set_active)(node, enabled));
    }

    /// Enable or disable **this script instance** - the mirror of the managed
    /// `Script.enabled`, and a different axis from
    /// [`set_enabled`](Self::set_enabled), which switches whole-*node* activeness.
    /// The stage runners gate every callback on `enabled && node active`, so a
    /// disabled instance stops ticking while its node, and its node's other
    /// scripts, carry on.
    ///
    /// Self-targeting by construction: a native script holds no reference to
    /// another instance's attachment, so there is no cross-script form to offer.
    ///
    /// The bit lands at different moments per arm, and the callback it implies at
    /// the same moment in both:
    ///
    /// - **Exclusive arm** - written into [`NativeScriptStates`](crate::lifecycle)
    ///   immediately, matching the managed FFI setter's synchronous storage flip.
    ///   This deliberately bypasses the deferred command queue: a lifecycle bit is
    ///   not a structural mutation (it moves no row and invalidates no pointer),
    ///   so deferring it would buy nothing and cost same-pass observability.
    /// - **Declared arm** - buffered on the worker's toggle queue and applied at
    ///   the node's flush barrier, because a declared node has no write path to
    ///   that resource. A declared script therefore does not observe its own
    ///   toggle until the next pass.
    ///
    /// The implied `OnEnable` / `OnDisable` fires in neither arm here: both defer
    /// it to the next update pass's transition sub-pass, which diffs the effective
    /// gate against the recorded one (see [`crate::runners`]).
    ///
    /// # Panics
    ///
    /// If called on a context that was not built for a script dispatch (so no
    /// instance is named) - unreachable from a script callback.
    pub fn set_script_enabled(&mut self, enabled: bool) {
        let entity = self.entity;
        let Some(cid) = self.self_cid else {
            panic!("set_script_enabled is only available inside a script callback dispatch");
        };
        match self.declared_view() {
            // Exclusive arm: flip the shared table in place.
            None => {
                let mut states = self
                    .native_script_states_mut()
                    .expect("NativeScriptStates must be installed before callback dispatch");
                states.set_enabled(entity, cid, enabled);
            }
            // Declared arm: buffer for the flush barrier (no write access here).
            Some(_) => crate::lifecycle::push_declared_toggle(entity, cid, enabled),
        }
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
