#![forbid(unsafe_code)]

mod sprite_animation_clip;

use acacia_import_core::ImporterRegistry;

pub fn register(registry: &mut impl ImporterRegistry) {
    registry.register_typed_data(sprite_animation_clip::sprite_animation_clip());
}
