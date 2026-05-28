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

use crate::emitter::{ParticleEmitter, ParticleEmitter2D};
use crate::simulate::{particle_simulate_2d, particle_simulate_3d};

/// System-set label for the particle simulation systems within `Update`.
pub const PARTICLE_SIMULATE_SET: &str = "ParticleSimulate";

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

        // CPU simulation runs in Update under the ParticleSimulate set, after
        // script Update() (see module docs). 3D and 2D operate on disjoint
        // archetypes, so they never conflict.
        app.schedule
            .add_system_to_set(Phase::Update, PARTICLE_SIMULATE_SET, particle_simulate_3d);
        app.schedule
            .add_system_to_set(Phase::Update, PARTICLE_SIMULATE_SET, particle_simulate_2d);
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
}
