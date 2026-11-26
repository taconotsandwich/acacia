#![forbid(unsafe_code)]

mod animation_clip;
mod montage;
mod motion_database;
mod retarget;

use acacia_import_core::ImporterRegistry;

pub fn register(registry: &mut impl ImporterRegistry) {
    registry.register_typed_data(animation_clip::animation_clip_3d());
    registry.register_typed_data(retarget::retarget_map());
    registry.register_typed_data(montage::montage());
    registry.register_typed_data(motion_database::motion_database());
}

#[cfg(test)]
#[path = "tests/test_support.rs"]
mod test_support;
