// ---------------------------------------------------------------------------
// Emitter component definitions
// ---------------------------------------------------------------------------

/// Generate a concrete, dimension-specific emitter component.
///
/// The 3D and 2D emitters are identical apart from the particle vector type, so
/// a macro keeps them in lockstep while still producing concrete (non-generic)
/// component types. All runtime state lives in the shared [`EmitterCore`].
macro_rules! define_emitter {
    (
        $(#[$meta:meta])*
        $name:ident, $vec:ty, $doc_dim:literal,
        shadow = $shadow:ident = $shadow_str:literal
    ) => {
        /// Authored (serde-visible) fields of the emitter, used purely as the
        /// `#[serde(from)]` source so deserialization runs through the same
        /// `auto_play` initialization as every other constructor.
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
            #[serde(default)]
            sorting_order: i32,
        }

        impl From<$shadow> for $name {
            fn from(shadow: $shadow) -> Self {
                Self {
                    sorting_order: shadow.sorting_order,
                    ..Self::from_authored(
                        shadow.effect,
                        shadow.backend,
                        shadow.seed,
                        shadow.max_particles,
                        shadow.auto_play,
                    )
                }
            }
        }

        $(#[$meta])*
        #[doc = concat!("A ", $doc_dim, " particle emitter component.")]
        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize, acacia_ecs::Component)]
        // Deserialize routes through the authored-fields shadow so `auto_play`
        // decides the starting state. Serialize stays derived (it skips the
        // runtime state), so the on-disk format is unchanged.
        #[serde(from = $shadow_str)]
        pub struct $name {
            /// Reference to the effect asset describing this emitter's behavior.
            pub effect: AssetRef<ParticleEffect>,
            /// CPU vs GPU simulation backend for this emitter.
            #[serde(default)]
            pub backend: ParticleBackend,
            /// Deterministic RNG seed; a given seed replays identically.
            #[serde(default)]
            pub seed: u64,
            /// Per-emitter cap on simultaneously live particles. `0` (the
            /// default) takes the cap from the effect's
            /// `lifecycle.max_particles`; any other value overrides it for this
            /// emitter on both backends.
            #[serde(default)]
            pub max_particles: u32,
            /// Whether the emitter begins playing when it spawns.
            #[serde(default = "default_true")]
            pub auto_play: bool,
            /// Where this emitter draws among the others: lower draws first,
            /// so a higher order shows on top. Camera-distance sorting only
            /// applies between emitters of the same order.
            #[serde(default)]
            pub sorting_order: i32,

            /// Particles, timeline and events (runtime-only).
            #[serde(skip)]
            core: EmitterCore<$vec>,
        }

        impl acacia_ecs::EnableableComponent for $name {}

        impl Default for $name {
            fn default() -> Self {
                Self::from_authored(AssetRef::nil(), ParticleBackend::Cpu, 0, 0, true)
            }
        }

        impl $name {
            /// Build an emitter from its authored fields. With `auto_play` it
            /// starts [`Playing`](EmitterState::Playing), otherwise
            /// [`Stopped`](EmitterState::Stopped).
            ///
            /// The single construction chokepoint: `Default`, the serde path
            /// and the FFI conversion all funnel through here.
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
                    sorting_order: 0,
                    core: EmitterCore::new(auto_play),
                }
            }

            /// Create an emitter referencing `effect`; other fields take their
            /// [`Default`] values.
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

            /// Start playing (from the beginning when stopped), or resume a
            /// paused emitter.
            pub fn play(&mut self) {
                self.core.play();
            }

            /// Freeze the emitter, keeping its particles.
            pub fn pause(&mut self) {
                self.core.pause();
            }

            /// Stop playing and clear every particle.
            pub fn stop(&mut self) {
                self.core.stop();
            }

            /// Clear every particle and play again from the beginning.
            pub fn restart(&mut self) {
                self.core.restart();
            }

            /// Whether the emitter is playing.
            pub fn is_playing(&self) -> bool {
                self.state() == EmitterState::Playing
            }

            /// Whether the emitter is paused.
            pub fn is_paused(&self) -> bool {
                self.state() == EmitterState::Paused
            }

            /// The current playback state. A non-looping effect stops on its
            /// own once its emission has ended and its last particle died.
            pub fn state(&self) -> EmitterState {
                self.core.playback.state()
            }

            /// The particle cap this emitter runs with: its own
            /// [`max_particles`](Self::max_particles) when non-zero, otherwise
            /// the effect's. The CPU buffer, the CPU render upload and the GPU
            /// slot request all size from this one value.
            pub(crate) fn effective_capacity(&self, effect: &ParticleEffect) -> u32 {
                self.capacity_for(effect.lifecycle.max_particles)
            }

            /// [`effective_capacity`](Self::effective_capacity) for an effect
            /// whose own cap is `effect_max`.
            pub(crate) fn capacity_for(&self, effect_max: u32) -> u32 {
                if self.max_particles == 0 {
                    effect_max
                } else {
                    self.max_particles
                }
            }

            /// The backend this emitter actually runs on: the authored
            /// [`backend`](Self::backend), unless the runtime routed a GPU
            /// emitter to the CPU.
            pub(crate) fn effective_backend(&self) -> ParticleBackend {
                if self.core.cpu_route {
                    ParticleBackend::Cpu
                } else {
                    self.backend
                }
            }

            /// Run this emitter on the CPU from now on without touching the
            /// authored [`backend`](Self::backend). Returns `true` only the
            /// first time, so callers warn once per emitter.
            pub(crate) fn route_to_cpu(&mut self) -> bool {
                !std::mem::replace(&mut self.core.cpu_route, true)
            }

            /// How many times this emitter has been cleared. The GPU backend
            /// compares it with the generation its buffers last matched.
            // Only the 3D GPU backend reads it until the 2D GPU backend lands.
            #[allow(dead_code)]
            pub(crate) fn clear_generation(&self) -> u32 {
                self.core.clear_generation
            }

            /// The shared runtime state.
            #[allow(dead_code)]
            pub(crate) fn core(&self) -> &EmitterCore<$vec> {
                &self.core
            }

            /// Number of live particles.
            pub fn particle_count(&self) -> u32 {
                self.core.particles.count()
            }

            /// Read-only access to the particle buffer. Positions are in world
            /// space, or in the emitter's frame for an effect that simulates
            /// in local space.
            pub fn particles(&self) -> &ParticleBuffer<$vec> {
                &self.core.particles
            }

            /// Mutable access to the particle buffer.
            pub fn particles_mut(&mut self) -> &mut ParticleBuffer<$vec> {
                &mut self.core.particles
            }

            /// Clear all live particles (including every sub-emitter's) and any
            /// queued emit, without changing the playback state.
            pub fn clear(&mut self) {
                self.core.clear();
            }

            /// Queue `count` particles for the next simulation step, which
            /// spawns them with the same shape and start values as the
            /// effect's own emission (up to the particle cap). Repeated calls
            /// in one frame add up. Ignored while
            /// [`Stopped`](EmitterState::Stopped).
            pub fn emit(&mut self, count: u32) {
                self.core.emit(count);
            }

            /// Particles queued by [`emit`](Self::emit) and not yet spawned.
            pub fn pending_emit(&self) -> u32 {
                self.core.pending_emit
            }

            /// Seconds simulated since playback started (the start delay
            /// included).
            pub fn elapsed(&self) -> f32 {
                self.core.playback.time
            }
        }
    };
}
