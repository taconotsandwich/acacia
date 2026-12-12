//! The table boxes a caller marks on layout nodes for CSS 2.1 §17 table
//! layout, and the geometry a laid-out table reports back.

use acacia_ui_style::{
    BorderCollapse, BorderStyle, CaptionSide, ComputedStyle, Display, TableLayout, VerticalAlign, Visibility,
};

/// The part a layout node plays in a table (CSS 2.1 §17.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableBox {
    pub role: TableRole,
    /// The box's border styles, top, right, bottom and left, which decide
    /// border conflicts in the collapsing border model.
    pub border_styles: [TableEdge; 4],
    /// `visibility: collapse`: a collapsed row, row group, column or
    /// column group takes no space (CSS 2.1 §17.5.5).
    pub collapse: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TableRole {
    /// `display: table` or `inline-table`: the table wrapper box with its
    /// table grid box.
    Table(TableFormat),
    Caption(CaptionSide),
    RowGroup(RowGroupKind),
    Row,
    Cell(TableCellSpec),
    /// `display: table-column-group`, standing for `span` columns when it
    /// holds no columns of its own.
    ColumnGroup {
        span: u32,
    },
    /// `display: table-column`, standing for `span` columns.
    Column {
        span: u32,
    },
}

/// The table-wide properties table layout reads from the table box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableFormat {
    pub layout: TableLayout,
    pub border_collapse: BorderCollapse,
    /// `border-spacing`, horizontal then vertical, in pixels.
    pub border_spacing: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowGroupKind {
    Header,
    Body,
    Footer,
}

/// A cell's slots and how its content sits in them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableCellSpec {
    /// The columns the cell spans, at least 1.
    pub columns: u32,
    /// The rows the cell spans; 0 spans to the end of its row group
    /// (HTML §4.9.12).
    pub rows: u32,
    pub align: CellAlign,
}

/// `vertical-align` on a table cell (CSS 2.1 §17.5.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellAlign {
    Top,
    Middle,
    Bottom,
    Baseline,
}

/// What one side's `border-style` means to border conflict resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableEdge {
    /// `none`: the side yields to every other border.
    None,
    /// `hidden`: the side suppresses every border it meets.
    Hidden,
    /// A drawn style: the side competes by its width.
    Drawn,
}

/// The column and row counts the markup gives a box: `colspan` and
/// `rowspan` on a cell, `span` on a column or column group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableSpans {
    pub columns: u32,
    pub rows: u32,
}

impl Default for TableSpans {
    fn default() -> Self {
        Self { columns: 1, rows: 1 }
    }
}

/// The table box `style` makes, or `None` for a box outside the table
/// model.
pub fn table_box(style: &ComputedStyle, spans: TableSpans) -> Option<TableBox> {
    let role = match style.display {
        Display::Table | Display::InlineTable => TableRole::Table(TableFormat {
            layout: style.table_layout,
            border_collapse: style.border_collapse,
            border_spacing: style.border_spacing,
        }),
        Display::TableCaption => TableRole::Caption(style.caption_side),
        Display::TableHeaderGroup => TableRole::RowGroup(RowGroupKind::Header),
        Display::TableRowGroup => TableRole::RowGroup(RowGroupKind::Body),
        Display::TableFooterGroup => TableRole::RowGroup(RowGroupKind::Footer),
        Display::TableRow => TableRole::Row,
        Display::TableCell => TableRole::Cell(TableCellSpec {
            columns: spans.columns.max(1),
            rows: spans.rows,
            align: match style.vertical_align {
                VerticalAlign::Top | VerticalAlign::TextTop => CellAlign::Top,
                VerticalAlign::Middle => CellAlign::Middle,
                VerticalAlign::Bottom | VerticalAlign::TextBottom => CellAlign::Bottom,
                VerticalAlign::Baseline | VerticalAlign::Sub | VerticalAlign::Super | VerticalAlign::Length(_) => {
                    CellAlign::Baseline
                }
            },
        }),
        Display::TableColumnGroup => TableRole::ColumnGroup {
            span: spans.columns.max(1),
        },
        Display::TableColumn => TableRole::Column {
            span: spans.columns.max(1),
        },
        _ => return None,
    };
    let edge = |style: BorderStyle| match style {
        BorderStyle::None => TableEdge::None,
        BorderStyle::Hidden => TableEdge::Hidden,
        _ => TableEdge::Drawn,
    };
    let sides = &style.border_style;
    Some(TableBox {
        role,
        border_styles: [edge(sides.top), edge(sides.right), edge(sides.bottom), edge(sides.left)],
        collapse: style.visibility == Visibility::Collapse,
    })
}

/// Where a laid-out table put its grid, columns, rows and cells, relative
/// to the table's border box.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableGeometry {
    /// The table grid box, `[x, y, width, height]`: the table box without
    /// its captions, which carries the table's background and borders.
    pub grid: [f32; 4],
    /// Each column's `[x, width]`; a collapsed column is 0 wide.
    pub columns: Vec<[f32; 2]>,
    /// Each row's `[y, height]`; a collapsed row is 0 high.
    pub rows: Vec<[f32; 2]>,
    pub cells: Vec<TableCellSlot>,
    /// The resolved borders of the collapsing border model.
    pub collapsed_borders: Option<CollapsedBorders>,
}

/// The slots a cell occupies in its table's grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableCellSlot {
    pub node: taffy::NodeId,
    pub row: u32,
    pub column: u32,
    pub rows: u32,
    pub columns: u32,
}

/// The width of every grid line segment after border conflict resolution
/// (CSS 2.1 §17.6.2.1).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CollapsedBorders {
    pub rows: usize,
    pub columns: usize,
    /// `(rows + 1) * columns` segments: the line above row `r`, column `c`
    /// at `r * columns + c`.
    pub horizontal: Vec<f32>,
    /// `rows * (columns + 1)` segments: the line left of column `c`, row
    /// `r` at `r * (columns + 1) + c`.
    pub vertical: Vec<f32>,
}

impl CollapsedBorders {
    /// The segment above row `row` in column `column`.
    pub fn horizontal(&self, row: usize, column: usize) -> f32 {
        self.horizontal[row * self.columns + column]
    }

    /// The segment left of column `column` in row `row`.
    pub fn vertical(&self, row: usize, column: usize) -> f32 {
        self.vertical[row * (self.columns + 1) + column]
    }
}
