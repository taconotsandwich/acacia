use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_resource_optional};
use acacia_scripting_core::StatusCode;

use acacia_material::{MaterialStore, PbrMaterial};

#[path = "material/helpers.rs"]
mod helpers;

use helpers::{
    asset_id_from_ptr, material_base_runtime_texture, material_base_texture,
    material_id_from_halves, material_offset, material_tiling, pbr_scalar_slot, pbr_texture_slot,
    set_material_base_runtime_texture, set_material_base_texture, set_material_offset,
    set_material_tiling, set_pbr_scalar_slot, set_pbr_texture_slot, set_stylized_color_slot,
    set_stylized_scalar_slot, set_stylized_texture_slot, stylized_color_slot,
    stylized_color_slot_from_u8, stylized_scalar_slot, stylized_scalar_slot_from_u8,
    stylized_texture_slot, stylized_texture_slot_from_u8, PbrScalarSlot, PbrTextureSlot,
};

#[path = "material/create.rs"]
mod create;
pub use create::{
    acacia_material_create_lit, acacia_material_create_stylized, acacia_material_create_unlit,
};

#[path = "material/core.rs"]
mod core;
pub use core::{
    acacia_material_destroy, acacia_material_exists, acacia_material_get_alpha_mode,
    acacia_material_get_color, acacia_material_get_pipeline_kind, acacia_material_set_alpha_mode,
    acacia_material_set_color,
};

#[path = "material/base_texture.rs"]
mod base_texture;
pub use base_texture::{
    acacia_material_get_base_runtime_texture, acacia_material_get_offset,
    acacia_material_get_tiling, acacia_material_set_base_runtime_texture,
    acacia_material_set_offset, acacia_material_set_tiling,
};

#[path = "material/lit.rs"]
mod lit;
pub use lit::{acacia_material_get_shininess, acacia_material_set_shininess};

#[path = "material/pbr.rs"]
mod pbr;
pub use pbr::*;

#[path = "material/stylized.rs"]
mod stylized;
pub use stylized::*;

#[path = "material/emissive.rs"]
mod emissive;
pub use emissive::{acacia_material_get_emissive, acacia_material_set_emissive};

#[path = "material/project.rs"]
mod project;
pub use project::{
    acacia_project_material_clear_overrides, acacia_project_material_get_texture,
    acacia_project_material_get_uniform, acacia_project_material_set_texture,
    acacia_project_material_set_uniform,
};

#[cfg(test)]
#[path = "../tests/ffi/material/mod.rs"]
mod tests;
