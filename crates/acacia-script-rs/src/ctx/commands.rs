//! Deferred structural commands.
//!
//! Every structural mutation a script requests rides the *same* thread-local
//! command queue the managed C# packets use
//! ([`acacia_scripting_core::script_commands`]); this module never invents a
//! parallel buffer. When dispatch runs in deferred mode
//! ([`script_commands::is_deferred`]) each command is pushed and applied later
//! at the host's flush point; outside deferred mode it is applied immediately
//! through the very same [`apply_core_commands`] arm - so behaviour is
//! identical up to *when* it runs. That is the "conditional deferral" the
//! managed `destroy_runtime_node` has, obtained here for free by routing
//! through the shared apply path.

use acacia_ecs::Entity;
use acacia_scripting_core::script_commands::{self, apply_core_commands, CoreCommand};
use acacia_scripting_core::script_teardown;

use super::{ScriptCtx, INSTANTIATE_GUIDANCE};

impl ScriptCtx {
    /// Instantiate `prototype`: reserve a fresh entity id - returned immediately,
    /// already alive and usable this frame - and enqueue a deep clone of the
    /// prototype's subtree onto it.
    ///
    /// The reservation is a non-structural allocator operation, safe mid-callback
    /// even in deferred mode. The clone itself is structural, so it lands at the
    /// host's flush point via [`CoreCommand::CloneRecursiveInto`], deep-copying
    /// heap-owning script state through each column's clone thunk (the commit-4
    /// clone path). The returned entity is stable: the clone materializes onto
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
    pub fn instantiate(&mut self, prototype: Entity) -> Entity {
        // Declared arm: a designed violation with actionable guidance. Raised
        // before any allocator touch, so nothing is half-done.
        if let Some(view) = self.declared_view() {
            view.structural_violation("instantiate", INSTANTIATE_GUIDANCE);
        }
        let root = self.whole_world_mut("instantiate").reserve_entity();
        self.enqueue(CoreCommand::CloneRecursiveInto {
            source: prototype,
            root,
        });
        root
    }

    /// Reparent `node` under `parent`. Deferred like every command here; the
    /// apply arm validates the edge before wiring it.
    pub fn set_parent(&mut self, node: Entity, parent: Entity) {
        self.enqueue(CoreCommand::SetParent {
            child: node,
            parent,
        });
    }

    /// Destroy `node` and its descendants.
    ///
    /// Mirrors the managed `destroy_runtime_node`: the enqueued
    /// [`CoreCommand::DespawnRecursive`]'s apply arm skips entities already
    /// retiring through managed teardown, and - like every command here - runs
    /// immediately when not in deferred mode or at flush when in it. That is the
    /// same conditional deferral the managed path uses.
    pub fn destroy(&mut self, node: Entity) {
        self.enqueue(CoreCommand::DespawnRecursive(node));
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
    /// immediately; because every node gets the same delay in the same frame, the
    /// end-state is identical to the exclusive arm's immediate registration.
    pub fn destroy_delayed(&mut self, node: Entity, seconds: f32) {
        // A non-positive (or non-finite, e.g. NaN) delay is not schedulable, so
        // it destroys immediately - the managed `<= 0` branch. `NaN > 0.0` is
        // false, so NaN also takes this immediate branch.
        if seconds <= 0.0 {
            self.destroy(node);
            return;
        }
        match self.declared_view() {
            // Exclusive arm: immediate registration (managed FFI parity).
            None => {
                // Mirror the managed early-out: a node already retiring is left
                // alone. (No entity is retiring during a parallel stage window, so
                // the declared arm below need not - and cannot - re-check this.)
                if script_teardown::is_entity_retiring(
                    self.whole_world_ref("destroy_delayed"),
                    node,
                ) {
                    return;
                }
                let world = self.whole_world_mut("destroy_delayed");
                let mut targets = vec![node];
                targets.extend(world.collect_descendants(node));
                for target in targets {
                    world.push_delayed_destroy(target, seconds);
                }
            }
            // Declared arm: capture the subtree now via the gated `Children`
            // reads, then defer one timer per node to the flush barrier.
            Some(_) => {
                let mut targets = vec![node];
                let mut stack = self.children(node);
                while let Some(next) = stack.pop() {
                    targets.push(next);
                    stack.extend(self.children(next));
                }
                for target in targets {
                    self.enqueue(CoreCommand::DespawnDelayed {
                        entity: target,
                        delay_secs: seconds,
                    });
                }
            }
        }
    }

    /// Enable or disable `node`. Deferred like every command here.
    pub fn set_enabled(&mut self, node: Entity, enabled: bool) {
        self.enqueue(CoreCommand::SetActive {
            entity: node,
            active: enabled,
        });
    }

    /// Route one structural command through the shared managed queue: pushed
    /// when dispatch is deferred, applied in place through the identical
    /// [`apply_core_commands`] arm otherwise.
    fn enqueue(&mut self, command: CoreCommand) {
        if script_commands::is_deferred() {
            script_commands::push_command(command);
        } else {
            // Immediate apply happens only outside a deferred window; declared
            // runners always dispatch deferred, so this arm is exclusive-only
            // and panics crudely if ever reached in a declared script.
            apply_core_commands(
                self.whole_world_mut("apply command immediately"),
                vec![command],
            );
        }
    }
}
