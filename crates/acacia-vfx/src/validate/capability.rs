// ---------------------------------------------------------------------------
// Backend capabilities
// ---------------------------------------------------------------------------

/// The backend and dimension an effect is checked against
/// ([`validate_effect_for`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct ValidationTarget {
    /// The simulation backend the emitter runs on.
    pub backend: ParticleBackend,
    /// The emitter's dimension.
    pub dimension: ParticleDimension,
}

impl ValidationTarget {
    /// The target of an emitter on `backend` in `dimension`.
    pub const fn new(backend: ParticleBackend, dimension: ParticleDimension) -> Self {
        Self { backend, dimension }
    }
}

/// A feature only some backends or dimensions run.
///
/// All four backends (2D and 3D, CPU and GPU) run the shared feature set
/// (emission, shapes, values, modifiers, rendering, sub-emitters,
/// lifecycle). The entries of [`CAPABILITIES`] are the exceptions: an effect
/// that turns one on for a target without it fails [`validate_effect_for`],
/// and at runtime the feature is skipped with a one-time warning. The
/// runtime never moves an emitter to another backend to run it.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct Capability {
    /// The document path of the field that turns the feature on.
    pub path: &'static str,
    /// What the feature is.
    pub feature: &'static str,
    /// Whether the CPU backend runs it.
    pub cpu: bool,
    /// Whether the GPU backend runs it.
    pub gpu: bool,
    /// Whether 2D emitters run it (3D emitters run every feature their
    /// backend does).
    pub two_d: bool,
    uses: fn(&ParticleEffect) -> bool,
}

impl Capability {
    /// Whether `effect` turns the feature on.
    pub fn is_used_by(&self, effect: &ParticleEffect) -> bool {
        (self.uses)(effect)
    }

    /// Whether `backend` runs the feature.
    pub fn runs_on(&self, backend: ParticleBackend) -> bool {
        match backend {
            ParticleBackend::Cpu => self.cpu,
            ParticleBackend::Gpu => self.gpu,
        }
    }

    /// Whether emitters on `target` run the feature.
    pub fn runs_for(&self, target: ValidationTarget) -> bool {
        self.runs_on(target.backend) && (self.two_d || target.dimension == ParticleDimension::D3)
    }
}

/// The backend-specific features (see [`Capability`]).
pub const CAPABILITIES: &[Capability] = &[
    Capability {
        path: "collision.mode",
        feature: "world collision (physics queries whose hits name the collider)",
        cpu: true,
        gpu: false,
        two_d: true,
        uses: uses_world_collision,
    },
    Capability {
        path: "collision.mode",
        feature: "depth-buffer collision",
        cpu: false,
        gpu: true,
        two_d: false,
        uses: uses_depth_collision,
    },
    Capability {
        path: "events.death",
        feature: "death events for game code",
        cpu: true,
        gpu: false,
        two_d: true,
        uses: uses_death_events,
    },
    Capability {
        path: "events.collision",
        feature: "collision events for game code",
        cpu: true,
        gpu: false,
        two_d: true,
        uses: uses_collision_events,
    },
];

fn uses_world_collision(effect: &ParticleEffect) -> bool {
    effect.collision.mode == CollisionMode::World
}

fn uses_depth_collision(effect: &ParticleEffect) -> bool {
    effect.collision.mode == CollisionMode::Depth
}

fn uses_death_events(effect: &ParticleEffect) -> bool {
    effect.events.death
}

fn uses_collision_events(effect: &ParticleEffect) -> bool {
    effect.events.collision
}

/// Check `effect` for authoring problems ([`validate_effect`]) and for
/// features `target` cannot run.
///
/// A capability error names the effect field that turns the feature on;
/// one about the target as a whole names `backend`.
pub fn validate_effect_for(effect: &ParticleEffect, target: ValidationTarget) -> EffectReport {
    let mut report = validate_effect(effect);
    #[cfg(any(feature = "particles2d", feature = "particles3d"))]
    let compiled = (target.backend == ParticleBackend::Gpu)
        .then(|| crate::compiled::CompiledEffect::compile(effect));
    #[cfg(any(feature = "particles2d", feature = "particles3d"))]
    let compiled = compiled.as_ref();
    #[cfg(not(any(feature = "particles2d", feature = "particles3d")))]
    let compiled = None;
    report
        .diagnostics
        .extend(capability_errors(effect, compiled, target));
    report
}

/// The capability errors of `effect` on `target`. `compiled` is the
/// effect's compiled form, which the GPU check encodes.
pub(crate) fn capability_errors(
    effect: &ParticleEffect,
    compiled: Option<&CompiledEffect>,
    target: ValidationTarget,
) -> Vec<Diagnostic> {
    let mut checker = Checker {
        decls: &effect.parameters,
        diagnostics: Vec::new(),
    };
    for capability in CAPABILITIES {
        if !capability.is_used_by(effect) || capability.runs_for(target) {
            continue;
        }
        let message = if capability.runs_on(target.backend) {
            format!("{} runs on 3D emitters only", capability.feature)
        } else {
            let only = if capability.cpu { "CPU" } else { "GPU" };
            format!("{} runs on the {only} backend only", capability.feature)
        };
        checker.error(capability.path, message);
    }
    if target.backend == ParticleBackend::Gpu {
        program_limits(&mut checker, compiled, target.dimension);
    }
    checker.diagnostics
}

/// Whether the effect fits the GPU kernels' fixed-size program.
#[cfg(any(feature = "particles2d", feature = "particles3d"))]
fn program_limits(
    checker: &mut Checker<'_>,
    compiled: Option<&CompiledEffect>,
    dimension: ParticleDimension,
) {
    use crate::gpu::{GpuProgram, ProgramOverflow, ProgramRole};
    let Some(compiled) = compiled else {
        return;
    };
    let encoded = GpuProgram::encode(
        compiled,
        &compiled.default_parameters,
        0,
        ProgramRole {
            child: false,
            planar: dimension == ParticleDimension::D2,
        },
    );
    if let Err(overflow) = encoded {
        let path = match overflow {
            ProgramOverflow::Parameters => "parameters",
            ProgramOverflow::Ops | ProgramOverflow::Inherit => "modifiers",
            ProgramOverflow::Values => "backend",
        };
        checker.error(path, overflow.to_string());
    }
}

#[cfg(not(any(feature = "particles2d", feature = "particles3d")))]
fn program_limits(
    _checker: &mut Checker<'_>,
    _compiled: Option<&CompiledEffect>,
    _dimension: ParticleDimension,
) {
}
