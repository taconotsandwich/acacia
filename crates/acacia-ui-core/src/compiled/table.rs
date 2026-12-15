use acacia_ui_api::UICollectionFieldId;
use serde::{Deserialize, Serialize};

use super::{CompiledNodeId, CompiledStringId};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompiledTableColumn {
    pub name: CompiledStringId,
    pub header: CompiledNodeId,
    pub cell: CompiledNodeId,
    pub field: UICollectionFieldId,
    pub sortable: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompiledTable {
    pub view: CompiledNodeId,
    pub header: CompiledNodeId,
    pub columns: Vec<CompiledTableColumn>,
}
