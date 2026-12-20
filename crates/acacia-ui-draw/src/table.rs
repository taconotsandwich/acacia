//! Table painting (CSS 2.1 §17.5.1, §17.6): a table paints its background
//! and borders on its table grid box, rows, row groups and columns paint no
//! borders of their own, and in the collapsing border model each cell paints
//! the resolved grid line segments along its top and left edges, and along
//! the table's bottom and right edges where it reaches them, in place of its
//! own border.

use acacia_core::Rect;
use acacia_ui_layout::{CollapsedBorders, CollapsedSegment, LayoutTree, TableCellSlot, TableGeometry, TableRole};
use acacia_ui_mount::mounted::MountedDom;
use acacia_ui_mount::systems::geometry::boxes::effective_border_widths;
use acacia_ui_paint::{UIBorderStyle, UIRectBorder, UIRectInstance};
use acacia_ui_style::{BorderCollapse, ComputedStyle, Display, EmptyCells, LengthPercentage, Sides};

use super::srgb_rgba;

/// How a table part paints in place of its own style and box.
pub(super) struct TablePaint {
    /// The style to paint with, when the part's own borders give way.
    pub(super) style: Option<ComputedStyle>,
    pub(super) layout: Rect,
    /// Collapsed border segments painted over the part's background, each
    /// with the styles of a segment that is not solid.
    pub(super) segments: Vec<(UIRectInstance, Option<UIRectBorder>)>,
}

fn without_borders(style: &ComputedStyle) -> ComputedStyle {
    ComputedStyle {
        border_width: Sides::all(LengthPercentage::Px(0.0)),
        ..style.clone()
    }
}

/// What an empty cell under `empty-cells: hide` paints: no borders and no
/// background (CSS 2.1 §17.6.1.1).
fn hidden_cell(style: &ComputedStyle) -> ComputedStyle {
    ComputedStyle {
        background_color: acacia_core::Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        },
        background_image: Vec::new(),
        box_shadow: Vec::new(),
        ..without_borders(style)
    }
}

/// Whether the cell at `idx` is empty: it holds no in-flow or floating
/// box, and no text but white space its `white-space` collapses away (CSS
/// 2.1 §17.6.1.1).
fn is_empty_cell(view: MountedDom<'_>, idx: u32) -> bool {
    use acacia_text::WhiteSpace;
    use acacia_ui_style::Position;

    let collapses = matches!(view.style(idx).white_space, WhiteSpace::Normal | WhiteSpace::Nowrap);
    let blank = |text: Option<&str>| {
        text.is_none_or(|text| {
            text.is_empty() || (collapses && text.chars().all(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0C')))
        })
    };
    blank(view.text(idx))
        && view.children(idx).iter().all(|&child| {
            if view.node(child).is_text() {
                return blank(view.text(child));
            }
            let style = view.style(child);
            style.display == Display::None || matches!(style.position, Position::Absolute | Position::Fixed)
        })
}

/// How the table part at `idx`, laid out at `layout`, paints, or `None`
/// when it paints as any other box.
pub(super) fn table_paint(
    view: MountedDom<'_>,
    layout_tree: &LayoutTree,
    idx: u32,
    layout: &Rect,
    opacity: f32,
) -> Option<TablePaint> {
    let node = view.live_node(idx)?.state().taffy_node?;
    let part = layout_tree.table_box(node)?;
    let style = view.style(idx);
    match part.role {
        TableRole::Table(_) => {
            let geometry = layout_tree.table_geometry(node)?;
            Some(TablePaint {
                style: geometry.collapsed_borders.is_some().then(|| without_borders(style)),
                layout: Rect {
                    x: layout.x,
                    y: layout.y + geometry.grid[1],
                    width: layout.width,
                    height: geometry.grid[3],
                },
                segments: Vec::new(),
            })
        }
        TableRole::Row | TableRole::RowGroup(_) | TableRole::Column { .. } | TableRole::ColumnGroup { .. } => {
            effective_border_widths(style, layout.width)
                .iter()
                .any(|&width| width > 0.0)
                .then(|| TablePaint {
                    style: Some(without_borders(style)),
                    layout: *layout,
                    segments: Vec::new(),
                })
        }
        TableRole::Cell(_)
            if style.border_collapse == BorderCollapse::Separate
                && style.empty_cells == EmptyCells::Hide
                && is_empty_cell(view, idx) =>
        {
            Some(TablePaint {
                style: Some(hidden_cell(style)),
                layout: *layout,
                segments: Vec::new(),
            })
        }
        TableRole::Cell(_) if style.border_collapse == BorderCollapse::Collapse => {
            let geometry = layout_tree.table_geometry(layout_tree.enclosing_table(node)?)?;
            let borders = geometry.collapsed_borders.as_ref()?;
            let slot = geometry.cells.iter().find(|slot| slot.node == node)?;
            let origin = [
                layout.x - geometry.columns[slot.column as usize][0],
                layout.y - geometry.rows[slot.row as usize][0],
            ];
            Some(TablePaint {
                style: Some(without_borders(style)),
                layout: *layout,
                segments: cell_segments(view, layout_tree, geometry, borders, slot, origin, opacity),
            })
        }
        _ => None,
    }
}

/// The segments a cell paints, at table `origin` in the cell's space.
fn cell_segments(
    view: MountedDom<'_>,
    layout_tree: &LayoutTree,
    geometry: &TableGeometry,
    borders: &CollapsedBorders,
    slot: &TableCellSlot,
    origin: [f32; 2],
    opacity: f32,
) -> Vec<(UIRectInstance, Option<UIRectBorder>)> {
    let line_x = |column: usize| {
        origin[0]
            + match geometry.columns.get(column) {
                Some(track) => track[0],
                None => geometry.columns.last().map_or(0.0, |track| track[0] + track[1]),
            }
    };
    let line_y = |row: usize| {
        origin[1]
            + match geometry.rows.get(row) {
                Some(track) => track[0],
                None => geometry.rows.last().map_or(0.0, |track| track[0] + track[1]),
            }
    };
    let (row, column) = (slot.row as usize, slot.column as usize);
    let (rows, columns) = (slot.rows as usize, slot.columns as usize);
    let mut segments = Vec::new();
    // A segment is painted in its winning border's colour and style (CSS
    // 2.1 §17.6.2.1): a solid one as a fill, any other as a border ring
    // whose one side spans the segment's whole width, so dashes, dots and
    // double lines run along it.
    let mut paint = |x: f32, y: f32, width: f32, height: f32, segment: CollapsedSegment, across: bool| {
        let Some((owner, side)) = segment.owner else {
            return;
        };
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        let owner = view.style(layout_tree.node_data(owner).dom_index);
        let colors = &owner.border_color;
        let color = [colors.top, colors.right, colors.bottom, colors.left][side];
        let styles = &owner.border_style;
        let style = super::border::paint_border_style([styles.top, styles.right, styles.bottom, styles.left][side]);
        if color.a <= 0.0 || style == UIBorderStyle::None {
            return;
        }
        let color = srgb_rgba(color, opacity);
        if style == UIBorderStyle::Solid {
            segments.push((UIRectInstance::fill([x, y], [width, height], color, [0.0; 4]), None));
            return;
        }
        let (widths, styles) = if across {
            (
                [height, 0.0, 0.0, 0.0],
                [style, UIBorderStyle::None, UIBorderStyle::None, UIBorderStyle::None],
            )
        } else {
            (
                [0.0, 0.0, 0.0, width],
                [UIBorderStyle::None, UIBorderStyle::None, UIBorderStyle::None, style],
            )
        };
        segments.push((
            UIRectInstance::border_ring([x, y], [width, height], color, [0.0; 4], widths),
            Some(UIRectBorder::with_styles(color, styles)),
        ));
    };
    let horizontal = |line: usize, paint: &mut dyn FnMut(f32, f32, f32, f32, CollapsedSegment, bool)| {
        for c in column..column + columns {
            let segment = borders.horizontal(line, c);
            let x = line_x(c);
            paint(
                x,
                line_y(line) - segment.width / 2.0,
                line_x(c + 1) - x,
                segment.width,
                segment,
                true,
            );
        }
    };
    // A vertical segment reaches over the corners it meets by half the
    // widest horizontal segment there, so corners are covered.
    let corner = |line: usize, at: usize| {
        let left = at.checked_sub(1).map_or(0.0, |c| borders.horizontal(line, c).width);
        let right = if at < borders.columns {
            borders.horizontal(line, at).width
        } else {
            0.0
        };
        left.max(right) / 2.0
    };
    let vertical = |line: usize, paint: &mut dyn FnMut(f32, f32, f32, f32, CollapsedSegment, bool)| {
        for r in row..row + rows {
            let segment = borders.vertical(r, line);
            let top = line_y(r) - corner(r, line);
            let bottom = line_y(r + 1) + corner(r + 1, line);
            paint(
                line_x(line) - segment.width / 2.0,
                top,
                segment.width,
                bottom - top,
                segment,
                false,
            );
        }
    };
    horizontal(row, &mut paint);
    if row + rows == borders.rows {
        horizontal(borders.rows, &mut paint);
    }
    vertical(column, &mut paint);
    if column + columns == borders.columns {
        vertical(borders.columns, &mut paint);
    }
    segments
}
