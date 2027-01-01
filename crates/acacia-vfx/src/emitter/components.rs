//! The particle system component definition.

/// Define a concrete particle system component for one dimension and
/// backend.
///
/// The systems are identical apart from the particle vector type and the
/// backend, so a macro keeps them in lockstep while still producing concrete
/// (non-generic) component types. A component stores its authored fields and
/// an `EmitterCore`; every method forwards to
/// `engine::component_kit::system`, so its logic is written once.
///
/// The invoking module imports what the component's fields and signatures
/// name: `AssetRef`, `Handle`, `ParticleEffect`, `ParticleSeedMode`,
/// `ParticleFinishedAction`, `ParticleParameterOverrides`, `ParticleParameters`,
/// `ParticleParametersMut`, `EmitterCore`, `ParticleSystemState`,
/// `ParticleBackend`, `ParticleStopBehavior`, `ParticleEmitParams`,
/// `ParticleSystemComponent` and, for a CPU system, `Particle`.
#[doc(hidden)]
#[macro_export]
macro_rules! define_particle_system {
    (@backend Cpu, $name:ident, $vec:ty, $rot:ty, $spin:ty) => {
        impl $name {
            /// The live particles, in world space, one at a time.
            pub fn particles(&self) -> impl ExactSizeIterator<Item = Particle<$vec, $rot, $spin>> + '_ {
                $crate::engine::component_kit::system::particles(self)
            }

            /// Clear `out` and fill it with every live particle, in world
            /// space. Returns the live count.
            pub fn particles_into(&self, out: &mut Vec<Particle<$vec, $rot, $spin>>) -> usize {
                out.clear();
                out.extend(self.particles());
                out.len()
            }

            /// Replace the live particles with `particles` (world space),
            /// keeping the first [`max_particles`](Self::max_particles) of
            /// them (the effect's cap when that is `0`), and none before the
            /// effect has loaded. The `i`-th particle written keeps the random
            /// seed of the `i`-th live one, so a read-modify-write that keeps
            /// the order keeps every survivor's per-particle random values;
            /// written colors, sizes and rotations become the particles' start
            /// values, which over-lifetime modifiers keep scaling. Returns how
            /// many were written. Refuses them all when one holds a value that
            /// is not finite, or a negative age, lifetime or size.
            pub fn set_particles(
                &mut self,
                particles: &[Particle<$vec, $rot, $spin>],
            ) -> Result<u32, $crate::ParticleSystemError> {
                self.set_particles_from(particles.iter().copied())
            }

            /// [`set_particles`](Self::set_particles) from an iterator,
            /// so the particles need not be collected first. It runs twice:
            /// every particle is checked before one is written.
            pub fn set_particles_from<I>(&mut self, particles: I) -> Result<u32, $crate::ParticleSystemError>
            where
                I: IntoIterator<Item = Particle<$vec, $rot, $spin>>,
                I::IntoIter: ExactSizeIterator + Clone,
            {
                $crate::engine::component_kit::system::set_particles_from(self, particles)
            }
        }
    };
    (@backend Gpu, $name:ident, $vec:ty, $rot:ty, $spin:ty) => {};
    (
        $(#[$meta:meta])*
        $name:ident, $vec:ty, $rot:ty, $spin:ty, $doc_dim:literal, $backend:ident,
        events = $events:ty
    ) => {
        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let authored = $crate::engine::component_kit::AuthoredParticleSystem::deserialize(deserializer)?;
                Ok(Self {
                    seed_mode: authored.seed_mode,
                    simulation_speed: authored.simulation_speed,
                    sort_layer: authored.sort_layer,
                    sort_order: authored.sort_order,
                    finished_action: authored.finished_action,
                    parameter_overrides: authored.parameters,
                    clock: authored.clock,
                    ..Self::from_authored(
                        authored.effect,
                        authored.seed,
                        authored.max_particles,
                        authored.auto_play,
                    )
                })
            }
        }

        $(#[$meta])*
        #[doc = concat!("A ", $doc_dim, " particle system component.")]
        #[derive(Debug, Clone, serde::Serialize, acacia_ecs::Component)]
        #[component(enableable)]
        pub struct $name {
            /// Reference to the effect asset describing this emitter's behavior.
            effect: AssetRef<ParticleEffect>,
            /// Deterministic RNG seed. With [`ParticleSeedMode::Fixed`] a given seed
            /// replays identically; [`ParticleSeedMode::Random`] derives each play's
            /// seed from it.
            #[serde(default)]
            seed: u64,
            /// Whether every play uses [`seed`](Self::seed) as is or draws a
            /// fresh one.
            #[serde(default)]
            seed_mode: ParticleSeedMode,
            /// The most particles this emitter spawns up to. `0` (the
            /// default) takes the cap from the effect's
            /// `lifecycle.max_particles`; any other value overrides it for this
            /// emitter on both backends. Raising it while playing keeps every
            /// live particle; lowering it kills none, and nothing spawns until
            /// fewer are alive.
            #[serde(default)]
            max_particles: u32,
            /// Whether the emitter begins playing when it spawns.
            #[serde(default = "default_true")]
            auto_play: bool,
            /// Multiplies the frame time this emitter simulates: `0.5` runs at
            /// half speed, `2.0` at double, `0.0` freezes it.
            #[serde(default = "default_speed")]
            simulation_speed: f32,
            /// The sort layer this emitter draws in among the others: a
            /// lower layer draws first.
            #[serde(default)]
            sort_layer: acacia_app::SortLayer,
            /// Where this emitter draws within its sort layer: a lower order
            /// draws first, so a higher order shows on top. Camera-distance
            /// sorting only applies between emitters of the same layer and
            /// order.
            #[serde(default)]
            sort_order: acacia_app::SortOrder,
            /// What happens to the emitter's node when the emitter finishes.
            #[serde(default)]
            finished_action: ParticleFinishedAction,
            /// This instance's stored overrides for the parameters its effect
            /// declares. Read and update running values through
            /// [`parameters`](Self::parameters) and
            /// [`parameters_mut`](Self::parameters_mut).
            #[serde(
                rename = "parameters",
                default,
                skip_serializing_if = "ParticleParameterOverrides::is_empty"
            )]
            parameter_overrides: ParticleParameterOverrides,

            /// The clock that drives this emitter.
            #[serde(default = "default_clock")]
            clock: $crate::engine::component_kit::ClockId,

            /// Particles, timeline and events (runtime-only).
            #[serde(skip)]
            core: EmitterCore<$vec, $events>,
        }

        impl Default for $name {
            fn default() -> Self {
                Self::from_authored(AssetRef::nil(), 0, 0, true)
            }
        }

        impl ParticleSystemComponent for $name {
            type Vec = $vec;
            type Events = $events;
            const BACKEND: ParticleBackend = ParticleBackend::$backend;

            fn effect_ref(&self) -> AssetRef<ParticleEffect> {
                self.effect
            }

            fn authored_seed(&self) -> u64 {
                self.seed
            }

            fn seed_mode(&self) -> ParticleSeedMode {
                self.seed_mode
            }

            fn max_particles(&self) -> u32 {
                self.max_particles
            }

            fn simulation_speed(&self) -> f32 {
                self.simulation_speed
            }

            fn clock(&self) -> $crate::engine::component_kit::ClockId {
                self.clock
            }

            fn set_clock(&mut self, clock: $crate::engine::component_kit::ClockId) {
                self.clock = clock;
            }

            fn sort_layer(&self) -> acacia_app::SortLayer {
                self.sort_layer
            }

            fn sort_order(&self) -> acacia_app::SortOrder {
                self.sort_order
            }

            fn finished_action(&self) -> ParticleFinishedAction {
                self.finished_action
            }

            fn auto_play(&self) -> bool {
                self.auto_play
            }

            fn apply_authored_fields(&mut self, fields: $crate::engine::component_kit::ParticleSystemAuthored) {
                self.effect = fields.effect;
                self.seed = fields.seed;
                self.max_particles = fields.max_particles;
                self.sort_layer = fields.sort_layer;
                self.sort_order = fields.sort_order;
                self.simulation_speed = fields.simulation_speed;
                self.seed_mode = fields.seed_mode;
                self.auto_play = fields.auto_play;
                self.finished_action = fields.finished_action;
            }

            fn parameter_overrides(&self) -> &ParticleParameterOverrides {
                &self.parameter_overrides
            }

            fn parameter_overrides_mut(&mut self) -> &mut ParticleParameterOverrides {
                &mut self.parameter_overrides
            }

            fn core(&self) -> &EmitterCore<$vec, $events> {
                &self.core
            }

            fn parts_mut(&mut self) -> (&mut ParticleParameterOverrides, &mut EmitterCore<$vec, $events>) {
                (&mut self.parameter_overrides, &mut self.core)
            }
        }

        impl $name {
            /// The backend this system simulates on.
            pub const BACKEND: ParticleBackend = ParticleBackend::$backend;

            /// Build an emitter from its core authored fields; the rest take
            /// their defaults. With `auto_play` it starts
            /// [`Playing`](ParticleSystemState::Playing), otherwise
            /// [`Stopped`](ParticleSystemState::Stopped).
            ///
            /// The single construction chokepoint: `Default` and the serde path
            /// both funnel through here.
            fn from_authored(
                effect: AssetRef<ParticleEffect>,
                seed: u64,
                max_particles: u32,
                auto_play: bool,
            ) -> Self {
                Self {
                    effect,
                    seed,
                    seed_mode: ParticleSeedMode::Fixed,
                    max_particles,
                    auto_play,
                    simulation_speed: 1.0,
                    sort_layer: acacia_app::SortLayer::new(0),
                    sort_order: acacia_app::SortOrder::new(0),
                    finished_action: ParticleFinishedAction::None,
                    parameter_overrides: ParticleParameterOverrides::new(),
                    clock: $crate::engine::component_kit::ClockId::GAME,
                    core: $crate::engine::component_kit::system::new_core(seed, auto_play),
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

            pub fn effect(&self) -> AssetRef<ParticleEffect> {
                self.effect
            }

            pub fn set_effect(&mut self, effect: AssetRef<ParticleEffect>) {
                self.effect = effect;
            }

            pub fn with_effect(mut self, effect: AssetRef<ParticleEffect>) -> Self {
                self.effect = effect;
                self
            }

            pub fn seed(&self) -> u64 {
                self.seed
            }

            pub fn set_seed(&mut self, seed: u64) {
                self.seed = seed;
            }

            pub fn with_seed(mut self, seed: u64) -> Self {
                self.seed = seed;
                self
            }

            pub fn seed_mode(&self) -> ParticleSeedMode {
                self.seed_mode
            }

            pub fn set_seed_mode(&mut self, seed_mode: ParticleSeedMode) {
                self.seed_mode = seed_mode;
            }

            pub fn with_seed_mode(mut self, seed_mode: ParticleSeedMode) -> Self {
                self.seed_mode = seed_mode;
                self
            }

            pub fn max_particles(&self) -> u32 {
                self.max_particles
            }

            pub fn set_max_particles(&mut self, max_particles: u32) {
                self.max_particles = max_particles;
            }

            pub fn with_max_particles(mut self, max_particles: u32) -> Self {
                self.max_particles = max_particles;
                self
            }

            pub fn auto_play(&self) -> bool {
                self.auto_play
            }

            pub fn set_auto_play(&mut self, auto_play: bool) {
                self.auto_play = auto_play;
            }

            /// Set whether the emitter begins playing when it spawns: a new
            /// one starts [`Playing`](ParticleSystemState::Playing) with
            /// `auto_play` and [`Stopped`](ParticleSystemState::Stopped)
            /// without.
            pub fn with_auto_play(mut self, auto_play: bool) -> Self {
                self.auto_play = auto_play;
                self.core = $crate::engine::component_kit::system::new_core(self.seed, auto_play);
                self
            }

            pub fn simulation_speed(&self) -> f32 {
                self.simulation_speed
            }

            /// Refuses a speed that is negative or not finite.
            pub fn set_simulation_speed(
                &mut self,
                simulation_speed: f32,
            ) -> Result<(), $crate::ParticleSystemError> {
                $crate::engine::component_kit::system::check_simulation_speed(simulation_speed)?;
                self.simulation_speed = simulation_speed;
                Ok(())
            }

            /// Refuses a speed that is negative or not finite.
            pub fn with_simulation_speed(
                mut self,
                simulation_speed: f32,
            ) -> Result<Self, $crate::ParticleSystemError> {
                self.set_simulation_speed(simulation_speed)?;
                Ok(self)
            }

            pub fn sort_layer(&self) -> acacia_app::SortLayer {
                self.sort_layer
            }

            pub fn set_sort_layer(&mut self, sort_layer: acacia_app::SortLayer) {
                self.sort_layer = sort_layer;
            }

            pub fn with_sort_layer(mut self, sort_layer: acacia_app::SortLayer) -> Self {
                self.sort_layer = sort_layer;
                self
            }

            pub fn sort_order(&self) -> acacia_app::SortOrder {
                self.sort_order
            }

            pub fn set_sort_order(&mut self, sort_order: acacia_app::SortOrder) {
                self.sort_order = sort_order;
            }

            pub fn with_sort_order(mut self, sort_order: acacia_app::SortOrder) -> Self {
                self.sort_order = sort_order;
                self
            }

            /// The clock that drives this emitter ([`ClockId::GAME`] by
            /// default). The emitter advances by that clock's scaled frame
            /// time, multiplied by [`simulation_speed`](Self::simulation_speed).
            ///
            /// [`ClockId::GAME`]: $crate::engine::component_kit::ClockId::GAME
            pub fn clock(&self) -> $crate::engine::component_kit::ClockId {
                self.clock
            }

            pub fn set_clock(&mut self, clock: $crate::engine::component_kit::ClockId) {
                self.clock = clock;
            }

            pub fn with_clock(mut self, clock: $crate::engine::component_kit::ClockId) -> Self {
                self.clock = clock;
                self
            }

            pub fn finished_action(&self) -> ParticleFinishedAction {
                self.finished_action
            }

            pub fn set_finished_action(&mut self, finished_action: ParticleFinishedAction) {
                self.finished_action = finished_action;
            }

            pub fn with_finished_action(mut self, finished_action: ParticleFinishedAction) -> Self {
                self.finished_action = finished_action;
                self
            }

            /// Start playing from the beginning (when stopped), resume (when
            /// paused) or start emitting again (when finishing; the live
            /// particles stay). Does nothing while playing.
            pub fn play(&mut self) {
                $crate::engine::component_kit::system::play(self);
            }

            /// Freeze the emitter, keeping its particles.
            pub fn pause(&mut self) {
                $crate::engine::component_kit::system::pause(self);
            }

            /// Stop emitting and let the live particles finish their
            /// lifetimes: [`stop_with`](Self::stop_with) and
            /// [`ParticleStopBehavior::StopEmitting`].
            pub fn stop(&mut self) {
                self.stop_with(ParticleStopBehavior::StopEmitting);
            }

            /// Stop emitting, keeping or clearing the live particles as
            /// `behavior` says.
            pub fn stop_with(&mut self, behavior: ParticleStopBehavior) {
                $crate::engine::component_kit::system::stop_with(self, behavior);
            }

            /// Clear every particle and play again from the beginning. With
            /// `keep_seed` the play replays the previous one's particles; without
            /// it a [`ParticleSeedMode::Random`] emitter draws a new seed.
            pub fn restart(&mut self, keep_seed: bool) {
                $crate::engine::component_kit::system::restart(self, keep_seed);
            }

            /// Clear all live particles (including every sub-emitter's), any
            /// queued emit and any queued [`simulate`](Self::simulate), without
            /// changing the playback state.
            pub fn clear(&mut self) {
                $crate::engine::component_kit::system::clear(self);
            }

            /// Advance the emitter by `seconds` at once, in fixed 1/30 s
            /// steps, and leave it paused: the way to start an effect partway
            /// through or to scrub it. With `restart` it first starts over from
            /// the beginning with the same seed; otherwise it continues from
            /// where it is (a stopped emitter starts playing). Events are not
            /// reported for the skipped time and sub-emitters do not advance.
            ///
            /// Runs at the emitter's next update, with its effect. Repeated
            /// calls before then add up; a restart drops the time queued
            /// before it. Refuses a time that is negative or not finite.
            pub fn simulate(&mut self, seconds: f32, restart: bool) -> Result<(), $crate::ParticleSystemError> {
                $crate::engine::component_kit::system::simulate(self, seconds, restart)
            }

            /// Queue `count` particles for the next simulation step, which
            /// spawns them with the same shape and start values as the
            /// effect's own emission (up to the particle cap). Repeated calls
            /// in one frame add up. A [`Stopped`](ParticleSystemState::Stopped)
            /// emitter runs without emitting of its own and finishes once the
            /// particles die.
            pub fn emit(&mut self, count: u32) {
                $crate::engine::component_kit::system::emit(self, count);
            }

            /// [`emit`](Self::emit) with `params` overriding the particles'
            /// spawn position, velocity or start values. Refuses an override
            /// that is not finite, a lifetime that is not above zero and a
            /// negative size.
            pub fn emit_with(
                &mut self,
                count: u32,
                params: ParticleEmitParams<$vec, $rot, $spin>,
            ) -> Result<(), $crate::ParticleSystemError> {
                $crate::engine::component_kit::system::emit_with(self, count, params)
            }

            /// Particles queued by [`emit`](Self::emit) and
            /// [`emit_with`](Self::emit_with) and not yet spawned.
            pub fn pending_emit(&self) -> u32 {
                $crate::engine::component_kit::system::pending_emit(self)
            }

            /// The current playback state. A non-looping effect finishes on
            /// its own once its emission ended and its last particle died.
            pub fn state(&self) -> ParticleSystemState {
                $crate::engine::component_kit::system::state(self)
            }

            /// Whether the emitter is [`Playing`](ParticleSystemState::Playing).
            pub fn is_playing(&self) -> bool {
                self.state() == ParticleSystemState::Playing
            }

            /// Whether the emitter is [`Paused`](ParticleSystemState::Paused).
            pub fn is_paused(&self) -> bool {
                self.state() == ParticleSystemState::Paused
            }

            /// Whether the emitter is [`Stopped`](ParticleSystemState::Stopped).
            pub fn is_stopped(&self) -> bool {
                self.state() == ParticleSystemState::Stopped
            }

            /// Whether the emitter's timeline still releases particles (its
            /// start delay counts). Queued emits do not.
            pub fn is_emitting(&self) -> bool {
                $crate::engine::component_kit::system::is_emitting(self)
            }

            /// Number of live particles (sub-emitters' excluded). On the GPU
            /// backend this is the device's count as of its latest readback,
            /// a few frames behind (and zero on the web, which has none).
            pub fn particle_count(&self) -> u32 {
                $crate::engine::component_kit::system::particle_count(self)
            }

            /// Total live particles across every sub-emitter (the parent's own
            /// [`particle_count`](Self::particle_count) excluded).
            pub fn sub_emitter_particle_count(&self) -> u32 {
                $crate::engine::component_kit::system::sub_emitter_particle_count(self)
            }

            /// Seconds simulated since playback started (the start delay
            /// included).
            pub fn playback_time(&self) -> f32 {
                $crate::engine::component_kit::system::playback_time(self)
            }

            /// Read-only view of this system's effect parameters: each
            /// parameter's valid override when set, otherwise the effect's
            /// default.
            pub fn parameters(&self) -> ParticleParameters<'_> {
                $crate::engine::component_kit::system::parameters(self)
            }

            /// Mutable view of this system's effect parameters.
            pub fn parameters_mut(&mut self) -> ParticleParametersMut<'_> {
                $crate::engine::component_kit::system::parameters_mut(self)
            }

            /// Advance this emitter by `dt` seconds of frame time (scaled by
            /// [`simulation_speed`](Self::simulation_speed)) with the emitter
            /// at `position`, oriented by `rotation`.
            ///
            /// The standalone entry point, for driving an emitter outside the
            /// engine's simulate systems: full level of detail, always in
            /// view, no global budget, no collision, no mesh data (a
            /// `MeshSurface` shape spawns at the origin) and no sub-emitters.
            /// Events it reports name
            /// [`Entity::PLACEHOLDER`](acacia_core::Entity::PLACEHOLDER) as their
            /// emitter. Compiles `effect` on every call; the systems share one
            /// compiled form per asset.
            ///
            /// A GPU system only records the step for the GPU executor,
            /// which runs it in the engine's render systems; standalone, its
            /// particles never simulate.
            ///
            /// Refuses a `dt` that is negative or not finite, a pose that is
            /// not finite and a 3D rotation without length.
            pub fn simulate_step(
                &mut self,
                effect: &ParticleEffect,
                dt: f32,
                position: $vec,
                rotation: $rot,
            ) -> Result<(), $crate::ParticleSystemError> {
                $crate::engine::component_kit::system::simulate_step(
                    self, effect, dt, position, rotation,
                )
            }
        }

        $crate::define_particle_system!(@backend $backend, $name, $vec, $rot, $spin);
    };
}
