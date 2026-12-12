//! The value types of the table longhands (CSS 2.1 §17).
//!
//! They are read by table layout and table painting only: a box that is not
//! part of a table computes them, and inherits the inherited ones, without
//! their changing anything about it.

use serde::{Deserialize, Serialize};

/// CSS `table-layout`: how a table's column widths are found (§17.5.2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TableLayout {
    /// Widths follow the content of every cell.
    #[default]
    Auto,
    /// Widths follow the columns and the first row only, when the table
    /// has a definite width.
    Fixed,
}

/// CSS `border-collapse`: whether cells keep their own borders (§17.6).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BorderCollapse {
    /// Each cell draws its own borders, `border-spacing` apart.
    #[default]
    Separate,
    /// Adjacent cells share one border, chosen by §17.6.2.1.
    Collapse,
}

/// CSS `caption-side`: which edge of the table a caption sits on (§17.4.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaptionSide {
    #[default]
    Top,
    Bottom,
}

/// CSS `empty-cells`: whether a cell with no content paints its borders and
/// background in the separated borders model (§17.6.1.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EmptyCells {
    #[default]
    Show,
    Hide,
}
