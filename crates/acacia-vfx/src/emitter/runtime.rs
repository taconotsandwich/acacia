const fn default_true() -> bool {
    true
}

/// What the engine's systems need from a particle system component, so one
/// generic system serves the CPU and the GPU system of a dimension. Each
/// method forwards to the component's own.
#[cfg_attr(
    not(any(feature = "particles2d", feature = "particles3d")),
    allow(dead_code)
)]
pub(crate) trait ParticleSystemComponent:
    acacia_ecs::Component + acacia_ecs::EnableableComponent + 'static
{
    type Vec: SimVec;
    const BACKEND: ParticleBackend;
    fn effect_ref(&self) -> AssetRef<ParticleEffect>;
    fn authored_seed(&self) -> u64;
    fn finished_action(&self) -> FinishedAction;
    fn core(&self) -> &EmitterCore<Self::Vec>;
    fn invalidate_effect(&mut self);
    fn capacity_for(&self, effect_max: u32) -> u32;
    fn simulate_compiled(
        &mut self,
        effect: &CompiledEffect,
        dt: f32,
        inputs: StepInputs<'_, Self::Vec>,
    );
    fn sync_unsimulated(
        &mut self,
        effect: &CompiledEffect,
        transform: Option<EmitterTransform<Self::Vec>>,
    );
    fn sub_emitter_states(&self) -> &[SubEmitterState<Self::Vec>];
    fn simulate_sub_emitters(
        &mut self,
        effect: &CompiledEffect,
        children: &[Option<Arc<CompiledEffect>>],
        dt: f32,
        budget: Option<&mut crate::budget::VfxBudget>,
    );
    fn drain_death_events(&mut self) -> std::vec::Drain<'_, ParticleDeathEvent>;
    fn drain_collision_events(&mut self) -> std::vec::Drain<'_, ParticleCollisionEvent>;
    fn take_finished(&mut self) -> bool;
}

/// Define one particle system: the shared halves, then its backend's.
macro_rules! define_particle_system {
    (
        $(#[$meta:meta])*
        $name:ident, $vec:ty, $rot:ty, $doc_dim:literal, $backend:ident, $half:ident,
        shadow = $shadow:ident = $shadow_str:literal
    ) => {
        define_emitter! {
            $(#[$meta])*
            $name, $vec, $doc_dim, $backend,
            shadow = $shadow = $shadow_str
        }
        define_emitter_simulation!($name, $vec, $rot);
        define_emitter_sub_emitters!($name, $vec);
        $half!($name, $vec);

        impl ParticleSystemComponent for $name {
            type Vec = $vec;
            const BACKEND: ParticleBackend = ParticleBackend::$backend;

            fn effect_ref(&self) -> AssetRef<ParticleEffect> {
                self.effect
            }

            fn authored_seed(&self) -> u64 {
                self.seed
            }

            fn finished_action(&self) -> FinishedAction {
                self.finished_action
            }

            fn core(&self) -> &EmitterCore<$vec> {
                &self.core
            }

            fn invalidate_effect(&mut self) {
                self.core.invalidate_effect();
            }

            fn capacity_for(&self, effect_max: u32) -> u32 {
                $name::capacity_for(self, effect_max)
            }

            fn simulate_compiled(
                &mut self,
                effect: &CompiledEffect,
                dt: f32,
                inputs: StepInputs<'_, $vec>,
            ) {
                $name::simulate_compiled(self, effect, dt, inputs);
            }

            fn sync_unsimulated(
                &mut self,
                effect: &CompiledEffect,
                transform: Option<EmitterTransform<$vec>>,
            ) {
                $name::sync_unsimulated(self, effect, transform);
            }

            fn sub_emitter_states(&self) -> &[SubEmitterState<$vec>] {
                $name::sub_emitter_states(self)
            }

            fn simulate_sub_emitters(
                &mut self,
                effect: &CompiledEffect,
                children: &[Option<Arc<CompiledEffect>>],
                dt: f32,
                budget: Option<&mut crate::budget::VfxBudget>,
            ) {
                $name::simulate_sub_emitters(self, effect, children, dt, budget);
            }

            fn drain_death_events(&mut self) -> std::vec::Drain<'_, ParticleDeathEvent> {
                $name::drain_death_events(self)
            }

            fn drain_collision_events(&mut self) -> std::vec::Drain<'_, ParticleCollisionEvent> {
                $name::drain_collision_events(self)
            }

            fn take_finished(&mut self) -> bool {
                $name::take_finished(self)
            }
        }
    };
}

#[cfg(feature = "particles3d")]
define_particle_system! {
    /// Simulates its particles on the CPU, in the 3D particle phases. Game
    /// code can read and write its particles and receives its death and
    /// collision events.
    CpuParticleSystem3D, Vec3, Quat, "3D", Cpu, define_emitter_cpu,
    shadow = CpuParticleSystem3DAuthored = "CpuParticleSystem3DAuthored"
}

#[cfg(feature = "particles3d")]
define_particle_system! {
    /// Simulates its particles on the GPU, in the 3D particle phases. Its
    /// particles stay on the device.
    GpuParticleSystem3D, Vec3, Quat, "3D", Gpu, define_emitter_gpu,
    shadow = GpuParticleSystem3DAuthored = "GpuParticleSystem3DAuthored"
}

#[cfg(feature = "particles2d")]
define_particle_system! {
    /// Simulates its particles on the CPU, in the 2D particle phases. Game
    /// code can read and write its particles and receives its death and
    /// collision events.
    CpuParticleSystem2D, Vec2, f32, "2D", Cpu, define_emitter_cpu,
    shadow = CpuParticleSystem2DAuthored = "CpuParticleSystem2DAuthored"
}

#[cfg(feature = "particles2d")]
define_particle_system! {
    /// Simulates its particles on the GPU, in the 2D particle phases. Its
    /// particles stay on the device.
    GpuParticleSystem2D, Vec2, f32, "2D", Gpu, define_emitter_gpu,
    shadow = GpuParticleSystem2DAuthored = "GpuParticleSystem2DAuthored"
}
