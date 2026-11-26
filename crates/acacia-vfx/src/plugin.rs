//! Engine plugin entry point for the VFX subsystem.
//!
//! [`VfxPlugin`] registers the particle system components, ensures an
//! [`AssetServer`] exists so [`ParticleEffect`] assets can be resolved at
//! runtime, and schedules the CPU particle simulation in the `Update` phase.
//!
//! ## Scheduling
//!
//! The simulate systems (one per particle system type) run in `Update` under
//! the `"ParticleSimulate"` set, after the script `Update()` pass, so script-driven emission
//! (`emitter.Emit(n)`) takes effect the same frame.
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
//! therefore means making sure an [`AssetServer`] resource is present; this
//! plugin also registers the [`ParticleEffectLoader`](crate::loader::ParticleEffectLoader)
//! so authored `.acaciadata` particle effects resolve to [`ParticleEffect`]
//! assets through the `AssetServer`. The simulate systems resolve effects
//! defensively and skip emitters whose effect is not yet loaded.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_loader::AssetServer;
use acacia_node::NodeComponentRegistry;
use acacia_render::RenderPipeline;

use crate::budget::VfxBudget;
use crate::events::{ParticleCollisionEvent, ParticleDeathEvent, ParticleSystemFinishedEvent};
use crate::node_descriptors::register_emitter_descriptors;
#[cfg(feature = "particles2d")]
use crate::particles2d::{CpuParticleSystem2D, GpuParticleSystem2D};
#[cfg(feature = "particles3d")]
use crate::particles3d::{CpuParticleSystem3D, GpuParticleSystem3D};
use crate::render::{VfxBillboardFeature, VfxBillboardTarget, register_vfx_render_systems};
#[cfg(feature = "particles2d")]
use crate::simulate::particle_simulate_2d;
#[cfg(feature = "particles3d")]
use crate::simulate::particle_simulate_3d;
#[cfg(any(feature = "particles2d", feature = "particles3d"))]
use crate::simulate::vfx_budget_account;
use crate::simulate::vfx_budget_begin_frame;

/// System-set label for the particle simulation systems within `Update`.
pub const PARTICLE_SIMULATE_SET: &str = "ParticleSimulate";

/// System-set label for the per-frame budget reset, ordered before
/// [`PARTICLE_SIMULATE_SET`].
pub const PARTICLE_BUDGET_SET: &str = "ParticleBudgetReset";

pub const PARTICLE_BUDGET_ACCOUNT_SET: &str = "ParticleBudgetAccount";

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
        // Component registration (mirrors acacia-render / acacia-render2d).
        #[cfg(feature = "particles3d")]
        {
            app.world
                .register_component::<CpuParticleSystem3D>("CpuParticleSystem3D");
            app.world
                .register_component::<GpuParticleSystem3D>("GpuParticleSystem3D");
            crate::particles3d::register_gpu_executor(&mut app.world);
        }
        #[cfg(feature = "particles2d")]
        {
            app.world
                .register_component::<CpuParticleSystem2D>("CpuParticleSystem2D");
            app.world
                .register_component::<GpuParticleSystem2D>("GpuParticleSystem2D");
            crate::particles2d::register_gpu_executor(&mut app.world);
        }
        register_particle_views(&mut app.world);

        // Node serialization descriptors so the systems resolve under their
        // stable keys (acacia.particles3d.CpuParticleSystem3D and the like)
        // when a scene is saved/loaded/inspected. No-op if the NodeComponentRegistry
        // resource is absent (e.g. a headless build without NodePlugin), exactly
        // as the render-domain component plugins guard it.
        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_emitter_descriptors(registry);
        }

        // Ensure an AssetServer exists so ParticleEffect handles can be
        // resolved at runtime, then register the effect loader so authored
        // `.acaciadata` particle effects deserialize into ParticleEffect assets.
        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        {
            let server = app.world.resource_mut::<AssetServer>();
            server.register_loader(crate::loader::ParticleEffectLoader);
        }

        // Global particle budget shared by all emitters.
        if app.world.get_resource::<VfxBudget>().is_none() {
            app.add_resource(VfxBudget::default());
        }

        // Per-mesh cache of built MeshSurface sampling data, consulted by the 3D
        // simulate system so a mesh's triangle/area-CDF data is built once per
        // unique mesh and reused every frame (the CPU analogue of the GPU
        // per-mesh triangle-buffer cache in GpuParticleState).
        if app
            .world
            .get_resource::<crate::mesh_source::MeshSampleDataCache>()
            .is_none()
        {
            app.add_resource(crate::mesh_source::MeshSampleDataCache::new());
        }

        // Every loaded effect's compiled form, shared by all emitters using it.
        if app
            .world
            .get_resource::<crate::compiled::CompiledEffectCache>()
            .is_none()
        {
            app.add_resource(crate::compiled::CompiledEffectCache::default());
        }

        // Particle events flow through the engine event bus.
        app.add_event::<ParticleDeathEvent>();
        app.add_event::<ParticleCollisionEvent>();
        app.add_event::<ParticleSystemFinishedEvent>();

        // Reset the frame budget before any emitter is stepped.
        app.schedule
            .add_system_to_set(Phase::Update, PARTICLE_BUDGET_SET, vfx_budget_begin_frame);

        // Simulation runs in Update under the ParticleSimulate set, after
        // script Update() (see module docs). Each instance queries its own
        // component, so they never conflict.
        #[cfg(feature = "particles3d")]
        {
            app.schedule.add_system_to_set(
                Phase::Update,
                PARTICLE_BUDGET_ACCOUNT_SET,
                vfx_budget_account::<CpuParticleSystem3D>,
            );
            app.schedule.add_system_to_set(
                Phase::Update,
                PARTICLE_BUDGET_ACCOUNT_SET,
                vfx_budget_account::<GpuParticleSystem3D>,
            );
            app.schedule.add_system_to_set(
                Phase::Update,
                PARTICLE_SIMULATE_SET,
                particle_simulate_3d::<CpuParticleSystem3D>,
            );
            app.schedule.add_system_to_set(
                Phase::Update,
                PARTICLE_SIMULATE_SET,
                particle_simulate_3d::<GpuParticleSystem3D>,
            );
        }
        #[cfg(feature = "particles2d")]
        {
            app.schedule.add_system_to_set(
                Phase::Update,
                PARTICLE_BUDGET_ACCOUNT_SET,
                vfx_budget_account::<CpuParticleSystem2D>,
            );
            app.schedule.add_system_to_set(
                Phase::Update,
                PARTICLE_BUDGET_ACCOUNT_SET,
                vfx_budget_account::<GpuParticleSystem2D>,
            );
            app.schedule.add_system_to_set(
                Phase::Update,
                PARTICLE_SIMULATE_SET,
                particle_simulate_2d::<CpuParticleSystem2D>,
            );
            app.schedule.add_system_to_set(
                Phase::Update,
                PARTICLE_SIMULATE_SET,
                particle_simulate_2d::<GpuParticleSystem2D>,
            );
        }

        // The budget reset must run before the simulate systems draw it down.
        app.schedule.configure_set_order(
            Phase::Update,
            PARTICLE_BUDGET_SET,
            PARTICLE_BUDGET_ACCOUNT_SET,
        );
        app.schedule.configure_set_order(
            Phase::Update,
            PARTICLE_BUDGET_ACCOUNT_SET,
            PARTICLE_SIMULATE_SET,
        );
    }
}

/// Plugin that wires the CPU particle *rendering* path into the engine.
///
/// Mirrors `acacia_render2d::RenderPlugin2D`: it adds
/// the particle render feature to the active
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
        register_particle_views(&mut app.world);
        // The billboard feature writes the swapchain graph output by default so
        // particles are visible in a pure-2D pipeline (no material
        // tonemap/composite stage reads an `"hdr"` texture to the screen).
        // Record the same target in `VfxBillboardTarget` so the cached-pipeline
        // lazy-init builds a pipeline whose color format matches the pass.
        // The same feature draws GPU emitters (and runs their depth
        // collisions), so one pass orders every emitter.
        let billboard = VfxBillboardFeature::new();
        let billboard_target = billboard.target().to_string();
        app.add_resource(VfxBillboardTarget::new(billboard_target));
        if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
            pipeline.add_feature(Box::new(billboard));
        } else {
            tracing::warn!(
                "VfxRenderPlugin: RenderPipeline resource missing; vfx render feature not registered"
            );
        }
        if app
            .world
            .get_resource::<acacia_render::CameraRenderers>()
            .is_none()
        {
            app.add_resource(acacia_render::CameraRenderers::default());
        }
        app.world
            .resource_mut::<acacia_render::CameraRenderers>()
            .register_kind_initializer(
                acacia_render::CameraSourceKind::Camera2D,
                insert_camera2d_vfx,
            );
        // Includes the GPU executor (PreRender), a no-op without a GPU.
        register_vfx_render_systems(app);
    }
}

fn register_particle_views(world: &mut acacia_ecs::world::World) {
    #[cfg(feature = "particles3d")]
    {
        crate::particles3d::view::register(world);
        world.insert_resource(crate::particles3d::mesh::SOURCE);
    }
    #[cfg(feature = "particles2d")]
    crate::particles2d::view::register(world);
}

fn insert_camera2d_vfx(pipeline: &mut RenderPipeline) {
    use acacia_render::RenderFeature;
    let feature = VfxBillboardFeature::new();
    if !pipeline.has_feature(feature.id()) {
        pipeline.add_feature(Box::new(feature));
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
