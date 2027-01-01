// CSS 2.1 §17 table layout. Every expected number follows from the column
// and row rules by hand: a column is as wide as its widest cell, spacing
// sits before, between and after the columns and rows, and a table whose
// width is `auto` shrinks to its columns.

use acacia_ui_style::{BorderCollapse, CaptionSide, TableLayout, VerticalAlign, Visibility};

/// A table box under construction: each part is added with its style and
/// its `colspan`, `rowspan` or `span`.
struct Table {
    tree: LayoutTree,
    root: taffy::NodeId,
}

impl Table {
    fn new() -> Self {
        let mut tree = LayoutTree::new();
        let root = tree.add_test_node(
            computed_to_taffy(&ComputedStyle {
                display: Display::Block,
                width: LengthPercentageAuto::Px(800.0),
                ..Default::default()
            }),
            0,
        );
        Self { tree, root }
    }

    fn part(&mut self, parent: Option<taffy::NodeId>, style: ComputedStyle, spans: TableSpans) -> taffy::NodeId {
        let node = self.tree.add_test_node(computed_to_taffy(&style), 0);
        self.tree.set_table_box(node, table_box(&style, spans));
        self.tree.add_child(parent.unwrap_or(self.root), node);
        node
    }

    fn display(&mut self, parent: taffy::NodeId, display: Display) -> taffy::NodeId {
        self.part(
            Some(parent),
            ComputedStyle {
                display,
                ..Default::default()
            },
            TableSpans::default(),
        )
    }

    /// A cell holding a `width` by `height` block, spanning `spans`.
    fn cell(&mut self, row: taffy::NodeId, width: f32, height: f32, spans: TableSpans) -> taffy::NodeId {
        let style = ComputedStyle {
            display: Display::TableCell,
            vertical_align: VerticalAlign::Top,
            ..Default::default()
        };
        let cell = self.part(Some(row), style, spans);
        self.block(cell, width, height);
        cell
    }

    fn block(&mut self, parent: taffy::NodeId, width: f32, height: f32) -> taffy::NodeId {
        let block = self.tree.add_test_node(
            computed_to_taffy(&ComputedStyle {
                display: Display::Block,
                width: LengthPercentageAuto::Px(width),
                height: LengthPercentageAuto::Px(height),
                ..Default::default()
            }),
            0,
        );
        self.tree.add_child(parent, block);
        block
    }

    fn compute(&mut self) {
        self.tree.compute(800.0, 600.0);
    }

    fn geometry(&self, table: taffy::NodeId) -> &TableGeometry {
        self.tree.table_geometry(table).expect("the table was laid out")
    }
}

fn table_style(spacing: f32) -> ComputedStyle {
    ComputedStyle {
        display: Display::Table,
        border_spacing: [spacing, spacing],
        ..Default::default()
    }
}

fn spans(columns: u32, rows: u32) -> TableSpans {
    TableSpans { columns, rows }
}

#[test]
fn an_auto_table_shrinks_to_its_widest_cells_with_spacing_around_them() {
    let mut t = Table::new();
    let table = t.part(None, table_style(2.0), TableSpans::default());
    let body = t.display(table, Display::TableRowGroup);
    let first = t.display(body, Display::TableRow);
    let second = t.display(body, Display::TableRow);
    t.cell(first, 50.0, 20.0, TableSpans::default());
    t.cell(first, 30.0, 20.0, TableSpans::default());
    t.cell(second, 40.0, 20.0, TableSpans::default());
    let last = t.cell(second, 60.0, 20.0, TableSpans::default());
    t.compute();

    let geometry = t.geometry(table);
    assert_eq!(geometry.columns, vec![[2.0, 50.0], [54.0, 60.0]]);
    assert_eq!(geometry.rows, vec![[2.0, 20.0], [24.0, 20.0]]);
    // 50 + 60 and three spacings across, 20 + 20 and three spacings down.
    let table_rect = t.tree.layout(table);
    assert_eq!((table_rect.width(), table_rect.height()), (116.0, 46.0));
    // The body starts at the first column and row; the second row and its
    // last cell sit where the grid puts them, relative to their parents.
    let body_rect = t.tree.layout(body);
    assert_eq!((body_rect.x(), body_rect.y(), body_rect.width(), body_rect.height()), (2.0, 2.0, 112.0, 42.0));
    assert_eq!(t.tree.layout(second).y(), 22.0);
    let cell = t.tree.layout(last);
    assert_eq!((cell.x(), cell.y(), cell.width(), cell.height()), (52.0, 0.0, 60.0, 20.0));
}

#[test]
fn spans_take_free_slots_and_rowspan_zero_reaches_the_end_of_its_group() {
    let mut t = Table::new();
    let table = t.part(None, table_style(0.0), TableSpans::default());
    let body = t.display(table, Display::TableRowGroup);
    let rows: Vec<_> = (0..3).map(|_| t.display(body, Display::TableRow)).collect();
    let tall = t.cell(rows[0], 10.0, 10.0, spans(1, 0));
    let b = t.cell(rows[0], 10.0, 10.0, TableSpans::default());
    let c = t.cell(rows[1], 10.0, 10.0, TableSpans::default());
    let d = t.cell(rows[2], 10.0, 10.0, spans(2, 1));
    let foot = t.display(table, Display::TableFooterGroup);
    let foot_row = t.display(foot, Display::TableRow);
    let wide = t.cell(foot_row, 10.0, 10.0, spans(3, 5));
    t.compute();

    let slots: Vec<_> = t
        .geometry(table)
        .cells
        .iter()
        .map(|slot| (slot.node, slot.row, slot.column, slot.rows, slot.columns))
        .collect();
    assert_eq!(
        slots,
        vec![
            (tall, 0, 0, 3, 1),
            (b, 0, 1, 1, 1),
            (c, 1, 1, 1, 1),
            // The tall cell still holds column 0, so the spanning cell
            // starts past it and widens the grid to three columns.
            (d, 2, 1, 1, 2),
            // A rowspan past the last row of its group ends there.
            (wide, 3, 0, 1, 3),
        ]
    );
    assert_eq!(t.geometry(table).columns.len(), 3);
}

#[test]
fn a_header_group_leads_and_a_footer_group_trails_the_bodies() {
    let mut t = Table::new();
    let table = t.part(None, table_style(0.0), TableSpans::default());
    let foot = t.display(table, Display::TableFooterGroup);
    let body = t.display(table, Display::TableRowGroup);
    let head = t.display(table, Display::TableHeaderGroup);
    for (group, height) in [(foot, 30.0), (body, 20.0), (head, 10.0)] {
        let row = t.display(group, Display::TableRow);
        t.cell(row, 10.0, height, TableSpans::default());
    }
    t.compute();

    assert_eq!(t.geometry(table).rows, vec![[0.0, 10.0], [10.0, 20.0], [30.0, 30.0]]);
    assert_eq!(t.tree.layout(head).y(), 0.0);
    assert_eq!(t.tree.layout(body).y(), 10.0);
    assert_eq!(t.tree.layout(foot).y(), 30.0);
}

#[test]
fn a_row_covered_only_by_a_rowspan_shares_the_spanning_cells_height() {
    let mut t = Table::new();
    let table = t.part(None, table_style(0.0), TableSpans::default());
    let body = t.display(table, Display::TableRowGroup);
    let first = t.display(body, Display::TableRow);
    t.display(body, Display::TableRow);
    t.cell(first, 10.0, 60.0, spans(1, 2));
    t.compute();

    assert_eq!(t.geometry(table).rows, vec![[0.0, 30.0], [30.0, 30.0]]);
}

#[test]
fn width_past_every_maximum_goes_to_auto_columns_after_percentages_and_lengths() {
    let mut t = Table::new();
    let style = ComputedStyle {
        width: LengthPercentageAuto::Px(300.0),
        ..table_style(0.0)
    };
    let table = t.part(None, style, TableSpans::default());
    let row = t.display(table, Display::TableRow);
    let quarter = t.cell(row, 20.0, 10.0, TableSpans::default());
    t.cell(row, 50.0, 10.0, TableSpans::default());
    let fixed = t.cell(row, 10.0, 10.0, TableSpans::default());
    let sized = |width| ComputedStyle {
        display: Display::TableCell,
        width,
        ..Default::default()
    };
    t.tree.set_style(quarter, computed_to_taffy(&sized(LengthPercentageAuto::Percent(25.0))));
    t.tree.set_style(fixed, computed_to_taffy(&sized(LengthPercentageAuto::Px(40.0))));
    t.compute();

    // A quarter of 300, the 40px column at its length, and the rest to the
    // automatic column.
    let widths: Vec<f32> = t.geometry(table).columns.iter().map(|column| column[1]).collect();
    assert_eq!(widths, vec![75.0, 185.0, 40.0]);
}

#[test]
fn a_narrow_auto_table_gives_each_column_its_minimum_first() {
    let mut t = Table::new();
    let style = ComputedStyle {
        width: LengthPercentageAuto::Px(10.0),
        ..table_style(0.0)
    };
    let table = t.part(None, style, TableSpans::default());
    let row = t.display(table, Display::TableRow);
    t.cell(row, 30.0, 10.0, TableSpans::default());
    t.cell(row, 20.0, 10.0, TableSpans::default());
    t.compute();

    // A table is never narrower than its columns' minimum.
    assert_eq!(t.tree.layout(table).width(), 50.0);
}

#[test]
fn a_fixed_table_takes_widths_from_its_columns_and_first_row_only() {
    let mut t = Table::new();
    let style = ComputedStyle {
        width: LengthPercentageAuto::Px(300.0),
        table_layout: TableLayout::Fixed,
        ..table_style(0.0)
    };
    let table = t.part(None, style, TableSpans::default());
    t.part(
        Some(table),
        ComputedStyle {
            display: Display::TableColumn,
            width: LengthPercentageAuto::Px(100.0),
            ..Default::default()
        },
        TableSpans::default(),
    );
    let first = t.display(table, Display::TableRow);
    t.cell(first, 10.0, 10.0, TableSpans::default());
    let sized = t.cell(first, 10.0, 10.0, TableSpans::default());
    t.tree.set_style(
        sized,
        computed_to_taffy(&ComputedStyle {
            display: Display::TableCell,
            width: LengthPercentageAuto::Px(50.0),
            ..Default::default()
        }),
    );
    t.cell(first, 10.0, 10.0, TableSpans::default());
    let second = t.display(table, Display::TableRow);
    t.cell(second, 10.0, 10.0, TableSpans::default());
    t.cell(second, 10.0, 10.0, TableSpans::default());
    // A wide cell past the first row does not widen its column.
    t.cell(second, 500.0, 10.0, TableSpans::default());
    t.compute();

    let widths: Vec<f32> = t.geometry(table).columns.iter().map(|column| column[1]).collect();
    assert_eq!(widths, vec![100.0, 50.0, 150.0]);
    assert_eq!(t.tree.layout(table).width(), 300.0);
}

#[test]
fn captions_sit_above_and_below_the_table_grid() {
    let mut t = Table::new();
    let table = t.part(None, table_style(0.0), TableSpans::default());
    let caption = |side| ComputedStyle {
        display: Display::TableCaption,
        caption_side: side,
        ..Default::default()
    };
    let bottom = t.part(Some(table), caption(CaptionSide::Bottom), TableSpans::default());
    t.block(bottom, 10.0, 15.0);
    let top = t.part(Some(table), caption(CaptionSide::Top), TableSpans::default());
    t.block(top, 10.0, 10.0);
    let row = t.display(table, Display::TableRow);
    t.cell(row, 40.0, 20.0, TableSpans::default());
    t.compute();

    assert_eq!(t.geometry(table).grid, [0.0, 10.0, 40.0, 20.0]);
    let top = t.tree.layout(top);
    assert_eq!((top.x(), top.y(), top.width(), top.height()), (0.0, 0.0, 40.0, 10.0));
    let bottom = t.tree.layout(bottom);
    assert_eq!((bottom.y(), bottom.height()), (30.0, 15.0));
    assert_eq!(t.tree.layout(table).height(), 45.0);
}

#[test]
fn vertical_align_places_cell_content_in_the_rows_height() {
    let mut t = Table::new();
    let table = t.part(None, table_style(0.0), TableSpans::default());
    let row = t.display(table, Display::TableRow);
    t.cell(row, 10.0, 40.0, TableSpans::default());
    let mut aligned = |align| {
        let cell = t.part(
            Some(row),
            ComputedStyle {
                display: Display::TableCell,
                vertical_align: align,
                ..Default::default()
            },
            TableSpans::default(),
        );
        (cell, t.block(cell, 10.0, 10.0))
    };
    let (middle_cell, middle) = aligned(VerticalAlign::Middle);
    let (_, bottom) = aligned(VerticalAlign::Bottom);
    let (_, top) = aligned(VerticalAlign::Top);
    t.compute();

    assert_eq!(t.tree.layout(middle).y(), 15.0);
    assert_eq!(t.tree.layout(bottom).y(), 30.0);
    assert_eq!(t.tree.layout(top).y(), 0.0);
    // The cell's border box still fills its row.
    assert_eq!(t.tree.layout(middle_cell).height(), 40.0);
    // A second layout keeps the content where the first put it.
    t.tree.mark_dirty(middle_cell);
    t.compute();
    assert_eq!(t.tree.layout(middle).y(), 15.0);
}

#[test]
fn collapsing_borders_keep_the_widest_and_hidden_suppresses_the_segment() {
    let mut t = Table::new();
    let bordered = |display, width: f32| ComputedStyle {
        display,
        border_width: Sides::all(LengthPercentage::Px(width)),
        border_style: Sides::all(BorderStyle::Solid),
        vertical_align: VerticalAlign::Top,
        ..Default::default()
    };
    let style = ComputedStyle {
        border_collapse: BorderCollapse::Collapse,
        ..bordered(Display::Table, 4.0)
    };
    let table = t.part(None, style, TableSpans::default());
    let row = t.display(table, Display::TableRow);
    let a = t.part(Some(row), bordered(Display::TableCell, 2.0), TableSpans::default());
    t.block(a, 20.0, 10.0);
    let mut wide = bordered(Display::TableCell, 2.0);
    wide.border_width.right = LengthPercentage::Px(6.0);
    wide.border_style.top = BorderStyle::Hidden;
    let b = t.part(Some(row), wide, TableSpans::default());
    t.block(b, 20.0, 10.0);
    t.compute();

    let borders = t.geometry(table).collapsed_borders.clone().expect("the borders collapse");
    // The table's 4px wins its outer edges, the cells' 6px their right
    // edge, and the hidden top of the second cell removes that segment.
    let widths = |segments: &[CollapsedSegment]| segments.iter().map(|segment| segment.width).collect::<Vec<_>>();
    assert_eq!(widths(&borders.vertical), vec![4.0, 2.0, 6.0]);
    assert_eq!(widths(&borders.horizontal), vec![4.0, 0.0, 4.0, 4.0]);
    // Each segment paints with the side that won it; a hidden one paints
    // nothing.
    assert_eq!(borders.vertical(0, 0).owner, Some((table, 3)));
    assert_eq!(borders.vertical(0, 1).owner, Some((a, 1)));
    assert_eq!(borders.vertical(0, 2).owner, Some((b, 1)));
    assert_eq!(borders.horizontal(0, 1).owner, None);
    // Half of each border lies inside the table and its cells: 2 + 20 + 1
    // across the first cell, 1 + 20 + 3 across the second.
    let widths: Vec<f32> = t.geometry(table).columns.iter().map(|column| column[1]).collect();
    assert_eq!(widths, vec![23.0, 24.0]);
    assert_eq!(t.tree.layout(table).width(), 2.0 + 23.0 + 24.0 + 3.0);
    let content = t.tree.layout(t.tree.children(a)[0]);
    assert_eq!((content.x(), content.y()), (2.0, 2.0));
}

#[test]
fn collapsed_rows_and_columns_take_no_space() {
    let mut t = Table::new();
    let table = t.part(None, table_style(0.0), TableSpans::default());
    t.display(table, Display::TableColumn);
    t.part(
        Some(table),
        ComputedStyle {
            display: Display::TableColumn,
            visibility: Visibility::Collapse,
            ..Default::default()
        },
        TableSpans::default(),
    );
    let first = t.display(table, Display::TableRow);
    let second = t.part(
        Some(table),
        ComputedStyle {
            display: Display::TableRow,
            visibility: Visibility::Collapse,
            ..Default::default()
        },
        TableSpans::default(),
    );
    for row in [first, second] {
        t.cell(row, 50.0, 20.0, TableSpans::default());
        t.cell(row, 30.0, 20.0, TableSpans::default());
    }
    t.compute();

    let geometry = t.geometry(table);
    assert_eq!(geometry.columns, vec![[0.0, 50.0], [50.0, 0.0]]);
    assert_eq!(geometry.rows, vec![[0.0, 20.0], [20.0, 0.0]]);
    let table_rect = t.tree.layout(table);
    assert_eq!((table_rect.width(), table_rect.height()), (50.0, 20.0));
}

#[test]
fn a_box_that_is_no_cell_stands_in_an_anonymous_row_and_cell() {
    let mut t = Table::new();
    let table = t.part(None, table_style(0.0), TableSpans::default());
    let loose = t.block(table, 30.0, 12.0);
    t.compute();

    let geometry = t.geometry(table);
    assert_eq!((geometry.columns.len(), geometry.rows.len()), (1, 1));
    assert_eq!(t.tree.layout(loose).width(), 30.0);
    assert_eq!(t.tree.layout(table).height(), 12.0);
}

#[test]
fn table_box_reads_the_role_spans_and_edges_from_the_style() {
    let style = ComputedStyle {
        display: Display::TableCell,
        vertical_align: VerticalAlign::Bottom,
        border_style: Sides {
            top: BorderStyle::Hidden,
            right: BorderStyle::Dashed,
            bottom: BorderStyle::None,
            left: BorderStyle::Double,
        },
        ..Default::default()
    };
    let part = table_box(&style, spans(0, 0)).expect("a cell is a table box");
    assert_eq!(
        part.role,
        TableRole::Cell(TableCellSpec {
            columns: 1,
            rows: 0,
            align: CellAlign::Bottom,
        })
    );
    assert_eq!(
        part.border_styles,
        [BorderStyle::Hidden, BorderStyle::Dashed, BorderStyle::None, BorderStyle::Double]
    );
    assert!(!part.collapse);
    let block = ComputedStyle {
        display: Display::Block,
        ..Default::default()
    };
    assert_eq!(table_box(&block, TableSpans::default()), None);
}

#[test]
fn zero_width_solid_borders_do_not_claim_collapsed_segments() {
    let mut t = Table::new();
    let zero_solid = |display| ComputedStyle {
        display,
        border_width: Sides::all(LengthPercentage::Px(0.0)),
        border_style: Sides::all(BorderStyle::Solid),
        vertical_align: VerticalAlign::Top,
        ..Default::default()
    };
    let table = t.part(
        None,
        ComputedStyle {
            border_collapse: BorderCollapse::Collapse,
            ..zero_solid(Display::Table)
        },
        TableSpans::default(),
    );
    let row = t.display(table, Display::TableRow);
    let cell = t.part(Some(row), zero_solid(Display::TableCell), TableSpans::default());
    t.block(cell, 20.0, 10.0);
    t.compute();

    let borders = t.geometry(table).collapsed_borders.as_ref().expect("the borders collapse");
    assert_eq!(borders.vertical(0, 0).owner, None);
    assert_eq!(borders.horizontal(0, 0).owner, None);
}

#[test]
fn cell_percentage_padding_resolves_against_table_inner_width() {
    let mut t = Table::new();
    let table = t.part(
        None,
        ComputedStyle {
            box_sizing: BoxSizing::BorderBox,
            width: LengthPercentageAuto::Px(140.0),
            padding: Sides::all(LengthPercentage::Px(20.0)),
            ..table_style(0.0)
        },
        TableSpans::default(),
    );
    let row = t.display(table, Display::TableRow);
    let cell = t.part(
        Some(row),
        ComputedStyle {
            display: Display::TableCell,
            vertical_align: VerticalAlign::Top,
            padding: Sides {
                left: LengthPercentage::Percent(10.0),
                ..Sides::all(LengthPercentage::Px(0.0))
            },
            ..Default::default()
        },
        TableSpans::default(),
    );
    let child = t.block(cell, 50.0, 10.0);
    t.compute();

    assert_eq!(t.tree.content_origin(cell).0, 10.0);
    assert_eq!(t.tree.layout(child).x(), 10.0);
}

#[test]
fn table_does_not_shrink_below_its_rows_when_height_is_smaller() {
    let mut t = Table::new();
    let table = t.part(
        None,
        ComputedStyle {
            height: LengthPercentageAuto::Px(20.0),
            ..table_style(0.0)
        },
        TableSpans::default(),
    );
    let row = t.display(table, Display::TableRow);
    t.cell(row, 40.0, 50.0, TableSpans::default());
    t.compute();

    assert_eq!(t.tree.layout(table).height(), 50.0);
    assert_eq!(t.geometry(table).grid[3], 50.0);
}

#[test]
fn colspan_column_metrics_subtract_intervening_border_spacing() {
    let mut t = Table::new();
    let table = t.part(None, table_style(10.0), TableSpans::default());
    let row = t.display(table, Display::TableRow);
    t.cell(row, 100.0, 10.0, spans(3, 1));
    t.compute();

    let widths: Vec<f32> = t.geometry(table).columns.iter().map(|column| column[1]).collect();
    assert_eq!(widths.iter().sum::<f32>(), 80.0);
    assert_eq!(t.tree.layout(table).width(), 120.0);
}

#[test]
fn out_of_flow_child_inside_a_row_group_creates_no_anonymous_row() {
    let mut t = Table::new();
    let table = t.part(None, table_style(10.0), TableSpans::default());
    let group = t.display(table, Display::TableRowGroup);
    let row = t.display(group, Display::TableRow);
    t.cell(row, 20.0, 20.0, TableSpans::default());
    let abs = t.tree.add_test_node(
        computed_to_taffy(&ComputedStyle {
            position: Position::Absolute,
            width: LengthPercentageAuto::Px(10.0),
            height: LengthPercentageAuto::Px(10.0),
            ..Default::default()
        }),
        0,
    );
    t.tree.add_child(group, abs);
    t.compute();

    assert_eq!(t.geometry(table).row_nodes, vec![Some(row)]);
    assert_eq!(t.tree.layout(table).height(), 40.0);
    assert_eq!(t.tree.layout(abs).width(), 10.0);
}

#[test]
fn fixed_layout_excess_width_goes_only_to_fixed_columns_when_no_auto_columns_exist() {
    let mut t = Table::new();
    let mut style = table_style(0.0);
    style.width = LengthPercentageAuto::Px(300.0);
    style.table_layout = TableLayout::Fixed;
    style.border_collapse = BorderCollapse::Collapse;
    let table = t.part(None, style, TableSpans::default());
    let row = t.display(table, Display::TableRow);
    let cell_w = |w| ComputedStyle {
        display: Display::TableCell,
        width: w,
        ..Default::default()
    };
    let c1 = t.part(Some(row), cell_w(LengthPercentageAuto::Px(20.0)), TableSpans::default());
    let c2 = t.part(Some(row), cell_w(LengthPercentageAuto::Px(10.0)), TableSpans::default());
    let c3 = t.part(
        Some(row),
        cell_w(LengthPercentageAuto::Percent(10.0)),
        TableSpans::default(),
    );
    t.compute();

    assert!((t.tree.layout(c1).width() - 180.0).abs() < 0.01);
    assert!((t.tree.layout(c2).width() - 90.0).abs() < 0.01);
    assert!((t.tree.layout(c3).width() - 30.0).abs() < 0.01);
}

#[test]
fn colspan_min_content_grows_fixed_column_before_auto_column() {
    let mut t = Table::new();
    let mut style = table_style(0.0);
    style.width = LengthPercentageAuto::Px(1.0);
    let table = t.part(None, style, TableSpans::default());
    let row1 = t.display(table, Display::TableRow);
    t.cell(row1, 90.0, 20.0, spans(2, 1));
    let row2 = t.display(table, Display::TableRow);
    let auto_cell = t.cell(row2, 10.0, 20.0, TableSpans::default());
    let fixed_cell = t.part(
        Some(row2),
        ComputedStyle {
            display: Display::TableCell,
            width: LengthPercentageAuto::Px(100.0),
            ..Default::default()
        },
        TableSpans::default(),
    );
    t.block(fixed_cell, 10.0, 20.0);
    t.compute();

    assert!((t.tree.layout(table).width() - 90.0).abs() < 0.01);
    assert!((t.tree.layout(auto_cell).width() - 10.0).abs() < 0.01);
    assert!((t.tree.layout(fixed_cell).width() - 80.0).abs() < 0.01);
}

#[test]
fn table_aspect_ratio_sets_height_and_transfers_min_height_to_width() {
    let mut t = Table::new();
    let mut s1 = table_style(0.0);
    s1.box_sizing = BoxSizing::BorderBox;
    s1.width = LengthPercentageAuto::Px(200.0);
    s1.aspect_ratio = Some(2.0);
    let t1 = t.part(None, s1, TableSpans::default());
    let r1 = t.display(t1, Display::TableRow);
    t.cell(r1, 10.0, 10.0, TableSpans::default());
    t.compute();
    assert!((t.tree.layout(t1).width() - 200.0).abs() < 0.01);
    assert!((t.tree.layout(t1).height() - 100.0).abs() < 0.01);

    let mut t2 = Table::new();
    let mut s2 = table_style(0.0);
    s2.box_sizing = BoxSizing::BorderBox;
    s2.min_height = LengthPercentageAuto::Px(200.0);
    s2.aspect_ratio = Some(1.0);
    let tab2 = t2.part(None, s2, TableSpans::default());
    let r2 = t2.display(tab2, Display::TableRow);
    t2.cell(r2, 10.0, 10.0, TableSpans::default());
    t2.compute();
    assert!((t2.tree.layout(tab2).width() - 200.0).abs() < 0.01);
    assert!((t2.tree.layout(tab2).height() - 200.0).abs() < 0.01);
}

#[test]
fn table_cell_percent_padding_resolves_against_row_width_excluding_border_spacing() {
    let mut t = Table::new();
    let mut style = table_style(10.0);
    style.width = LengthPercentageAuto::Px(120.0);
    style.box_sizing = BoxSizing::BorderBox;
    let table = t.part(None, style, TableSpans::default());
    let row = t.display(table, Display::TableRow);
    let td = t.part(
        Some(row),
        ComputedStyle {
            display: Display::TableCell,
            padding: Sides::all(LengthPercentage::Percent(30.0)),
            ..Default::default()
        },
        TableSpans::default(),
    );
    let content = t.block(td, 10.0, 10.0);
    t.compute();

    assert!((t.tree.layout(td).width() - 100.0).abs() < 0.01);
    assert!((t.tree.layout(content).x() - 30.0).abs() < 0.01);
}

#[test]
fn fixed_border_box_cell_floors_at_padding_and_percent_padding_keeps_column_width() {
    let mut t = Table::new();
    let mut style = table_style(0.0);
    style.table_layout = TableLayout::Fixed;
    style.width = LengthPercentageAuto::Px(300.0);
    let table = t.part(None, style, TableSpans::default());
    let row = t.display(table, Display::TableRow);
    let td1 = t.part(
        Some(row),
        ComputedStyle {
            display: Display::TableCell,
            box_sizing: BoxSizing::BorderBox,
            width: LengthPercentageAuto::Px(30.0),
            padding: Sides {
                left: LengthPercentage::Px(50.0),
                right: LengthPercentage::Px(50.0),
                ..Sides::all(LengthPercentage::Px(0.0))
            },
            ..Default::default()
        },
        TableSpans::default(),
    );
    let td2 = t.display(row, Display::TableCell);
    let td3 = t.display(row, Display::TableCell);
    t.compute();
    assert!((t.tree.layout(td1).width() - 100.0).abs() < 0.01);
    assert!((t.tree.layout(td2).width() - 100.0).abs() < 0.01);
    assert!((t.tree.layout(td3).width() - 100.0).abs() < 0.01);

    let mut t2 = Table::new();
    let tab2 = t2.part(None, table_style(0.0), TableSpans::default());
    let row2 = t2.display(tab2, Display::TableRow);
    let cell_style = ComputedStyle {
        display: Display::TableCell,
        width: LengthPercentageAuto::Px(100.0),
        border_width: Sides::all(LengthPercentage::Px(10.0)),
        border_style: Sides::all(BorderStyle::Solid),
        padding: Sides::all(LengthPercentage::Percent(30.0)),
        ..Default::default()
    };
    let c1 = t2.part(Some(row2), cell_style.clone(), TableSpans::default());
    t2.block(c1, 50.0, 50.0);
    let c2 = t2.part(Some(row2), cell_style, TableSpans::default());
    t2.block(c2, 50.0, 50.0);
    t2.compute();
    assert!((t2.tree.layout(tab2).width() - 240.0).abs() < 0.01);
    assert!((t2.tree.layout(c1).width() - 120.0).abs() < 0.01);
}

#[test]
fn table_first_row_baseline_uses_first_row_even_when_empty_or_non_baseline() {
    let mut t = Table::new();
    let mut style = table_style(0.0);
    style.border_width = Sides::all(LengthPercentage::Px(15.0));
    style.border_style = Sides::all(BorderStyle::Solid);
    let table = t.part(None, style.clone(), TableSpans::default());
    t.part(
        Some(table),
        ComputedStyle {
            display: Display::TableRow,
            height: LengthPercentageAuto::Px(20.0),
            ..Default::default()
        },
        TableSpans::default(),
    );
    let r2 = t.display(table, Display::TableRow);
    let td2 = t.cell(r2, 20.0, 10.0, TableSpans::default());
    t.tree.set_explicit_baseline(td2, Some(8.0));
    t.compute();
    // Empty first row sets the table baseline at the top of row 0 (15px),
    // not row 1's baseline.
    assert_eq!(t.tree.resolved_baseline(table), Some(15.0));

    let mut t2 = Table::new();
    let tab2 = t2.part(None, style, TableSpans::default());
    let r = t2.display(tab2, Display::TableRow);
    let td = t2.part(
        Some(r),
        ComputedStyle {
            display: Display::TableCell,
            vertical_align: VerticalAlign::Middle,
            padding: Sides::all(LengthPercentage::Px(4.0)),
            height: LengthPercentageAuto::Px(40.0),
            ..Default::default()
        },
        TableSpans::default(),
    );
    let _ = td;
    t2.compute();
    // Non-baseline cell in row 0 uses the cell's bottom content edge:
    // border_top (15) + row_height (48) - padding_bottom (4) = 59.
    assert_eq!(t2.tree.resolved_baseline(tab2), Some(59.0));
}
