//! Engine plugin entry point for the VFX subsystem.
//!
//! [`VfxPlugin`] registers the particle emitter components, ensures an
//! [`AssetServer`] exists so [`ParticleEffect`] assets can be resolved at
//! runtime, and schedules the CPU particle simulation in the `Update` phase.
//!
//! ## Scheduling
//!
//! The 3D and 2D simulate systems run in `Update` under the `"ParticleSimulate"`
//! set. The particle spec places simulation *after* the script `Update()` pass
//! so script-driven emission (`emitter.Emit(n)`) takes effect the same frame.
//! There is no shared, named script-update set in the engine schedule today
//! (the scripting plugin runs its update as an exclusive system), so this
//! plugin adds the systems to a named set in `Update` without an explicit
//! `configure_set_order`; if a `"ScriptUpdate"` set is introduced later, order
//! it before `"ParticleSimulate"` here.
//!
//! ## On `Assets<ParticleEffect>`
//!
//! The engine has no generic `Assets<T>` resource — runtime asset data is
//! reached through [`AssetServer`] + `Handle<T>`. "Registering the asset type"
//! therefore means making sure an [`AssetServer`] resource is present; the
//! `ParticleEffect` *loader* (TOML → asset) is a separate unit, so none is
//! registered here. The simulate systems resolve effects defensively and skip
//! emitters whose effect is not yet loaded.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_loader::AssetServer;
use acacia_render::RenderPipeline;

use crate::budget::VfxBudget;
use crate::emitter::{ParticleEmitter, ParticleEmitter2D};
use crate::events::ParticleDeathEvent;
use crate::render::{register_vfx_render_systems, VfxBillboardFeature, VfxBillboardTarget};
use crate::render_gpu::{register_vfx_gpu_systems, VfxGpuRenderFeature};
use crate::simulate::{particle_simulate_2d, particle_simulate_3d, vfx_budget_begin_frame};

/// System-set label for the particle simulation systems within `Update`.
pub const PARTICLE_SIMULATE_SET: &str = "ParticleSimulate";

/// System-set label for the per-frame budget reset, ordered before
/// [`PARTICLE_SIMULATE_SET`].
pub const PARTICLE_BUDGET_SET: &str = "ParticleBudgetReset";

/// Plugin that wires the CPU particle subsystem into the engine.
#[derive(Debug, Clone, Copy, Default)]
pub struct VfxPlugin;

impl VfxPlugin {
    /// Create a new [`VfxPlugin`].
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for VfxPlugin {
    fn build(&self, app: &mut App) {
        // Emitter component registration (mirrors acacia-render / acacia-sprite).
        app.world
            .register_component::<ParticleEmitter>("ParticleEmitter");
        app.world
            .register_component::<ParticleEmitter2D>("ParticleEmitter2D");

        // Ensure an AssetServer exists so ParticleEffect handles can be
        // resolved at runtime. The effect loader lands in a later unit.
        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }

        // Global particle budget, shared by all emitters (spec default 100k).
        if app.world.get_resource::<VfxBudget>().is_none() {
            app.add_resource(VfxBudget::default());
        }

        // Death events flow through the engine event bus.
        app.add_event::<ParticleDeathEvent>();

        // Reset the frame budget before any emitter is stepped.
        app.schedule
            .add_system_to_set(Phase::Update, PARTICLE_BUDGET_SET, vfx_budget_begin_frame);

        // CPU simulation runs in Update under the ParticleSimulate set, after
        // script Update() (see module docs). 3D and 2D operate on disjoint
        // archetypes, so they never conflict.
        app.schedule
            .add_system_to_set(Phase::Update, PARTICLE_SIMULATE_SET, particle_simulate_3d);
        app.schedule
            .add_system_to_set(Phase::Update, PARTICLE_SIMULATE_SET, particle_simulate_2d);

        // The budget reset must run before the simulate systems draw it down.
        app.schedule
            .configure_set_order(Phase::Update, PARTICLE_BUDGET_SET, PARTICLE_SIMULATE_SET);
    }
}

/// Plugin that wires the CPU particle *rendering* path into the engine.
///
/// Mirrors `acacia_sprite::SpriteRenderPlugin`: it adds
/// [`VfxBillboardFeature`](crate::render::VfxBillboardFeature) to the active
/// [`RenderPipeline`] resource (if present) and registers the lazy-init + per-
/// frame prep systems that build the cached GPU resources, view uniform, and
/// per-emitter instance buffers. All of these are no-ops when their
/// prerequisites are missing (no `RenderPipeline`, no `GpuDevice`), so the
/// plugin is safe to bundle into headless / server builds unconditionally.
///
/// Kept separate from [`VfxPlugin`] (the data + simulation foundation) so a
/// headless build can bundle only [`VfxPlugin`].
#[derive(Debug, Clone, Copy, Default)]
pub struct VfxRenderPlugin;

impl VfxRenderPlugin {
    /// Create a new [`VfxRenderPlugin`].
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for VfxRenderPlugin {
    fn build(&self, app: &mut App) {
        // The billboard feature writes the swapchain graph output by default so
        // particles are visible under `Plugins2D` (no material tonemap/composite
        // stage to read an `"hdr"` texture to the screen). Record the same
        // target in `VfxBillboardTarget` so the cached-pipeline lazy-init builds
        // a pipeline whose color format matches the pass attachment.
        let billboard = VfxBillboardFeature::new();
        app.add_resource(VfxBillboardTarget::new(billboard.target().to_string()));
        if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
            pipeline.add_feature(Box::new(billboard));
            // GPU indirect particle pass, parallel to the CPU billboard pass
            // (compile-verified only; draws only `backend == Gpu` emitters).
            pipeline.add_feature(Box::new(VfxGpuRenderFeature::new()));
        } else {
            tracing::warn!(
                "VfxRenderPlugin: RenderPipeline resource missing; vfx render feature not registered"
            );
        }
        register_vfx_render_systems(app);
        // GPU particle simulation orchestration (PreRender). No-op without a GPU.
        register_vfx_gpu_systems(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_registers_emitter_components_and_asset_server() {
        let mut app = App::new();
        app.add_plugin(VfxPlugin);
        // AssetServer is present for effect resolution.
        assert!(app.world.get_resource::<AssetServer>().is_some());
        // Components are registered (spawning + adding them does not panic).
        let e = app.world.spawn();
        app.world.add_component(e, ParticleEmitter::default());
        app.world.add_component(e, ParticleEmitter2D::default());
        assert!(app.world.get_component::<ParticleEmitter>(e).is_some());
    }

    #[test]
    fn plugin_does_not_replace_existing_asset_server() {
        // A pre-existing AssetServer (e.g. added by another plugin) is kept.
        let mut app = App::new();
        app.add_resource(AssetServer::new());
        app.add_plugin(VfxPlugin);
        assert!(app.world.get_resource::<AssetServer>().is_some());
    }

    #[test]
    fn plugin_registers_default_budget() {
        let mut app = App::new();
        app.add_plugin(VfxPlugin);
        let budget = app
            .world
            .get_resource::<VfxBudget>()
            .expect("VfxBudget registered");
        assert_eq!(
            budget.global_particle_budget,
            crate::budget::DEFAULT_GLOBAL_PARTICLE_BUDGET
        );
    }

    #[test]
    fn plugin_keeps_existing_budget() {
        // A pre-existing budget (e.g. set by a platform profile) is not clobbered.
        let mut app = App::new();
        app.add_resource(VfxBudget::with_global_budget(20_000));
        app.add_plugin(VfxPlugin);
        assert_eq!(
            app.world
                .get_resource::<VfxBudget>()
                .unwrap()
                .global_particle_budget,
            20_000
        );
    }

    #[test]
    fn plugin_runs_update_without_panicking() {
        // Smoke test: with the budget reset + simulate systems scheduled and the
        // death event registered, an Update tick runs cleanly even with no
        // emitters present.
        let mut app = App::new();
        app.add_plugin(VfxPlugin);
        app.update();
        // Budget was reset to full for the frame.
        assert_eq!(
            app.world
                .get_resource::<VfxBudget>()
                .unwrap()
                .frame_remaining(),
            crate::budget::DEFAULT_GLOBAL_PARTICLE_BUDGET
        );
    }
}
