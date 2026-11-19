mod envelope;
pub(super) use envelope::extract_type_name;
#[cfg(feature = "acacia-input")]
pub(super) use envelope::input_config_from_binary;

mod registry;
pub use registry::acacia_data_register_type;

mod bridge;
pub use bridge::{
    acacia_data_evict, acacia_data_load, acacia_data_load_ref, acacia_data_reload,
    acacia_data_report_load_error,
};

mod pre_cache;
pub use pre_cache::{
    DataPreCache, pre_cache_acaciadata, pre_cache_project_settings, pre_cache_settings_tables,
};

#[cfg(test)]
#[path = "../tests/ffi/data_asset/mod.rs"]
mod tests;
