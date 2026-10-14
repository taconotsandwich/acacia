// ---------------------------------------------------------------------------
// Emitter component definitions
// ---------------------------------------------------------------------------

/// Generate a concrete, dimension-specific emitter component.
///
/// The 3D and 2D emitters are identical apart from the particle vector type, so
/// a macro keeps them in lockstep while still producing concrete (non-generic)
/// component types.
macro_rules! define_emitter {
    (
        $(#[$meta:meta])*
        $name:ident, $vec:ty, $doc_dim:literal,
        shadow = $shadow:ident = $shadow_str:literal
    ) => {
        /// Authored (serde-visible) fields of the emitter, used purely as the
        /// `#[serde(from)]` source so deserialization runs through the same
        /// `auto_play` -> [`EmitterState`] initialization as every other
        /// constructor (the runtime `state` field is `#[serde(skip)]`, so a
        /// derived `Deserialize` would otherwise always reset it to `Playing`
        /// and ignore a deserialized `auto_play = false`).
        #[derive(serde::Deserialize)]
        struct $shadow {
            effect: AssetRef<ParticleEffect>,
            #[serde(default)]
            backend: ParticleBackend,
            #[serde(default)]
            seed: u64,
            #[serde(default)]
            max_particles: u32,
            #[serde(default = "default_true")]
            auto_play: bool,
        }

        impl From<$shadow> for $name {
            fn from(shadow: $shadow) -> Self {
                Self::from_authored(
                    shadow.effect,
                    shadow.backend,
                    shadow.seed,
                    shadow.max_particles,
                    shadow.auto_play,
                )
            }
        }

        $(#[$meta])*
        #[doc = concat!("A ", $doc_dim, " particle emitter component.")]
        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize, acacia_ecs::Component)]
        // Deserialize routes through the authored-fields shadow so `auto_play`
        // initializes `state` (see `$shadow`). Serialize stays derived (it skips
        // the runtime fields), so the on-disk format is unchanged.
        #[serde(from = $shadow_str)]
        pub struct $name {
            /// Reference to the effect asset describing this emitter's behavior.
            ///
            /// Serializable id wrapper; resolve into a live
            /// [`Handle<ParticleEffect>`] via the asset system before reading
            /// effect data.
            pub effect: AssetRef<ParticleEffect>,
            /// CPU vs GPU simulation backend for this emitter.
            #[serde(default)]
            pub backend: ParticleBackend,
            /// Deterministic RNG seed; a given seed replays identically.
            #[serde(default)]
            pub seed: u64,
            /// Per-emitter cap on simultaneously live particles. `0` (the
            /// default) takes the cap from the effect's own `max_particles`;
            /// any other value overrides it for this emitter on both backends.
            #[serde(default)]
            pub max_particles: u32,
            /// Whether the emitter begins [`EmitterState::Playing`] on spawn.
            #[serde(default = "default_true")]
            pub auto_play: bool,

            /// Live particle storage (runtime-only).
            #[serde(skip)]
            particles: ParticleBuffer<$vec>,
            /// Fractional spawn accumulator (runtime-only).
            #[serde(skip)]
            accumulator: f32,
            /// Seconds the emitter has been playing (runtime-only).
            #[serde(skip)]
            elapsed: f32,
            /// Current playback state (runtime-only).
            #[serde(skip)]
            state: EmitterState,
            /// Particles queued by [`emit`](Self::emit) for the next simulate
            /// step to spawn (runtime-only). Drained to zero each step.
            #[serde(skip)]
            pending_emit: u32,
            /// Emitter world position recorded at the end of the previous
            /// simulate step (runtime-only). Used to derive the per-frame
            /// emitter velocity (`(pos - last_pos) / dt`) that drives
            /// inherited-velocity modifiers. `None` until the first step.
            #[serde(skip)]
            last_world_pos: Option<$vec>,
            /// Death events captured during the most recent simulate step
            /// (runtime-only). Populated only when the effect enables death
            /// events; drained by [`take_death_events`](Self::take_death_events)
            /// (the ECS system forwards them to an `EventWriter`).
            #[serde(skip)]
            death_events: Vec<crate::events::ParticleDeathEvent>,
            /// Collision events captured during the most recent simulate step
            /// (runtime-only). Populated only when the effect enables collision
            /// events or authors a `Collision` sub-emitter, and the simulate
            /// system has a collision provider; drained by
            /// [`take_collision_events`](Self::take_collision_events).
            #[serde(skip)]
            collision_events: Vec<crate::events::ParticleCollisionEvent>,
            /// Particles born during the most recent simulate step
            /// (runtime-only). Populated only when the effect authors a `Birth`
            /// sub-emitter; read by
            /// [`simulate_sub_emitters`](Self::simulate_sub_emitters).
            #[serde(skip)]
            births: Vec<crate::sub_emitter::TriggerPoint<$vec>>,
            /// Live particles released by each authored sub-emitter
            /// (runtime-only), kept one-to-one with the effect's
            /// `sub_emitters` list. Never serialized: like the particle buffer,
            /// this is simulation state, not authored data.
            #[serde(skip)]
            sub_emitters: Vec<crate::sub_emitter::SubEmitterState<$vec>>,
            /// Set when the runtime runs a [`Gpu`](ParticleBackend::Gpu)
            /// emitter on the CPU because its effect needs something only the
            /// CPU backend does (runtime-only). The authored
            /// [`backend`](Self::backend) is never rewritten.
            #[serde(skip)]
            cpu_route: bool,
            /// Bumped by every [`clear`](Self::clear) (and so by `stop` and
            /// `restart`), so the GPU backend can tell its device-side
            /// particles are stale and reset them (runtime-only).
            #[serde(skip)]
            clear_generation: u32,
        }

        impl acacia_ecs::EnableableComponent for $name {}

        impl Default for $name {
            fn default() -> Self {
                Self::from_authored(
                    AssetRef::nil(),
                    ParticleBackend::Cpu,
                    0,
                    0,
                    true,
                )
            }
        }

        impl $name {
            /// Build an emitter from its authored fields, deriving the initial
            /// playback [`state`](EmitterState) from `auto_play`
            /// (`true` -> [`Playing`](EmitterState::Playing),
            /// `false` -> [`Stopped`](EmitterState::Stopped)).
            ///
            /// This is the single construction chokepoint: `Default`, the serde
            /// `#[serde(from)]` path, and the FFI `into` conversion all funnel
            /// through here so `auto_play` can never be silently ignored. The
            /// runtime fields (particles, accumulator, elapsed, pending emit,
            /// death events) start empty.
            pub fn from_authored(
                effect: AssetRef<ParticleEffect>,
                backend: ParticleBackend,
                seed: u64,
                max_particles: u32,
                auto_play: bool,
            ) -> Self {
                Self {
                    effect,
                    backend,
                    seed,
                    max_particles,
                    auto_play,
                    particles: ParticleBuffer::default(),
                    accumulator: 0.0,
                    elapsed: 0.0,
                    state: EmitterState::from_auto_play(auto_play),
                    pending_emit: 0,
                    last_world_pos: None,
                    death_events: Vec::new(),
                    collision_events: Vec::new(),
                    births: Vec::new(),
                    sub_emitters: Vec::new(),
                    cpu_route: false,
                    clear_generation: 0,
                }
            }

            /// Create an emitter referencing `effect`.
            ///
            /// The handle's [`AssetId`](acacia_core::AssetId) is recorded as the
            /// effect reference; the handle itself is not stored (it is
            /// runtime-only and re-resolved by the asset system). Other fields
            /// take their [`Default`] values.
            pub fn new(effect: Handle<ParticleEffect>) -> Self {
                Self {
                    effect: AssetRef::new(effect.id()),
                    ..Default::default()
                }
            }

            /// Create an emitter from a serializable [`AssetRef`] reference.
            pub fn from_ref(effect: AssetRef<ParticleEffect>) -> Self {
                Self {
                    effect,
                    ..Default::default()
                }
            }

            /// Transition to [`EmitterState::Playing`].
            pub fn play(&mut self) {
                self.state = EmitterState::Playing;
            }

            /// Transition to [`EmitterState::Paused`], retaining live particles.
            pub fn pause(&mut self) {
                self.state = EmitterState::Paused;
            }

            /// Transition to [`EmitterState::Stopped`] and clear all particles.
            pub fn stop(&mut self) {
                self.state = EmitterState::Stopped;
                self.clear();
            }

            /// Clear particles, reset playback time, and start playing again.
            pub fn restart(&mut self) {
                self.clear();
                self.elapsed = 0.0;
                self.state = EmitterState::Playing;
            }

            /// Whether the emitter is currently playing.
            pub fn is_playing(&self) -> bool {
                self.state == EmitterState::Playing
            }

            /// Whether the emitter is currently paused.
            pub fn is_paused(&self) -> bool {
                self.state == EmitterState::Paused
            }

            /// The current playback state.
            pub fn state(&self) -> EmitterState {
                self.state
            }

            /// The particle cap this emitter runs with: its own
            /// [`max_particles`](Self::max_particles) when non-zero, otherwise
            /// the effect's. The CPU buffer, the CPU render upload, and the GPU
            /// slot request all size from this one value.
            pub(crate) fn effective_capacity(&self, effect: &ParticleEffect) -> u32 {
                if self.max_particles == 0 {
                    effect.max_particles
                } else {
                    self.max_particles
                }
            }

            /// The backend this emitter actually runs on: the authored
            /// [`backend`](Self::backend), unless the runtime routed a GPU
            /// emitter to the CPU (see [`route_to_cpu`](Self::route_to_cpu)).
            pub(crate) fn effective_backend(&self) -> ParticleBackend {
                if self.cpu_route {
                    ParticleBackend::Cpu
                } else {
                    self.backend
                }
            }

            /// Run this emitter on the CPU from now on without touching the
            /// authored [`backend`](Self::backend). Returns `true` only the
            /// first time, so callers warn once per emitter.
            pub(crate) fn route_to_cpu(&mut self) -> bool {
                !std::mem::replace(&mut self.cpu_route, true)
            }

            /// How many times this emitter has been cleared. The GPU backend
            /// compares it with the generation its buffers last matched.
            // Only the 3D GPU backend reads it until the 2D GPU backend lands.
            #[allow(dead_code)]
            pub(crate) fn clear_generation(&self) -> u32 {
                self.clear_generation
            }

            /// Number of live particles.
            pub fn particle_count(&self) -> u32 {
                self.particles.count()
            }

            /// Read-only access to the particle buffer.
            pub fn particles(&self) -> &ParticleBuffer<$vec> {
                &self.particles
            }

            /// Mutable access to the particle buffer (for the simulate unit).
            pub fn particles_mut(&mut self) -> &mut ParticleBuffer<$vec> {
                &mut self.particles
            }

            /// Clear all live particles (including every sub-emitter's released
            /// particles) and reset the spawn accumulator.
            pub fn clear(&mut self) {
                self.clear_generation = self.clear_generation.wrapping_add(1);
                self.particles.clear();
                self.accumulator = 0.0;
                self.pending_emit = 0;
                self.births.clear();
                for sub in &mut self.sub_emitters {
                    sub.clear();
                }
            }

            /// Queue `count` particles to be spawned on the next simulate step.
            ///
            /// This is the script-facing entry point (`emitter.Emit(n)`): the
            /// count is accumulated into a pending counter that the
            /// `ParticleSimulate` system drains, so emission uses the same shape
            /// sampling, speed/lifetime ranges, and seeded RNG as the continuous
            /// spawn rate. Queuing is skipped while [`EmitterState::Stopped`].
            ///
            /// Repeated calls in one frame add up. Nothing spawns here directly
            /// — the next simulate step does the work (and respects the
            /// emitter's particle cap; see [`max_particles`](Self::max_particles)).
            pub fn emit(&mut self, count: u32) {
                if self.state == EmitterState::Stopped {
                    return;
                }
                self.pending_emit = self.pending_emit.saturating_add(count);
            }

            /// Number of particles queued by [`emit`](Self::emit) and not yet
            /// drained by a simulate step.
            pub fn pending_emit(&self) -> u32 {
                self.pending_emit
            }

            /// Seconds the emitter has been playing.
            pub fn elapsed(&self) -> f32 {
                self.elapsed
            }

            /// The fractional spawn accumulator carried between steps.
            pub fn accumulator(&self) -> f32 {
                self.accumulator
            }
        }
    };
}
