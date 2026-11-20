#[cfg(test)]
#[path = "../../analysis/memory.rs"]
pub(crate) mod tests;

#[cfg(all(test, feature = "analysis"))]
#[path = "../../analysis/memory_spectral.rs"]
mod spectral_tests;
