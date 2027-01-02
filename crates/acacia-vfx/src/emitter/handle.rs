//! The handle over a particle system of either backend.

/// Define the handle over one dimension's CPU or GPU particle system: an
/// enum of a mutable borrow of either component.
///
/// Each method forwards to the component's own method of the same name, so
/// the handle reads and drives a system without the caller matching on its
/// backend. Only what both backends share is on the handle; the CPU
/// system's particle access stays on [`Cpu`](#variant.Cpu).
///
/// The invoking module imports what the signatures name: `AssetRef`,
/// `ParticleBackend`, `ParticleEffect`, `ParticleEmitParams`,
/// `ParticleFinishedAction`, `ParticleParameters`, `ParticleParametersMut`,
/// `ParticleSeedMode`, `ParticleStopBehavior` and `ParticleSystemState`.
#[doc(hidden)]
#[macro_export]
macro_rules! define_particle_system_handle {
    (@forward $this:expr, $method:ident($($arg:expr),*)) => {
        match $this {
            Self::Cpu(system) => system.$method($($arg),*),
            Self::Gpu(system) => system.$method($($arg),*),
        }
    };
    (
        $(#[$meta:meta])*
        $name:ident, $cpu:ident, $gpu:ident, $vec:ty, $rot:ty, $spin:ty, $doc_dim:literal
    ) => {
        $(#[$meta])*
        #[doc = concat!("A ", $doc_dim, " particle system of either backend.")]
        #[derive(Debug)]
        #[non_exhaustive]
        pub enum $name<'a> {
            /// A system that simulates on the CPU.
            Cpu(&'a mut $cpu),
            /// A system that simulates on the GPU.
            Gpu(&'a mut $gpu),
        }

        impl<'a> From<&'a mut $cpu> for $name<'a> {
            fn from(system: &'a mut $cpu) -> Self {
                Self::Cpu(system)
            }
        }

        impl<'a> From<&'a mut $gpu> for $name<'a> {
            fn from(system: &'a mut $gpu) -> Self {
                Self::Gpu(system)
            }
        }

        impl $name<'_> {
            /// The backend the system simulates on.
            pub fn backend(&self) -> ParticleBackend {
                match self {
                    Self::Cpu(_) => $cpu::BACKEND,
                    Self::Gpu(_) => $gpu::BACKEND,
                }
            }

            /// The effect the system plays.
            pub fn effect(&self) -> AssetRef<ParticleEffect> {
                $crate::define_particle_system_handle!(@forward self, effect())
            }

            /// Play `effect` from now on.
            pub fn set_effect(&mut self, effect: AssetRef<ParticleEffect>) {
                $crate::define_particle_system_handle!(@forward self, set_effect(effect))
            }

            /// The system's random seed.
            pub fn seed(&self) -> u64 {
                $crate::define_particle_system_handle!(@forward self, seed())
            }

            /// Set the system's random seed.
            pub fn set_seed(&mut self, seed: u64) {
                $crate::define_particle_system_handle!(@forward self, set_seed(seed))
            }

            /// Whether every play uses the seed as is or draws a fresh one.
            pub fn seed_mode(&self) -> ParticleSeedMode {
                $crate::define_particle_system_handle!(@forward self, seed_mode())
            }

            /// Set whether every play uses the seed as is or draws a fresh one.
            pub fn set_seed_mode(&mut self, seed_mode: ParticleSeedMode) {
                $crate::define_particle_system_handle!(@forward self, set_seed_mode(seed_mode))
            }

            /// The most particles the system spawns up to; `0` takes the
            /// effect's cap.
            pub fn max_particles(&self) -> u32 {
                $crate::define_particle_system_handle!(@forward self, max_particles())
            }

            /// Set the most particles the system spawns up to.
            pub fn set_max_particles(&mut self, max_particles: u32) {
                $crate::define_particle_system_handle!(@forward self, set_max_particles(max_particles))
            }

            /// Whether the system begins playing when it spawns.
            pub fn auto_play(&self) -> bool {
                $crate::define_particle_system_handle!(@forward self, auto_play())
            }

            /// Set whether the system begins playing when it spawns.
            pub fn set_auto_play(&mut self, auto_play: bool) {
                $crate::define_particle_system_handle!(@forward self, set_auto_play(auto_play))
            }

            /// What the system's frame time is multiplied by.
            pub fn simulation_speed(&self) -> f32 {
                $crate::define_particle_system_handle!(@forward self, simulation_speed())
            }

            /// Set what the system's frame time is multiplied by. Refuses a speed
            /// that is negative or not finite.
            pub fn set_simulation_speed(&mut self, simulation_speed: f32) -> Result<(), $crate::ParticleSystemError> {
                $crate::define_particle_system_handle!(@forward self, set_simulation_speed(simulation_speed))
            }

            /// The sort layer the system draws in: a lower layer draws first.
            pub fn sort_layer(&self) -> acacia_app::SortLayer {
                $crate::define_particle_system_handle!(@forward self, sort_layer())
            }

            /// Set the sort layer the system draws in.
            pub fn set_sort_layer(&mut self, sort_layer: acacia_app::SortLayer) {
                $crate::define_particle_system_handle!(@forward self, set_sort_layer(sort_layer))
            }

            /// Where the system draws within its sort layer: lower draws first.
            pub fn sort_order(&self) -> acacia_app::SortOrder {
                $crate::define_particle_system_handle!(@forward self, sort_order())
            }

            /// Set where the system draws within its sort layer.
            pub fn set_sort_order(&mut self, sort_order: acacia_app::SortOrder) {
                $crate::define_particle_system_handle!(@forward self, set_sort_order(sort_order))
            }

            /// The clock that drives the system.
            pub fn clock(&self) -> $crate::engine::component_kit::ClockId {
                $crate::define_particle_system_handle!(@forward self, clock())
            }

            /// Drive the system by `clock` from now on.
            pub fn set_clock(&mut self, clock: $crate::engine::component_kit::ClockId) {
                $crate::define_particle_system_handle!(@forward self, set_clock(clock))
            }

            /// What happens to the system's node when the system finishes.
            pub fn finished_action(&self) -> ParticleFinishedAction {
                $crate::define_particle_system_handle!(@forward self, finished_action())
            }

            /// Set what happens to the system's node when the system finishes.
            pub fn set_finished_action(&mut self, finished_action: ParticleFinishedAction) {
                $crate::define_particle_system_handle!(@forward self, set_finished_action(finished_action))
            }

            /// The current playback state.
            pub fn state(&self) -> ParticleSystemState {
                $crate::define_particle_system_handle!(@forward self, state())
            }

            /// Whether the system is [`Playing`](ParticleSystemState::Playing).
            pub fn is_playing(&self) -> bool {
                $crate::define_particle_system_handle!(@forward self, is_playing())
            }

            /// Whether the system is [`Paused`](ParticleSystemState::Paused).
            pub fn is_paused(&self) -> bool {
                $crate::define_particle_system_handle!(@forward self, is_paused())
            }

            /// Whether the system is [`Stopped`](ParticleSystemState::Stopped).
            pub fn is_stopped(&self) -> bool {
                $crate::define_particle_system_handle!(@forward self, is_stopped())
            }

            /// Whether the system's timeline still releases particles.
            pub fn is_emitting(&self) -> bool {
                $crate::define_particle_system_handle!(@forward self, is_emitting())
            }

            /// The number of live particles, sub-emitters' excluded.
            pub fn particle_count(&self) -> u32 {
                $crate::define_particle_system_handle!(@forward self, particle_count())
            }

            /// Particles queued by `emit` and `emit_with` and not yet spawned.
            pub fn pending_emit(&self) -> u32 {
                $crate::define_particle_system_handle!(@forward self, pending_emit())
            }

            /// The live particles across every sub-emitter.
            pub fn sub_emitter_particle_count(&self) -> u32 {
                $crate::define_particle_system_handle!(@forward self, sub_emitter_particle_count())
            }

            /// Seconds simulated since playback started.
            pub fn playback_time(&self) -> f32 {
                $crate::define_particle_system_handle!(@forward self, playback_time())
            }

            /// The system's effect parameters.
            pub fn parameters(&self) -> ParticleParameters<'_> {
                $crate::define_particle_system_handle!(@forward self, parameters())
            }

            /// The system's effect parameters, to change.
            pub fn parameters_mut(&mut self) -> ParticleParametersMut<'_> {
                $crate::define_particle_system_handle!(@forward self, parameters_mut())
            }

            /// Start, resume or start emitting again.
            pub fn play(&mut self) {
                $crate::define_particle_system_handle!(@forward self, play())
            }

            /// Freeze the system, keeping its particles.
            pub fn pause(&mut self) {
                $crate::define_particle_system_handle!(@forward self, pause())
            }

            /// Stop emitting and let the live particles finish.
            pub fn stop(&mut self) {
                $crate::define_particle_system_handle!(@forward self, stop())
            }

            /// Stop emitting, keeping or clearing the live particles as
            /// `behavior` says.
            pub fn stop_with(&mut self, behavior: ParticleStopBehavior) {
                $crate::define_particle_system_handle!(@forward self, stop_with(behavior))
            }

            /// Clear every particle and play again from the beginning.
            pub fn restart(&mut self, keep_seed: bool) {
                $crate::define_particle_system_handle!(@forward self, restart(keep_seed))
            }

            /// Clear the live particles, queued emits and queued simulation.
            pub fn clear(&mut self) {
                $crate::define_particle_system_handle!(@forward self, clear())
            }

            /// Advance the system by `seconds` at once and leave it paused. Refuses
            /// a time that is negative or not finite.
            pub fn simulate(&mut self, seconds: f32, restart: bool) -> Result<(), $crate::ParticleSystemError> {
                $crate::define_particle_system_handle!(@forward self, simulate(seconds, restart))
            }

            /// Advance the system now by `delta_time` seconds of frame time with
            /// `effect`, the emitter at `position`, oriented by `rotation`. Refuses
            /// a time or a pose the component refuses.
            pub fn simulate_step(
                &mut self,
                effect: &ParticleEffect,
                delta_time: f32,
                position: $vec,
                rotation: $rot,
            ) -> Result<(), $crate::ParticleSystemError> {
                $crate::define_particle_system_handle!(
                    @forward self, simulate_step(effect, delta_time, position, rotation)
                )
            }

            /// Queue `count` particles for the next simulation step.
            pub fn emit(&mut self, count: u32) {
                $crate::define_particle_system_handle!(@forward self, emit(count))
            }

            /// Queue `count` particles with `params` overriding their spawn
            /// values. Refuses an override that is out of range.
            pub fn emit_with(
                &mut self,
                count: u32,
                params: ParticleEmitParams<$vec, $rot, $spin>,
            ) -> Result<(), $crate::ParticleSystemError> {
                $crate::define_particle_system_handle!(@forward self, emit_with(count, params))
            }
        }
    };
}
