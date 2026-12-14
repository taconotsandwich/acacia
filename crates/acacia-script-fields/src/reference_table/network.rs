pub(super) mod errors;
pub(super) mod field;
pub(super) mod graph;
pub(super) mod table;
mod wire;

#[cfg(test)]
#[path = "../tests/reference_table/network/mod.rs"]
mod tests;
