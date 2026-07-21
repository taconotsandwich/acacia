mod envelope;
#[cfg(test)]
pub(super) use envelope::extract_type_name;
#[cfg(feature = "acacia-input")]
pub(super) use envelope::input_config_from_binary;
#[cfg(any(feature = "acacia-input", test))]
pub(super) use envelope::strip_type_line;
pub(super) use envelope::{extract_type_name_any, is_binary_value};

mod registry;
pub use registry::acacia_data_register_type;

mod bridge;
pub use bridge::{acacia_data_evict, acacia_data_load, acacia_data_load_ref, acacia_data_reload};

mod pre_cache;
pub use pre_cache::{pre_cache_acaciadata, pre_cache_project_settings};

#[cfg(test)]
mod tests;
