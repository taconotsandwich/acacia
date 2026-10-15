// ---------------------------------------------------------------------------
// Emitter controls: playback, emission, parameters, particle access
// ---------------------------------------------------------------------------

/// Generate the script-facing control half of a concrete emitter component.
///
/// Split from `define_emitter!` to keep each file under the source line cap.
macro_rules! define_emitter_controls {
    ($name:ident, $vec:ty) => {
        impl $name {
            /// Start playing from the beginning (when stopped), resume (when
            /// paused) or start emitting again (when finishing; the live
            /// particles stay). Does nothing while playing.
            pub fn play(&mut self) {
                if self.core.playback.run == RunState::Stopped {
                    self.reseed();
                }
                self.core.play();
            }

            /// Freeze the emitter, keeping its particles.
            pub fn pause(&mut self) {
                self.core.pause();
            }

            /// Stop emitting and let the live particles finish their
            /// lifetimes: [`stop_with`](Self::stop_with) and
            /// [`StopBehavior::StopEmitting`].
            pub fn stop(&mut self) {
                self.stop_with(StopBehavior::StopEmitting);
            }

            /// Stop emitting, keeping or clearing the live particles as
            /// `behavior` says.
            pub fn stop_with(&mut self, behavior: StopBehavior) {
                self.core.stop(behavior);
            }

            /// Clear every particle and play again from the beginning. With
            /// `keep_seed` the play replays the previous one's particles; without
            /// it a [`SeedMode::Random`] emitter draws a new seed.
            pub fn restart(&mut self, keep_seed: bool) {
                if !keep_seed {
                    self.reseed();
                }
                self.core.restart();
            }

            /// Clear all live particles (including every sub-emitter's), any
            /// queued emit and any queued [`simulate`](Self::simulate), without
            /// changing the playback state.
            pub fn clear(&mut self) {
                self.core.clear();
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
                if restart {
                    self.core.restart();
                } else if self.core.playback.run == RunState::Stopped {
                    self.reseed();
                    self.core.play();
                }
                self.core.seek(seconds);
            }

            /// Queue `count` particles for the next simulation step, which
            /// spawns them with the same shape and start values as the
            /// effect's own emission (up to the particle cap). Repeated calls
            /// in one frame add up. A [`Stopped`](EmitterState::Stopped)
            /// emitter runs without emitting of its own and finishes once the
            /// particles die.
            pub fn emit(&mut self, count: u32) {
                if self.core.playback.run == RunState::Stopped {
                    self.reseed();
                }
                self.core.emit(count);
            }

            /// [`emit`](Self::emit) with `params` overriding the particles'
            /// spawn position, velocity or start values.
            pub fn emit_with(&mut self, count: u32, params: EmitParams<$vec>) {
                if self.core.playback.run == RunState::Stopped {
                    self.reseed();
                }
                self.core.emit_with(count, params);
            }

            /// Particles queued by [`emit`](Self::emit) and
            /// [`emit_with`](Self::emit_with) and not yet spawned.
            pub fn pending_emit(&self) -> u32 {
                self.core.queued_emits()
            }

            /// The current playback state. A non-looping effect finishes on
            /// its own once its emission ended and its last particle died.
            pub fn state(&self) -> EmitterState {
                self.core.playback.state()
            }

            /// Whether the emitter is [`Playing`](EmitterState::Playing).
            pub fn is_playing(&self) -> bool {
                self.state() == EmitterState::Playing
            }

            /// Whether the emitter is [`Paused`](EmitterState::Paused).
            pub fn is_paused(&self) -> bool {
                self.state() == EmitterState::Paused
            }

            /// Whether the emitter is [`Stopped`](EmitterState::Stopped).
            pub fn is_stopped(&self) -> bool {
                self.state() == EmitterState::Stopped
            }

            /// Whether the emitter's timeline still releases particles (its
            /// start delay counts). Queued emits do not.
            pub fn is_emitting(&self) -> bool {
                self.core.playback.run != RunState::Stopped
                    && (self.core.playback.emitting || self.core.playback.start_pending)
            }

            /// Whether the emitter has anything left: it is not
            /// [`Stopped`](EmitterState::Stopped). A paused emitter is alive.
            pub fn is_alive(&self) -> bool {
                self.state() != EmitterState::Stopped
            }

            /// Number of live particles (sub-emitters' excluded). On the GPU
            /// backend this is the device's count as of its latest readback,
            /// a few frames behind (and zero on the web, which has none).
            pub fn particle_count(&self) -> u32 {
                self.core.live_count()
            }

            /// Seconds simulated since playback started (the start delay
            /// included).
            pub fn playback_time(&self) -> f32 {
                self.core.playback.time
            }

            /// Override the effect parameter `name` for this instance. The
            /// value must have the declared type; an override the effect does
            /// not declare with that type is ignored with a warning.
            pub fn set_parameter(&mut self, name: &str, value: ParameterValue) {
                self.parameters.set(name, value);
                self.core.override_warned = false;
            }

            /// The value parameter `name` runs with: this instance's override
            /// when it applies, else the effect's default. `None` when the
            /// effect does not declare `name`, or has not loaded yet.
            pub fn parameter(&self, name: &str) -> Option<ParameterValue> {
                let decl = self.core.declared.iter().find(|decl| decl.name == name)?;
                Some(
                    self.parameters
                        .get(decl.id())
                        .filter(|value| value.kind() == decl.kind() && value.is_finite())
                        .unwrap_or(decl.default),
                )
            }

            /// Whether the effect declares parameter `name`. `false` until the
            /// effect has loaded.
            pub fn has_parameter(&self, name: &str) -> bool {
                self.core.declared.iter().any(|decl| decl.name == name)
            }

            /// Drop this instance's override of `name`, so the effect's
            /// default applies again. Returns whether there was one.
            pub fn reset_parameter(&mut self, name: &str) -> bool {
                self.parameters.remove(ParameterId::from_name(name))
            }

            /// Append every live particle, in world space, to `out` after
            /// clearing it. Only the CPU backend keeps particles where they
            /// can be read.
            pub fn read_particles(
                &self,
                out: &mut Vec<Particle<$vec>>,
            ) -> Result<(), ParticleAccessError> {
                out.clear();
                if self.effective_backend() == ParticleBackend::Gpu {
                    return Err(ParticleAccessError::GpuBackend);
                }
                self.core.read_particles(out);
                Ok(())
            }

            /// Replace the live particles with `particles` (world space).
            /// Particles that stay alive keep their random seeds; written
            /// colors, sizes and rotations become the particles' start
            /// values, which over-lifetime modifiers keep scaling. Returns
            /// how many were written. Only the CPU backend accepts particles.
            pub fn write_particles(
                &mut self,
                particles: &[Particle<$vec>],
            ) -> Result<u32, ParticleAccessError> {
                if self.effective_backend() == ParticleBackend::Gpu {
                    return Err(ParticleAccessError::GpuBackend);
                }
                let seed = fold_seed(self.active_seed());
                Ok(self.core.write_particles(particles, seed))
            }
        }
    };
}
