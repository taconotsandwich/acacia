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

pub(crate) use materialize::materialize;
pub(crate) use projection::live_projection;

#[cfg(test)]
pub(crate) use artifacts::{FORMAL_CATALOG_ARTIFACT, FORMAL_INVENTORY_ARTIFACT};
#[cfg(test)]
pub(crate) use bindings::{
    action_binding_records, catalog_evidence_records, parse_action_bindings,
};
#[cfg(test)]
pub(crate) use catalog::{declared_domain_ids, live_catalog};
#[cfg(test)]
pub(crate) use inventory::live_completeness_inventory;
#[cfg(test)]
pub(crate) use projection::build_projection;
