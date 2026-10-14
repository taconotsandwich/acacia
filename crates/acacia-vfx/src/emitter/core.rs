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
    /// The effect's parameters as this instance resolves them.
    pub parameters: Vec<Vec4>,
    /// The emitter's transform at its last step (emitter velocity and
    /// distance travelled are measured against it).
    pub transform: Option<EmitterTransform<V>>,
    /// Whether the particles are stored in the emitter's frame.
    pub local: bool,
    pub death_events: Vec<ParticleDeathEvent>,
    pub collision_events: Vec<ParticleCollisionEvent>,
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
            parameters: Vec::new(),
            transform: None,
            local: false,
            death_events: Vec::new(),
            collision_events: Vec::new(),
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

    /// Stop playback and clear every particle.
    pub(crate) fn stop(&mut self) {
        self.playback.stop();
        self.clear();
    }

    /// Clear everything and play again from the start.
    pub(crate) fn restart(&mut self) {
        self.stop();
        self.play();
    }

    /// Drop every live particle (sub-emitters' included) and queued emit.
    pub(crate) fn clear(&mut self) {
        self.clear_generation = self.clear_generation.wrapping_add(1);
        self.particles.clear();
        self.pending_emit = 0;
        self.births.clear();
        self.death_events.clear();
        self.collision_events.clear();
        for sub in &mut self.sub_emitters {
            sub.clear();
        }
    }

    /// Queue `count` particles for the next step. Ignored while stopped.
    pub(crate) fn emit(&mut self, count: u32) {
        if self.playback.run != RunState::Stopped {
            self.pending_emit = self.pending_emit.saturating_add(count);
        }
    }

    /// Whether any particle, the emitter's own or a sub-emitter's, is alive.
    pub(crate) fn has_live_particles(&self) -> bool {
        !self.particles.is_empty()
            || self
                .sub_emitters
                .iter()
                .any(|sub| !sub.particles().is_empty())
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
}
