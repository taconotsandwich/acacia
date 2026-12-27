#![forbid(unsafe_code)]

mod animation_clip2d;
pub mod mesh_baker;
mod montage2d;
mod skeleton2d;
mod skin2d;
mod skin_document;
mod sprite_animation_clip;

use acacia_import_core::ImporterRegistry;

pub use mesh_baker::{
    BakedSpriteMesh2D, BoneSegment2D, MAX_CONTOUR_POINTS_2D, MAX_MESH_BAKE_DIMENSION, MIN_INTERIOR_GRID_SPACING,
    MeshBakeError, SpriteMeshBakeOptions, bake_sprite_mesh, compute_auto_bone_weights, compute_bind_positions,
};

pub fn register(registry: &mut impl ImporterRegistry) {
    registry.register_typed_data(sprite_animation_clip::sprite_animation_clip());
    registry.register_typed_data(skeleton2d::skeleton2d());
    registry.register_typed_data(skin2d::skin2d());
    registry.register_typed_data(animation_clip2d::animation_clip2d());
    registry.register_typed_data(montage2d::montage_2d());
}
