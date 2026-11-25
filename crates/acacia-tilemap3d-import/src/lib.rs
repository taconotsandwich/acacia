#![forbid(unsafe_code)]

use acacia_import_core::ImporterRegistry;

mod tiledata3d;

pub fn register(registry: &mut impl ImporterRegistry) {
    registry.register_typed_data(tiledata3d::tile_data_3d());
}

#[cfg(test)]
#[path = "tests/tiledata3d/mod.rs"]
mod tests;
