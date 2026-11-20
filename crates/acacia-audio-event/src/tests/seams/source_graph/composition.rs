#[cfg(test)]
#[path = "../../source_graph_composition.rs"]
pub(crate) mod tests;

#[cfg(test)]
use super::SourceGraphNodeKind as Kind;
#[cfg(test)]
use super::{GraphPin, GraphSignal, GraphValue, SourceGraphDefinition};
#[cfg(test)]
use std::collections::BTreeMap;
