//! Acacia engine facade crate. Re-exports the public API and defines plugin
//! groups that compose multiple sub-crates.

pub mod plugins_2d;

pub use acacia_app as app;
pub use acacia_asset as asset;
pub use acacia_core as core;
pub use acacia_ecs as ecs;
pub use acacia_input as input;
pub use acacia_light as light;
pub use acacia_light2d as light2d;
pub use acacia_loader as loader;
/// 2D physics: the backend-agnostic API from `acacia-physics2d`, plus the
/// rapier-backed [`Physics2DPlugin`] from `acacia-physics2d-rapier`.
pub mod physics2d {
    pub use acacia_physics2d::*;
    pub use acacia_physics2d_rapier::Physics2DPlugin;
}
/// 3D physics: the backend-agnostic API from `acacia-physics3d`, plus the
/// rapier-backed [`Physics3DPlugin`] from `acacia-physics3d-rapier`.
pub mod physics {
    pub use acacia_physics3d::*;
    pub use acacia_physics3d_rapier::Physics3DPlugin;
}
pub use acacia_render as render;
pub use acacia_render2d as render2d;
pub use acacia_tilemap as tilemap;
pub use acacia_vfx as vfx;
pub use acacia_window as window;

pub use plugins_2d::Plugins2D;
