//! The particle system component definition.

/// Define a concrete particle system component for one dimension and
/// backend.
///
/// The systems are identical apart from the particle vector type and the
/// backend, so a macro keeps them in lockstep while still producing concrete
/// (non-generic) component types. A component stores its authored fields and
/// an `EmitterCore`; every method forwards to
/// `unstable::component_kit::system`, so its logic is written once.
///
/// The invoking module imports what the component's fields and signatures
/// name: `AssetRef`, `Handle`, `ParticleEffect`, `ParticleSeedMode`,
/// `ParticleFinishedAction`, `ParameterOverrides`, `Value`, `EmitterCore`,
/// `ParticleSystemState`, `ParticleBackend`, `ParticleStopBehavior`, `ParticleEmitParams`,
/// `ParticleSystemComponent` and, for a CPU system, `Particle`,
/// `ParticleDeathEvent` and `ParticleCollisionEvent`.
#[doc(hidden)]
#[macro_export]
macro_rules! define_particle_system {
    (@backend Cpu, $name:ident, $vec:ty, $death:ty, $collision:ty) => {
        impl $name {
            /// The death events of the most recent step (empty unless the
            /// effect publishes death events or releases a sub-emitter on
            /// death). Positions and velocities are in world space.
            pub fn death_events(&self) -> &[$death] {
                $crate::unstable::component_kit::system::death_events(self)
            }

            /// The collision events of the most recent step (empty unless the
            /// effect collides with the world and publishes collisions or
            /// releases a sub-emitter on collision).
            pub fn collision_events(&self) -> &[$collision] {
                $crate::unstable::component_kit::system::collision_events(self)
            }

            /// Append every live particle, in world space, to `out` after
            /// clearing it.
            pub fn read_particles(&self, out: &mut Vec<Particle<$vec>>) {
                out.clear();
                out.extend(self.live_particles());
            }

            /// The live particles, in world space, one at a time: what
            /// [`read_particles`](Self::read_particles) collects, with no
            /// buffer to fill.
            pub fn live_particles(&self) -> impl ExactSizeIterator<Item = Particle<$vec>> + '_ {
                $crate::unstable::component_kit::system::live_particles(self)
            }

            /// Replace the live particles with `particles` (world space),
            /// keeping the first [`max_particles`](Self::max_particles) of
            /// them (the effect's cap when that is `0`), and none before the
            /// effect has loaded. The `i`-th particle written keeps the random
            /// seed of the `i`-th live one, so a read-modify-write that keeps
            /// the order keeps every survivor's per-particle random values;
            /// written colors, sizes and rotations become the particles' start
            /// values, which over-lifetime modifiers keep scaling. Returns how
            /// many were written.
            pub fn write_particles(&mut self, particles: &[Particle<$vec>]) -> u32 {
                self.write_particles_from(particles.iter().copied())
            }

            /// [`write_particles`](Self::write_particles) from an iterator,
            /// so the particles need not be collected first.
            pub fn write_particles_from<I>(&mut self, particles: I) -> u32
            where
                I: IntoIterator<Item = Particle<$vec>>,
                I::IntoIter: ExactSizeIterator,
            {
                $crate::unstable::component_kit::system::write_particles_from(self, particles)
            }
        }
    };
    (@backend Gpu, $name:ident, $vec:ty, $death:ty, $collision:ty) => {};
    (
        $(#[$meta:meta])*
        $name:ident, $vec:ty, $rot:ty, $doc_dim:literal, $backend:ident,
        shadow = $shadow:ident = $shadow_str:literal,
        events = $events:ty, $death:ty, $collision:ty
    ) => {
        /// The authored fields, the `#[serde(from)]` source, so
        /// deserialization runs through the same `auto_play` initialization
        /// as every other constructor.
        type $shadow = $crate::unstable::component_kit::AuthoredParticleSystem;

        impl From<$shadow> for $name {
            fn from(authored: $shadow) -> Self {
                Self {
                    seed_mode: authored.seed_mode,
                    simulation_speed: authored.simulation_speed,
                    sorting_order: authored.sorting_order,
                    finished_action: authored.finished_action,
                    parameters: authored.parameters,
                    clock: authored.clock,
                    ..Self::from_authored(
                        authored.effect,
                        authored.seed,
                        authored.max_particles,
                        authored.auto_play,
                    )
                }
            }
        }

        $(#[$meta])*
        #[doc = concat!("A ", $doc_dim, " particle system component.")]
        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize, acacia_ecs::Component)]
        #[component(enableable)]
        // Deserialize routes through the authored fields so `auto_play`
        // decides the starting state. Serialize stays derived (it skips the
        // runtime state).
        #[serde(from = $shadow_str)]
        pub struct $name {
            /// Reference to the effect asset describing this emitter's behavior.
            pub effect: AssetRef<ParticleEffect>,
            /// Deterministic RNG seed. With [`ParticleSeedMode::Fixed`] a given seed
            /// replays identically; [`ParticleSeedMode::Random`] derives each play's
            /// seed from it.
            #[serde(default)]
            pub seed: u64,
            /// Whether every play uses [`seed`](Self::seed) as is or draws a
            /// fresh one.
            #[serde(default)]
            pub seed_mode: ParticleSeedMode,
            /// The most particles this emitter spawns up to. `0` (the
            /// default) takes the cap from the effect's
            /// `lifecycle.max_particles`; any other value overrides it for this
            /// emitter on both backends. Raising it while playing keeps every
            /// live particle; lowering it kills none, and nothing spawns until
            /// fewer are alive.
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
            pub finished_action: ParticleFinishedAction,
            /// This instance's values for the parameters its effect declares.
            /// Set them with [`set_parameter`](Self::set_parameter).
            #[serde(default, skip_serializing_if = "ParameterOverrides::is_empty")]
            pub parameters: ParameterOverrides,

            /// Clock domain driving this emitter (`"game"` by default).
            #[serde(default = "default_clock")]
            clock: $crate::unstable::component_kit::ClockId,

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

            fn clock(&self) -> $crate::unstable::component_kit::ClockId {
                self.clock
            }

            fn set_clock(&mut self, clock: $crate::unstable::component_kit::ClockId) {
                self.clock = clock;
            }

            fn sorting_order(&self) -> i32 {
                self.sorting_order
            }

            fn finished_action(&self) -> ParticleFinishedAction {
                self.finished_action
            }

            fn auto_play(&self) -> bool {
                self.auto_play
            }

            fn apply_authored_fields(&mut self, fields: $crate::unstable::component_kit::ParticleSystemAuthored) {
                self.effect = fields.effect;
                self.seed = fields.seed;
                self.max_particles = fields.max_particles;
                self.sorting_order = fields.sorting_order;
                self.simulation_speed = fields.simulation_speed;
                self.seed_mode = fields.seed_mode;
                self.auto_play = fields.auto_play;
                self.finished_action = fields.finished_action;
            }

            fn parameters(&self) -> &ParameterOverrides {
                &self.parameters
            }

            fn parameters_mut(&mut self) -> &mut ParameterOverrides {
                &mut self.parameters
            }

            fn core(&self) -> &EmitterCore<$vec, $events> {
                &self.core
            }

            fn parts_mut(&mut self) -> (&ParameterOverrides, &mut EmitterCore<$vec, $events>) {
                (&self.parameters, &mut self.core)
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
            /// The single construction chokepoint: `Default`, the serde path
            /// and the FFI conversion all funnel through here.
            pub fn from_authored(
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
                    sorting_order: 0,
                    finished_action: ParticleFinishedAction::None,
                    parameters: ParameterOverrides::new(),
                    clock: $crate::unstable::component_kit::ClockId::GAME,
                    core: $crate::unstable::component_kit::system::new_core(seed, auto_play),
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

            /// Start playing from the beginning (when stopped), resume (when
            /// paused) or start emitting again (when finishing; the live
            /// particles stay). Does nothing while playing.
            pub fn play(&mut self) {
                $crate::unstable::component_kit::system::play(self);
            }

            /// Freeze the emitter, keeping its particles.
            pub fn pause(&mut self) {
                $crate::unstable::component_kit::system::pause(self);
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
                $crate::unstable::component_kit::system::stop_with(self, behavior);
            }

            /// Clear every particle and play again from the beginning. With
            /// `keep_seed` the play replays the previous one's particles; without
            /// it a [`ParticleSeedMode::Random`] emitter draws a new seed.
            pub fn restart(&mut self, keep_seed: bool) {
                $crate::unstable::component_kit::system::restart(self, keep_seed);
            }

            /// Clear all live particles (including every sub-emitter's), any
            /// queued emit and any queued [`simulate`](Self::simulate), without
            /// changing the playback state.
            pub fn clear(&mut self) {
                $crate::unstable::component_kit::system::clear(self);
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
            /// before it.
            pub fn simulate(&mut self, seconds: f32, restart: bool) {
                $crate::unstable::component_kit::system::simulate(self, seconds, restart);
            }

            /// Queue `count` particles for the next simulation step, which
            /// spawns them with the same shape and start values as the
            /// effect's own emission (up to the particle cap). Repeated calls
            /// in one frame add up. A [`Stopped`](ParticleSystemState::Stopped)
            /// emitter runs without emitting of its own and finishes once the
            /// particles die.
            pub fn emit(&mut self, count: u32) {
                $crate::unstable::component_kit::system::emit(self, count);
            }

            /// [`emit`](Self::emit) with `params` overriding the particles'
            /// spawn position, velocity or start values.
            pub fn emit_with(&mut self, count: u32, params: ParticleEmitParams<$vec>) {
                $crate::unstable::component_kit::system::emit_with(self, count, params);
            }

            /// Particles queued by [`emit`](Self::emit) and
            /// [`emit_with`](Self::emit_with) and not yet spawned.
            pub fn pending_emit(&self) -> u32 {
                $crate::unstable::component_kit::system::pending_emit(self)
            }

            /// The current playback state. A non-looping effect finishes on
            /// its own once its emission ended and its last particle died.
            pub fn state(&self) -> ParticleSystemState {
                $crate::unstable::component_kit::system::state(self)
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
                $crate::unstable::component_kit::system::is_emitting(self)
            }

            /// Whether the emitter has anything left: it is not
            /// [`Stopped`](ParticleSystemState::Stopped). A paused emitter is alive.
            pub fn is_alive(&self) -> bool {
                self.state() != ParticleSystemState::Stopped
            }

            /// Number of live particles (sub-emitters' excluded). On the GPU
            /// backend this is the device's count as of its latest readback,
            /// a few frames behind (and zero on the web, which has none).
            pub fn particle_count(&self) -> u32 {
                $crate::unstable::component_kit::system::particle_count(self)
            }

            /// Total live particles across every sub-emitter (the parent's own
            /// [`particle_count`](Self::particle_count) excluded).
            pub fn sub_emitter_particle_count(&self) -> u32 {
                $crate::unstable::component_kit::system::sub_emitter_particle_count(self)
            }

            /// Seconds simulated since playback started (the start delay
            /// included).
            pub fn playback_time(&self) -> f32 {
                $crate::unstable::component_kit::system::playback_time(self)
            }

            /// Override the effect parameter `name` for this instance. The
            /// value must have the declared type; an override the effect does
            /// not declare with that type is ignored with a warning.
            pub fn set_parameter(&mut self, name: &str, value: acacia_value::Value) {
                $crate::unstable::component_kit::system::set_parameter(self, name, value);
            }

            /// The value parameter `name` runs with: this instance's override
            /// when it applies, else the effect's default. `None` when the
            /// effect does not declare `name`, or has not loaded yet.
            pub fn parameter(&self, name: &str) -> Option<acacia_value::Value> {
                $crate::unstable::component_kit::system::parameter(self, name)
            }

            /// Whether the effect declares parameter `name`. `false` until the
            /// effect has loaded.
            pub fn has_parameter(&self, name: &str) -> bool {
                $crate::unstable::component_kit::system::has_parameter(self, name)
            }

            /// Drop this instance's override of `name`, so the effect's
            /// default applies again. Returns whether there was one.
            pub fn reset_parameter(&mut self, name: &str) -> bool {
                $crate::unstable::component_kit::system::reset_parameter(self, name)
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
            pub fn simulate_step(
                &mut self,
                effect: &ParticleEffect,
                dt: f32,
                position: $vec,
                rotation: $rot,
            ) {
                $crate::unstable::component_kit::system::simulate_step(
                    self, effect, dt, position, rotation,
                );
            }
        }

        $crate::define_particle_system!(@backend $backend, $name, $vec, $death, $collision);
    };
}
