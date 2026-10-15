// ---------------------------------------------------------------------------
// Emitter component definitions
// ---------------------------------------------------------------------------

/// The default [`simulation_speed`](ParticleSystem3D::simulation_speed).
const fn default_speed() -> f32 {
    1.0
}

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
            seed_mode: SeedMode,
            #[serde(default)]
            max_particles: u32,
            #[serde(default = "default_true")]
            auto_play: bool,
            #[serde(default = "default_speed")]
            simulation_speed: f32,
            #[serde(default)]
            sorting_order: i32,
            #[serde(default)]
            finished_action: FinishedAction,
            #[serde(default)]
            parameters: ParameterOverrides,
        }

        impl From<$shadow> for $name {
            fn from(shadow: $shadow) -> Self {
                Self {
                    seed_mode: shadow.seed_mode,
                    simulation_speed: shadow.simulation_speed,
                    sorting_order: shadow.sorting_order,
                    finished_action: shadow.finished_action,
                    parameters: shadow.parameters,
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
        // runtime state).
        #[serde(from = $shadow_str)]
        pub struct $name {
            /// Reference to the effect asset describing this emitter's behavior.
            pub effect: AssetRef<ParticleEffect>,
            /// CPU vs GPU simulation backend for this emitter.
            #[serde(default)]
            pub backend: ParticleBackend,
            /// Deterministic RNG seed. With [`SeedMode::Fixed`] a given seed
            /// replays identically; [`SeedMode::Random`] derives each play's
            /// seed from it.
            #[serde(default)]
            pub seed: u64,
            /// Whether every play uses [`seed`](Self::seed) as is or draws a
            /// fresh one.
            #[serde(default)]
            pub seed_mode: SeedMode,
            /// Per-emitter cap on simultaneously live particles. `0` (the
            /// default) takes the cap from the effect's
            /// `lifecycle.max_particles`; any other value overrides it for this
            /// emitter on both backends.
            #[serde(default)]
            pub max_particles: u32,
            /// Whether the emitter begins playing when it spawns.
            #[serde(default = "default_true")]
            pub auto_play: bool,
            /// Multiplies the frame time this emitter simulates: `0.5` runs at
            /// half speed, `2.0` at double, `0.0` freezes it. A negative or
            /// non-finite value counts as `0`.
            #[serde(default = "default_speed")]
            pub simulation_speed: f32,
            /// Where this emitter draws among the others: lower draws first,
            /// so a higher order shows on top. Camera-distance sorting only
            /// applies between emitters of the same order.
            #[serde(default)]
            pub sorting_order: i32,
            /// What happens to the emitter's node when the emitter finishes.
            #[serde(default)]
            pub finished_action: FinishedAction,
            /// This instance's values for the parameters its effect declares.
            /// Set them with [`set_parameter`](Self::set_parameter).
            #[serde(default, skip_serializing_if = "ParameterOverrides::is_empty")]
            pub parameters: ParameterOverrides,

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
            /// Build an emitter from its core authored fields; the rest take
            /// their defaults. With `auto_play` it starts
            /// [`Playing`](EmitterState::Playing), otherwise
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
                let mut core = EmitterCore::new(auto_play);
                core.random_seed = draw_random_seed(seed);
                Self {
                    effect,
                    backend,
                    seed,
                    seed_mode: SeedMode::Fixed,
                    max_particles,
                    auto_play,
                    simulation_speed: default_speed(),
                    sorting_order: 0,
                    finished_action: FinishedAction::None,
                    parameters: ParameterOverrides::new(),
                    core,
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

            /// The seed this play runs with: [`seed`](Self::seed) for
            /// [`SeedMode::Fixed`], the play's drawn seed for
            /// [`SeedMode::Random`].
            pub(crate) fn active_seed(&self) -> u64 {
                match self.seed_mode {
                    SeedMode::Fixed => self.seed,
                    SeedMode::Random => self.core.random_seed,
                }
            }

            /// Draw the seed a [`SeedMode::Random`] emitter's next play uses.
            fn reseed(&mut self) {
                self.core.random_seed = draw_random_seed(self.seed);
            }

            /// `dt` scaled by [`simulation_speed`](Self::simulation_speed).
            pub(crate) fn scaled_dt(&self, dt: f32) -> f32 {
                let speed = self.simulation_speed;
                if speed.is_finite() && speed > 0.0 {
                    dt * speed
                } else {
                    0.0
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

            /// The live particle buffer, in storage space (the emitter's
            /// frame for a local-space effect).
            #[allow(dead_code)]
            pub(crate) fn particles(&self) -> &ParticleBuffer<$vec> {
                &self.core.particles
            }

            /// Mutable access to the live particle buffer.
            #[allow(dead_code)]
            pub(crate) fn particles_mut(&mut self) -> &mut ParticleBuffer<$vec> {
                &mut self.core.particles
            }

            /// Take the finished flag the last step set, if any.
            pub(crate) fn take_finished(&mut self) -> bool {
                std::mem::take(&mut self.core.finished)
            }
        }

        define_emitter_controls!($name, $vec);
    };
}
