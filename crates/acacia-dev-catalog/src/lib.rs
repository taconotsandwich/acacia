//! The verifier's step catalog and the Cargo inventory it is checked against.

pub mod cargo_hack;
pub mod cargo_inventory;
pub mod cargo_selection;
pub mod covering;
pub mod engine_profile;
pub mod gpu_sources;
pub mod package_steps;
pub mod platform_cfgs;
pub mod rows;
pub mod source_modules;
pub mod step_catalog;
pub mod test_support;

#[cfg(test)]
#[path = "tests/acceptance_catalog/mod.rs"]
mod acceptance_catalog;

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
