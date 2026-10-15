// ---------------------------------------------------------------------------
// Emitter runtime state shared by both dimensions
// ---------------------------------------------------------------------------

/// Per-step scratch arrays, kept to avoid reallocating every frame.
#[derive(Debug, Clone, Default)]
pub(crate) struct StepScratch<V> {
    /// Each particle's normalized age this step.
    pub normalized_age: Vec<f32>,
    /// Each particle's non-accumulating motion offset this step.
    pub offset: Vec<V>,
}

/// Everything an emitter tracks at runtime: its particles, its timeline,
/// and the events its last step produced.
///
/// The 3D and 2D components each embed one and delegate to it, so the
/// lifecycle is written once.
#[derive(Debug, Clone)]
pub(crate) struct EmitterCore<V: SimVec> {
    pub particles: ParticleBuffer<V>,
    pub playback: Playback,
    /// Particles queued by `emit` for the next step.
    pub pending_emit: u32,
    /// Particles queued by `emit_with`, each batch with its overrides.
    pub emit_requests: Vec<EmitRequest<V>>,
    /// Seconds queued by `simulate`, run at the next step.
    pub seek: Option<f32>,
    /// The seed a [`SeedMode::Random`] emitter runs with this play.
    pub random_seed: u64,
    /// The effect's parameters as this instance resolves them.
    pub parameters: Vec<Vec4>,
    /// The parameters the effect declared at the last step.
    pub declared: Arc<[ParameterDecl]>,
    /// Set once an ignored parameter override has been reported, so the
    /// warning is not repeated every frame.
    pub override_warned: bool,
    /// The emitter's transform at its last step (emitter velocity and
    /// distance travelled are measured against it).
    pub transform: Option<EmitterTransform<V>>,
    /// Whether the particles are stored in the emitter's frame.
    pub local: bool,
    pub death_events: Vec<ParticleDeathEvent>,
    pub collision_events: Vec<ParticleCollisionEvent>,
    /// Set by the step that found the emitter finished; taken by the
    /// simulate system, which reports it.
    pub finished: bool,
    /// Seconds a GPU emitter has gone without emitting, which bounds how long
    /// its particles can still live.
    pub idle: f32,
    /// Particles born in the last step, for `Birth` sub-emitters (world
    /// space).
    pub births: Vec<TriggerPoint<V>>,
    /// Live particles of each authored sub-emitter.
    pub sub_emitters: Vec<SubEmitterState<V>>,
    /// Set when the runtime runs a GPU emitter on the CPU.
    pub cpu_route: bool,
    /// Bumped by every clear, so the GPU backend can reset its particles.
    pub clear_generation: u32,
    /// The current step's spawn plan.
    pub batches: Vec<SpawnBatch>,
    pub scratch: StepScratch<V>,
}

impl<V: SimVec> Default for EmitterCore<V> {
    fn default() -> Self {
        Self::new(true)
    }
}

impl<V: SimVec> EmitterCore<V> {
    /// Runtime state for an emitter that starts playing or stays stopped.
    pub(crate) fn new(auto_play: bool) -> Self {
        Self {
            particles: ParticleBuffer::default(),
            playback: Playback::new(auto_play),
            pending_emit: 0,
            emit_requests: Vec::new(),
            seek: None,
            random_seed: 0,
            parameters: Vec::new(),
            declared: Arc::from(Vec::new()),
            override_warned: false,
            transform: None,
            local: false,
            death_events: Vec::new(),
            collision_events: Vec::new(),
            finished: false,
            idle: 0.0,
            births: Vec::new(),
            sub_emitters: Vec::new(),
            cpu_route: false,
            clear_generation: 0,
            batches: Vec::new(),
            scratch: StepScratch::default(),
        }
    }

    pub(crate) fn play(&mut self) {
        self.playback.play();
    }

    pub(crate) fn pause(&mut self) {
        self.playback.pause();
    }

    /// Stop emitting; with [`StopBehavior::StopEmittingAndClear`] also stop
    /// at once and drop every particle.
    pub(crate) fn stop(&mut self, behavior: StopBehavior) {
        match behavior {
            StopBehavior::StopEmitting => self.playback.stop_emitting(),
            StopBehavior::StopEmittingAndClear => {
                self.playback.stop();
                self.clear();
            }
        }
    }

    /// Clear everything and play again from the start.
    pub(crate) fn restart(&mut self) {
        self.stop(StopBehavior::StopEmittingAndClear);
        self.play();
    }

    /// Drop every live particle (sub-emitters' included), queued emit and
    /// queued seek.
    pub(crate) fn clear(&mut self) {
        self.clear_generation = self.clear_generation.wrapping_add(1);
        self.particles.clear();
        self.pending_emit = 0;
        self.emit_requests.clear();
        self.seek = None;
        self.births.clear();
        self.death_events.clear();
        self.collision_events.clear();
        for sub in &mut self.sub_emitters {
            sub.clear();
        }
    }

    /// Queue `count` particles for the next step. A stopped emitter starts
    /// running without emitting of its own, so it finishes once they die.
    pub(crate) fn emit(&mut self, count: u32) {
        if count > 0 {
            self.playback.run_without_emission();
            self.pending_emit = self.pending_emit.saturating_add(count);
        }
    }

    /// Queue `count` particles spawned with `params` for the next step.
    pub(crate) fn emit_with(&mut self, count: u32, params: EmitParams<V>) {
        if count > 0 {
            self.playback.run_without_emission();
            self.emit_requests.push(EmitRequest { count, params });
        }
    }

    /// Particles queued by `emit` and `emit_with` and not yet spawned.
    pub(crate) fn queued_emits(&self) -> u32 {
        self.emit_requests
            .iter()
            .fold(self.pending_emit, |sum, request| {
                sum.saturating_add(request.count)
            })
    }

    /// Queue `seconds` of simulation for the next step, which runs them in
    /// fixed sub-steps and leaves the emitter paused. Repeated calls add up.
    pub(crate) fn seek(&mut self, seconds: f32) {
        let seconds = if seconds.is_finite() {
            seconds.max(0.0)
        } else {
            0.0
        };
        self.seek = Some(self.seek.unwrap_or(0.0) + seconds);
    }

    /// Whether any particle, the emitter's own or a sub-emitter's, is alive.
    pub(crate) fn has_live_particles(&self) -> bool {
        !self.particles.is_empty()
            || self
                .sub_emitters
                .iter()
                .any(|sub| !sub.particles().is_empty())
    }

    /// Whether the emitter has nothing left to do: its emission ended, nothing
    /// is queued and every particle died.
    pub(crate) fn is_spent(&self) -> bool {
        !self.playback.emitting
            && !self.playback.start_pending
            && self.queued_emits() == 0
            && !self.has_live_particles()
    }

    /// Stop an emitter that has nothing left to do, and remember that it
    /// finished so the simulate system reports it.
    pub(crate) fn finish(&mut self) {
        self.playback.stop();
        self.finished = true;
    }

    /// Resolve this step's parameter values from the effect's declarations
    /// and the instance's overrides, warning once about any override that
    /// does not apply.
    pub(crate) fn resolve_parameters(
        &mut self,
        effect: &CompiledEffect,
        overrides: &ParameterOverrides,
    ) {
        if !Arc::ptr_eq(&self.declared, &effect.parameters) {
            self.declared = Arc::clone(&effect.parameters);
            self.override_warned = false;
        }
        let issues = resolve_parameters(&effect.parameters, overrides, &mut self.parameters);
        if !issues.is_empty() && !std::mem::replace(&mut self.override_warned, true) {
            tracing::warn!(
                ?issues,
                "particle emitter ignores parameter overrides its effect does not declare with that type"
            );
        }
    }

    /// Map a stored particle position to world space, using the emitter's
    /// transform at its last step.
    pub(crate) fn position_to_world(&self, position: V) -> V {
        match self.transform {
            Some(transform) if self.local => transform.point_to_world(position),
            _ => position,
        }
    }

    /// Map a stored particle vector (a velocity) to world space, using the
    /// emitter's transform at its last step.
    pub(crate) fn vector_to_world(&self, vector: V) -> V {
        match self.transform {
            Some(transform) if self.local => transform.vector_to_world(vector),
            _ => vector,
        }
    }

    /// Map a world-space position to the space particles are stored in.
    pub(crate) fn position_from_world(&self, position: V) -> V {
        match self.transform {
            Some(transform) if self.local => transform.point_to_local(position),
            _ => position,
        }
    }

    /// Map a world-space vector to the space particles are stored in.
    pub(crate) fn vector_from_world(&self, vector: V) -> V {
        match self.transform {
            Some(transform) if self.local => transform.vector_to_local(vector),
            _ => vector,
        }
    }
}
