#[path = "formal/bindings.rs"]
mod bindings;
#[path = "formal/catalog.rs"]
mod catalog;
#[path = "formal/projection.rs"]
mod projection;

pub(crate) use projection::{is_test_bearing, live_projection, projection_fingerprint_for_step};

#[cfg(test)]
pub(crate) use bindings::{
    action_binding_records, parse_action_bindings, parse_catalog_evidence, parse_step_bindings,
    step_binding_records,
};
#[cfg(test)]
pub(crate) use catalog::live_catalog;
#[cfg(test)]
pub(crate) use projection::build_projection;
