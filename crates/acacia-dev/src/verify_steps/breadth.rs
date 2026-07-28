#[path = "breadth/registry.rs"]
mod breadth_registry;

pub(crate) fn breadth_steps() -> Vec<Step> {
    breadth_registry::steps().expect("checked-in breadth registry must be valid")
}

pub(crate) fn validate_breadth_registry() -> Result<(), String> {
    breadth_registry::validate()
}
