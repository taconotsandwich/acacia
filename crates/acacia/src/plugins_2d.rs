//! `Plugins2D` — opt-in plugin group bundling 2D-focused subsystems.
//!
//! Lives in the `acacia` facade crate (rather than `acacia-app`) because
//! `acacia-render2d` already depends on `acacia-app` for the `Plugin` trait,
//! which would create a cycle if `acacia-app` depended back on the 2D crates.
//! The facade is downstream of everything and is the natural place to bundle
//! cross-cutting plugin groups.
//!
//! Composition (per spec the design notes):
//! - `SpritePlugin` — registers 2D transform components, propagation, the
//!   `Camera2D` projection-sync system, sprite renderer + animator + parallax
//!   components, animator/parallax systems, and `.node` descriptors.
//! - `Physics2DPlugin` — scaffold for now; runtime ships in `2d/physics`.
//! - `TilemapPlugin` — registers the `Tilemap` component, the
//!   `Tileset`/`TileData` loaders, the `Tilemap` node descriptor, and the
//!   tile-data hydration system.
//! - `TilemapRenderPlugin` — registers the GPU tilemap render feature and
//!   the per-frame prep system. Added after `TilemapPlugin` so the
//!   `PreRender` system ordering (hydrate → prep) holds.
//! - `SpriteRenderPlugin` — registers the GPU sprite render feature into the
//!   active `RenderPipeline` resource. Added after tilemap rendering so
//!   sprites composite over map layers when both write the same 2D target.
//! - `VfxPlugin` — registers the particle emitter components + CPU simulation.
//! - `VfxRenderPlugin` — registers the CPU particle billboard render feature
//!   into the active `RenderPipeline` resource (no-op when absent). Added
//!   alongside the sprite render plugin so particle effects are active by
//!   default. Coexists with the legacy `acacia-render` particle prototype.
//!
//! `Light2DPlugin` is **intentionally excluded**: 2D lighting is an opt-in
//! plugin that games include only when they need it.

use acacia_app::{App, PluginGroup};

pub struct Plugins2D;

impl PluginGroup for Plugins2D {
    fn build(self, app: &mut App) {
        app.add_plugin(acacia_render2d::SpritePlugin);
        app.add_plugin(acacia_physics2d::Physics2DPlugin);
        app.add_plugin(acacia_tilemap::TilemapPlugin);
        app.add_plugin(acacia_tilemap::TilemapRenderPlugin);
        app.add_plugin(acacia_render2d::SpriteRenderPlugin);
        // CPU particle VFX: simulation foundation + billboard renderer. The
        // render plugin is a no-op without a RenderPipeline (headless/server).
        app.add_plugin(acacia_vfx::VfxPlugin);
        app.add_plugin(acacia_vfx::VfxRenderPlugin);
        // Light2DPlugin intentionally NOT included — opt-in per spec.
    }
}
