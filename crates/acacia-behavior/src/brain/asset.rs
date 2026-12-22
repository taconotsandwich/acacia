//! Reading a compiled graph asset from a script, as the managed
//! `BehaviorGraphAsset` reads the same file.

use std::sync::Arc;

use acacia_binary::Table;
use acacia_core::{Asset, AssetRef, Resource};
use acacia_script_host::ctx::ScriptCtx;
use acacia_tree::{TreeError, TreeObject, TreeReader, TreeWriter};
use base64::Engine;

use super::error::AgentBrainError;
use crate::BehaviorGraph;
use crate::graph::RUNTIME_BYTES_FIELD;

/// The data asset a graph compiles to: one field holding the runtime bytes.
#[derive(Debug, Default)]
struct GraphAssetPayload {
    runtime_bytes_base64: String,
}

impl Resource for GraphAssetPayload {}

impl Asset for GraphAssetPayload {
    const TYPE_NAME: &'static str = <BehaviorGraph as Asset>::TYPE_NAME;
}

acacia_tree::object_codec!(GraphAssetPayload);

impl TreeObject for GraphAssetPayload {
    const NAME: &'static str = "Acacia.Engine.Behavior.BehaviorGraphAsset";
    const KEYS: &'static [&'static str] = &[RUNTIME_BYTES_FIELD];

    fn write_fields(&mut self, writer: &mut TreeWriter) -> Result<Table, TreeError> {
        let mut table = Table::new();
        writer.enter()?;
        writer.field(&mut table, RUNTIME_BYTES_FIELD, &mut self.runtime_bytes_base64)?;
        writer.exit();
        Ok(table)
    }

    fn read_fields<'a>(
        &mut self,
        reader: &mut TreeReader<'a>,
        table: &'a Table,
        reserved: usize,
    ) -> Result<(), TreeError> {
        let Some(_) = reader.version(table, Self::VERSION)? else {
            return Ok(());
        };
        let mut found = reserved;
        reader.field(
            table,
            &mut found,
            RUNTIME_BYTES_FIELD,
            &[],
            &mut self.runtime_bytes_base64,
        )?;
        reader.end_table(table, found, Self::KEYS, reserved != 0)
    }
}

/// The graph `graph` names, read through the owner's asset seam.
pub(super) fn load_graph(
    cx: &ScriptCtx<'_>,
    graph: AssetRef<BehaviorGraph>,
) -> Result<Arc<BehaviorGraph>, AgentBrainError> {
    if graph.is_nil() {
        return Err(AgentBrainError::NoGraph);
    }
    let unavailable = |reason: String| AgentBrainError::GraphUnavailable { graph, reason };
    let payload = cx
        .load_data(AssetRef::<GraphAssetPayload>::new(graph.id()))
        .map_err(|error| unavailable(error.to_string()))?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload.runtime_bytes_base64)
        .map_err(|error| unavailable(error.to_string()))?;
    BehaviorGraph::from_runtime_bytes(&bytes)
        .map(Arc::new)
        .map_err(|error| unavailable(error.to_string()))
}
