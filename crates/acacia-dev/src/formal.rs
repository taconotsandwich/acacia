#[path = "formal/artifacts.rs"]
mod artifacts;
#[path = "formal/bindings.rs"]
mod bindings;
#[path = "formal/catalog.rs"]
mod catalog;
#[path = "formal/inventory.rs"]
mod inventory;
#[path = "formal/materialize.rs"]
mod materialize;
#[path = "formal/projection.rs"]
mod projection;

pub(crate) use artifacts::{
    formal_reachability_steps, formal_structure_steps, validate_formal_structure_plan,
};
pub(crate) use materialize::materialize;
pub(crate) use projection::{is_test_bearing, live_projection, projection_fingerprint_for_step};

#[cfg(test)]
pub(crate) use artifacts::{
    exact_materializer_for_consumer, formal_report_step, FORMAL_CATALOG_ARTIFACT,
    FORMAL_INVENTORY_ARTIFACT,
};
#[cfg(test)]
pub(crate) use bindings::{
    action_binding_records, parse_action_bindings, parse_catalog_evidence, parse_step_bindings,
    step_binding_records,
};
#[cfg(test)]
pub(crate) use catalog::live_catalog;
#[cfg(test)]
pub(crate) use inventory::{exact_cargo_package, live_completeness_inventory};
#[cfg(test)]
pub(crate) use projection::build_projection;
