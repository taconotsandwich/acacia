//! The workspace's policy tests and naming checks: source text ratchets,
//! dependency contracts, warning settings, the step runner, and the Rust
//! naming and public-API list checks.

#![forbid(unsafe_code)]

pub mod naming_policy;

#[cfg(test)]
#[path = "tests/backend_features/mod.rs"]
mod backend_features;
#[cfg(test)]
#[path = "tests/dependency_contract/mod.rs"]
mod dependency_contract;
#[cfg(test)]
#[path = "tests/source_text_ratchet/mod.rs"]
mod source_text_ratchet;
#[cfg(test)]
#[path = "tests/warnings/mod.rs"]
mod warnings;
