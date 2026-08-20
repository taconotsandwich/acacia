mod capability;
mod control;
mod document;
mod failure;
mod fixture;
mod observation;
mod projection;
mod scalar;
mod scenario;

#[cfg(test)]
#[path = "../../../tests/evidence/format/wire/mod.rs"]
mod tests;

pub(in crate::evidence) use document::CanonicalWireDocument;
pub(crate) use projection::*;
