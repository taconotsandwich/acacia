//! The workspace's policy tests: source text ratchets, dependency contracts,
//! warning settings and the step runner. The crate has no code of its own.

#![forbid(unsafe_code)]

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
