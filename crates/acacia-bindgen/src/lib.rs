pub mod api_sources;
pub mod audio_bus_gen;
pub mod emit_c_header;
pub mod emit_csharp;
pub mod emit_editor_routes;
pub mod emit_layout_hashes;
pub mod emit_material;
pub mod emit_plugin;
pub mod emit_rust;
pub mod emit_timeline;
pub mod emit_ui_contract;
#[cfg(feature = "ui")]
pub mod emit_ui_properties;
#[cfg(feature = "ui")]
pub mod emit_ui_property_accessors;
pub mod emit_web_bridge;
pub mod loader;
pub mod schema;
pub mod timeline_loader;
pub mod timeline_validate;
pub mod type_size;
pub mod validate;

#[cfg(test)]
#[path = "tests/checkout.rs"]
mod checkout;

pub use api_sources::{API_SOURCE_DIRS, ApiDescriptor};
pub use loader::{ApiModel, LoadError};
pub use schema::{
    ApiFile, FfiCallMode, FfiTargets, FieldDesc, FnPointer, FunctionDesc, ManagedComponentDesc, MaterialSlot,
    MaterialSlotField, MaterialSlotKind, ParamDesc, TypeDef, TypeKind, WebBorrow, parse_asset_ref, parse_fn_pointer,
};

pub const WEB_MANAGED_ABI_VERSION: i32 = 0;
