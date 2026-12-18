// -----------------------------------------------------------------------
// Table painting: the table grid box carries the table's background, and
// collapsed borders paint once per grid line segment in the colour of the
// side that won it (CSS 2.1 §17.5.1, §17.6.2).
// -----------------------------------------------------------------------

/// Every fill of `color` the frame painted, as `[x, y, width, height]`.
fn fills_of(world: &World, color: [f32; 4]) -> Vec<[f32; 4]> {
    let list = world.resource::<UIDrawList>();
    list.rect_instances
        .iter()
        .filter(|rect| rect.border_widths == [0.0; 4] && rect.color == color)
        .map(|rect| [rect.position[0], rect.position[1], rect.size[0], rect.size[1]])
        .collect()
}

const TABLE_RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const TABLE_BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const TABLE_GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

/// A caption sits outside the table grid box, so the table's background
/// starts below it.
#[test]
fn a_table_paints_its_background_on_its_grid_box_not_its_caption() {
    let markup = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
table { border-spacing: 0; background-color: rgba(255, 0, 0, 1); }
caption { height: 12px; }
td { width: 40px; height: 20px; padding: 0; }
</style></head><body><table><caption></caption><tr><td></td></tr></table></body></html>"#;
    let (mut world, _entity) = input_canvas(markup, 200, 200);
    ui_paint_system(&mut world);

    assert_eq!(fills_of(&world, TABLE_RED), vec![[0.0, 12.0, 40.0, 20.0]]);
}

/// The table's blue 4px border wins the outer edges and the cells' green
/// 2px border the line between them; each segment is one fill centred on
/// its grid line, and no cell paints a ring of its own.
#[test]
fn collapsed_borders_paint_each_segment_once_in_the_winning_colour() {
    let markup = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
table { border-collapse: collapse; border: 4px solid rgba(0, 0, 255, 1); }
td { width: 20px; height: 10px; padding: 0; border: 2px solid rgba(0, 255, 0, 1); }
</style></head><body><table><tr><td></td><td></td></tr></table></body></html>"#;
    let (mut world, _entity) = input_canvas(markup, 200, 200);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    assert!(
        list.rect_instances.iter().all(|rect| rect.border_widths == [0.0; 4]),
        "collapsed borders paint as segments, not rings"
    );
    // Each column is 20 wide plus half of each collapsed border beside it
    // (2 + 1 and 1 + 2) inside the table's 2px outer half borders: the grid
    // lines fall at x = 2, 25 and 48, and at y = 2 and 16. Vertical
    // segments reach over the corners by half the horizontal border there.
    assert_eq!(fills_of(&world, TABLE_GREEN), vec![[24.0, 0.0, 2.0, 18.0]]);
    let blue = fills_of(&world, TABLE_BLUE);
    assert!(blue.contains(&[2.0, 0.0, 23.0, 4.0]), "the top edge over the first column: {blue:?}");
    assert!(blue.contains(&[0.0, 0.0, 4.0, 18.0]), "the left edge: {blue:?}");
    assert!(blue.contains(&[46.0, 0.0, 4.0, 18.0]), "the right edge: {blue:?}");
    assert!(blue.contains(&[25.0, 14.0, 23.0, 4.0]), "the bottom edge under the second column: {blue:?}");
}

/// A collapsed segment won by a dashed border paints dashes along the
/// segment, in a ring whose one side spans the segment's width (CSS 2.1
/// §17.6.2.1).
#[test]
fn css21_17_6_2_1_a_collapsed_segment_paints_in_its_winning_border_style() {
    let markup = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
table { border-collapse: collapse; }
td { width: 20px; height: 10px; padding: 0; border: 2px dashed rgba(0, 255, 0, 1); }
#double { border-right: 6px double rgba(0, 0, 255, 1); }
</style></head><body><table><tr><td id="double"></td><td></td></tr></table></body></html>"#;
    let (mut world, _entity) = input_canvas(markup, 200, 200);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    let styled: Vec<_> = list
        .rect_instances
        .iter()
        .enumerate()
        .filter_map(|(index, rect)| list.rect_borders.get(&index).map(|border| (rect, border)))
        .collect();
    assert!(!styled.is_empty(), "styled segments paint as rings");
    assert!(
        styled.iter().all(|(rect, _)| rect.border_widths.iter().filter(|w| **w > 0.0).count() == 1),
        "each ring has one side spanning its segment"
    );
    let double = styled
        .iter()
        .find(|(rect, _)| rect.color == TABLE_BLUE)
        .expect("the 6px double border wins the line between the cells");
    assert_eq!(double.0.border_widths, [0.0, 0.0, 0.0, 6.0]);
    assert_eq!(double.1.styles[3], acacia_ui_paint::UIBorderStyle::Double);
    let dashed = styled
        .iter()
        .find(|(rect, _)| rect.color == TABLE_GREEN && rect.border_widths[0] > 0.0)
        .expect("a dashed horizontal segment");
    assert_eq!(dashed.1.styles[0], acacia_ui_paint::UIBorderStyle::Dashed);
}

/// A cell paints segments other boxes' borders won, so a new colour on the
/// row repaints the cells under it.
#[test]
fn css21_17_6_2_a_collapsed_segment_repaints_when_its_winning_border_changes_colour() {
    let markup = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
table { border-collapse: collapse; }
td { width: 20px; height: 10px; padding: 0; }
tr { border: 4px solid rgba(255, 0, 0, 1); }
tr.blue { border-color: rgba(0, 0, 255, 1); }
</style></head><body><table><tr id="row"><td></td></tr></table></body></html>"#;
    let (mut world, entity) = input_canvas(markup, 200, 200);
    ui_paint_system(&mut world);
    assert!(!fills_of(&world, TABLE_RED).is_empty(), "the row's red border wins");

    let row = node_index(&world, entity, "#row");
    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .live_node_mut(row)
        .unwrap()
        .write_class("blue", true);
    placeholder_frame(&mut world);

    assert!(fills_of(&world, TABLE_RED).is_empty(), "no segment keeps the old colour");
    assert_eq!(fills_of(&world, TABLE_BLUE).len(), 4, "the cell paints its four segments blue");
}

/// Under `empty-cells: hide` an empty cell paints neither its background
/// nor its borders, white space and all; a cell with content still does
/// (CSS 2.1 §17.6.1.1).
#[test]
fn css21_17_6_1_1_empty_cells_hide_paints_nothing_around_an_empty_cell() {
    let markup = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
table { border-spacing: 0; empty-cells: hide; }
td {
    width: 20px; height: 10px; padding: 0;
    background-color: rgba(255, 0, 0, 1); border: 1px solid rgba(0, 0, 255, 1);
}
</style></head><body><table><tr><td> </td><td>x</td></tr></table></body></html>"#;
    let (mut world, _entity) = input_canvas(markup, 200, 200);
    ui_paint_system(&mut world);

    assert_eq!(fills_of(&world, TABLE_RED).len(), 1, "only the cell with content paints its background");
    let list = world.resource::<UIDrawList>();
    let rings = list
        .rect_instances
        .iter()
        .filter(|rect| rect.color == TABLE_BLUE && rect.border_widths != [0.0; 4])
        .count();
    assert_eq!(rings, 1, "only the cell with content paints its border");
}

/// Cells paint above every row: a cell spanning two rows covers the second
/// row's background, though that row comes after it in the tree (CSS 2.1
/// §17.5.1).
#[test]
fn css21_17_5_1_a_spanning_cell_paints_over_the_rows_it_spans() {
    let markup = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
table { border-spacing: 0; }
td { width: 20px; height: 10px; padding: 0; }
#second { background-color: rgba(0, 0, 255, 1); }
#span { background-color: rgba(255, 0, 0, 1); }
</style></head><body>
<table><tr><td id="span" rowspan="2"></td><td></td></tr><tr id="second"><td></td></tr></table></body></html>"#;
    let (mut world, _entity) = input_canvas(markup, 200, 200);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    let order = |color: [f32; 4]| {
        list.rect_instances
            .iter()
            .position(|rect| rect.border_widths == [0.0; 4] && rect.color == color)
            .unwrap_or_else(|| panic!("a fill of {color:?}"))
    };
    assert!(
        order(TABLE_BLUE) < order(TABLE_RED),
        "the second row's background is painted under the spanning cell"
    );
}
