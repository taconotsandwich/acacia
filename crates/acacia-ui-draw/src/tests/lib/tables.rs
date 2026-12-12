// -----------------------------------------------------------------------
// Table painting: the table grid box carries the table's background, and
// collapsed borders paint once per grid line segment in the colour of the
// side that won it (CSS 2.1 §17.5.1, §17.6.2).
// -----------------------------------------------------------------------

/// Every fill of `color` the frame painted, as `[x, y, width, height]`.
fn fills_of(world: &World, color: [f32; 4]) -> Vec<[f32; 4]> {
    let list = world.resource::<UiDrawList>();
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
    let markup = r#"<html><head><style>
html, body { margin: 0; padding: 0; }
table { border-spacing: 0; background-color: rgba(255, 0, 0, 1); }
caption { height: 12px; }
td { width: 40px; height: 20px; }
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
    let markup = r#"<html><head><style>
html, body { margin: 0; padding: 0; }
table { border-collapse: collapse; border: 4px solid rgba(0, 0, 255, 1); }
td { width: 20px; height: 10px; padding: 0; border: 2px solid rgba(0, 255, 0, 1); }
</style></head><body><table><tr><td></td><td></td></tr></table></body></html>"#;
    let (mut world, _entity) = input_canvas(markup, 200, 200);
    ui_paint_system(&mut world);

    let list = world.resource::<UiDrawList>();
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
