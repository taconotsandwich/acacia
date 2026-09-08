use acacia_ui_api::UiCollectionFieldId;
use serde::{Deserialize, Serialize};

use super::{CompiledNodeId, CompiledStringId};

/// Immutable column geometry shared by the header and every projected row.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum CompiledColumnWidth {
    Fixed(f32),
    Fraction(f32),
}

impl CompiledColumnWidth {
    pub fn is_valid(self) -> bool {
        let value = match self {
            Self::Fixed(value) | Self::Fraction(value) => value,
        };
        value.is_finite() && value > 0.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompiledTableColumn {
    pub name: CompiledStringId,
    pub header: CompiledNodeId,
    pub cell: CompiledNodeId,
    pub field: UiCollectionFieldId,
    pub width: CompiledColumnWidth,
    pub sortable: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompiledTable {
    pub view: CompiledNodeId,
    pub header: CompiledNodeId,
    pub columns: Vec<CompiledTableColumn>,
}
