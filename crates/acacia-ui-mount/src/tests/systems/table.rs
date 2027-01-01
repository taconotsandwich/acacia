use super::{UIDocumentStore, input_canvas, ui_layout_system, ui_style_resolution_system};
use crate::semantics::UISemanticRole;
use crate::test_support::systems::with_canvas_mut;
#[test]
pub(in crate::systems) fn table_virtual_rows_use_the_header_origin_and_shared_column_widths() {
    crate::test_support::systems::table::table_virtual_rows_use_the_header_origin_and_shared_column_widths();
}

#[test]
fn table_fractional_columns_resize_with_the_viewport() {
    let (mut world, entity) = input_canvas(MARKUP, 500, 300);
    with_canvas_mut(&mut world, entity, |world, state| {
        fill(world, state, vec![record(1, "Label")]);
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    with_canvas_mut(&mut world, entity, |world, state| {
        let table = state
            .resolve(world, state.element_handle(world, "table").unwrap())
            .unwrap();
        assert!(state.write_class_slot(world, table, "wide", true));
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let table = state.element_handle(&world, "table").unwrap();
    let cell = state.collection_item_handle(&world, table, &key(1), "status").unwrap();
    let header = state.element_handle(&world, "status-header").unwrap();
    assert_eq!(
        state
            .layout_rect(&world, state.resolve(&world, cell).unwrap())
            .unwrap()
            .width(),
        280.0
    );
    assert_eq!(
        state
            .layout_rect(&world, state.resolve(&world, header).unwrap())
            .unwrap()
            .width(),
        280.0
    );
}

#[test]
fn static_html_table_lays_out_sections_colspan_and_rowspan_by_table_layout() {
    let markup = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; }
        table { width: 200px; border-spacing: 0; }
        td, th { padding: 0; line-height: 1; }
        #side { width: 80px; }
        #banner, #f1, #f2 { height: 20px; }
        #a, #b { height: 30px; }
    </style></head><body>
        <table id="t">
            <tfoot><tr id="f-row"><td id="f1">F1</td><td id="f2">F2</td></tr></tfoot>
            <thead><tr id="h-row"><th id="banner" colspan="2">Banner</th></tr></thead>
            <tbody>
                <tr id="r1"><td id="side" rowspan="2">Side</td><td id="a">A</td></tr>
                <tr id="r2"><td id="b">B</td></tr>
            </tbody>
        </table>
    </body></html>"#;
    let (mut world, entity) = input_canvas(markup, 400, 300);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let rect = |id: &str| {
        let handle = state.element_handle(&world, id).unwrap();
        state
            .layout_rect(&world, state.resolve(&world, handle).unwrap())
            .unwrap()
    };

    let banner = rect("banner");
    let side = rect("side");
    let a = rect("a");
    let b = rect("b");
    let f1 = rect("f1");
    let f2 = rect("f2");

    assert_eq!(banner.y(), 0.0, "thead renders before tbody and tfoot");
    assert_eq!(banner.width(), 200.0, "colspan=2 spans both columns");
    assert_eq!(side.x(), 0.0);
    assert_eq!(side.y(), 20.0);
    assert_eq!(side.width(), 80.0);
    assert_eq!(side.height(), 60.0, "rowspan=2 spans rows r1 and r2");
    assert_eq!(a.x(), 80.0);
    assert_eq!(a.y(), 20.0);
    assert_eq!(a.width(), 120.0);
    assert_eq!(b.x(), 80.0, "row r2 skips column occupied by rowspan");
    assert_eq!(b.y(), 50.0);
    assert_eq!(b.width(), 120.0);
    assert_eq!(f1.y(), 80.0, "tfoot renders after tbody regardless of source order");
    assert_eq!(f1.width(), 80.0, "footer aligns with column 0 width");
    assert_eq!(f2.x(), 80.0);
    assert_eq!(f2.width(), 120.0, "footer aligns with column 1 width");

    let r2 = rect("r2");
    assert_eq!(r2.y(), 50.0);
    assert_eq!(r2.height(), 30.0);
    assert_eq!(r2.width(), 200.0);
}

#[test]
fn changing_table_cell_spans_replans_layout() {
    let markup = r#"<!DOCTYPE html><html><head><style>
        table { width:200px; border-spacing:0; }
        td { padding:0; }
        td:not(#tall) { height:30px; }
    </style></head><body>
        <table><tbody>
            <tr><td id="wide" colspan="2"></td></tr>
            <tr><td id="tall"></td><td></td></tr>
            <tr><td id="last"></td><td></td></tr>
        </tbody></table>
    </body></html>"#;
    let (mut world, entity) = input_canvas(markup, 400, 300);
    let [wide, tall, last] = ["#wide", "#tall", "#last"].map(|sel| super::node_index(&world, entity, sel));
    let rect = |world: &acacia_ecs::World, node| super::canvas(world, entity).layout_rect(world, node).unwrap();
    assert_eq!(rect(&world, wide).width(), 200.0);
    assert_eq!(rect(&world, tall).height(), 30.0);
    assert_eq!(rect(&world, last).x(), rect(&world, tall).x());

    with_canvas_mut(&mut world, entity, |world, state| {
        assert!(state.set_value_slot(world, wide, "colspan", "1"));
        assert!(state.set_value_slot(world, tall, "rowspan", "2"));
    });
    ui_layout_system(&mut world);
    assert!(rect(&world, wide).width() < 200.0);
    assert_eq!(rect(&world, tall).height(), 60.0);
    assert!(rect(&world, last).x() > rect(&world, tall).x());
}

use crate::test_support::systems::table::{MARKUP, fill, key, record};

#[test]
fn static_html_table_places_captions_and_rows_only_a_rowspan_covers() {
    let markup = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; }
        table { border-spacing: 0; }
        caption { height: 12px; }
        td { height: 10px; padding: 0; }
        #tall { width: 30px; }
        #wide { width: 50px; }
    </style></head><body>
        <table id="t">
            <caption id="cap"></caption>
            <tr><td id="tall" rowspan="0"></td><td id="wide"></td></tr>
            <tr><td id="x"></td></tr>
            <tr id="only"></tr>
        </table>
    </body></html>"#;
    let (mut world, entity) = input_canvas(markup, 400, 300);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let rect = |id: &str| {
        let handle = state.element_handle(&world, id).unwrap();
        state
            .layout_rect(&world, state.resolve(&world, handle).unwrap())
            .unwrap()
    };

    let caption = rect("cap");
    assert_eq!((caption.y(), caption.width(), caption.height()), (0.0, 80.0, 12.0));
    let tall = rect("tall");
    assert_eq!((tall.x(), tall.y()), (0.0, 12.0), "the grid starts below the caption");
    assert_eq!(tall.height(), 20.0, "rowspan=0 spans every row of its group");
    let x = rect("x");
    assert_eq!(
        (x.x(), x.y()),
        (30.0, 22.0),
        "the second row skips the slot the tall cell holds"
    );
    let only = rect("only");
    assert_eq!(
        (only.y(), only.height()),
        (32.0, 0.0),
        "a row only a rowspan covers keeps its place"
    );
    assert_eq!(rect("t").height(), 32.0);
}

#[test]
fn a_static_table_tells_assistive_technology_its_caption_grid_and_each_cells_spans() {
    let markup = r#"<!DOCTYPE html><html><body>
        <table id="t">
            <caption>Results</caption>
            <tr id="r0"><td id="tall" rowspan="2">A</td><td id="b">B</td></tr>
            <tr id="r1"><td id="wide" colspan="2">C</td></tr>
        </table>
    </body></html>"#;
    let (mut world, entity) = input_canvas(markup, 400, 300);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let semantics = state.derive_semantics(&world);
    let info = |id: &str| {
        semantics
            .get(state.element_handle(&world, id).unwrap())
            .unwrap()
            .table
            .unwrap()
    };

    let table = semantics.get(state.element_handle(&world, "t").unwrap()).unwrap();
    assert_eq!(
        table.name.as_deref(),
        Some("Results"),
        "a table is named by its caption"
    );
    assert_eq!((info("t").row_count, info("t").column_count), (Some(2), Some(3)));
    assert_eq!(info("r1").row_index, Some(1));
    let tall = info("tall");
    assert_eq!(
        (tall.row_index, tall.column_index, tall.row_span, tall.column_span),
        (Some(0), Some(0), Some(2), Some(1))
    );
    let wide = info("wide");
    assert_eq!(
        (wide.row_index, wide.column_index, wide.row_span, wide.column_span),
        (Some(1), Some(1), Some(1), Some(2))
    );
}

#[test]
fn a_static_tables_headers_take_their_role_from_the_data_cells_beside_them() {
    let markup = r#"<!DOCTYPE html><html><body>
        <table>
            <tr><th id="corner"></th><th id="top">A</th><th id="top-right">B</th></tr>
            <tr><th id="side">One</th><td>1</td><td>2</td></tr>
            <tr><th id="side-2">Two</th><th id="inner">x</th><td>3</td></tr>
        </table>
    </body></html>"#;
    let (mut world, entity) = input_canvas(markup, 400, 300);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let semantics = state.derive_semantics(&world);
    let role = |id: &str| semantics.get(state.element_handle(&world, id).unwrap()).unwrap().role;

    for header in ["corner", "top", "top-right"] {
        assert_eq!(
            role(header),
            UISemanticRole::ColumnHeader,
            "{header}: its row holds no data"
        );
    }
    for header in ["side", "side-2"] {
        assert_eq!(
            role(header),
            UISemanticRole::RowHeader,
            "{header}: its column holds no data"
        );
    }
    assert_eq!(
        role("inner"),
        UISemanticRole::Cell,
        "data shares its row and its column"
    );
}

#[test]
fn a_header_scope_names_its_role_and_an_unknown_one_leaves_the_header_rule() {
    let markup = r#"<!DOCTYPE html><html><body>
        <table>
            <tr><th></th><th>A</th><th>B</th><th>C</th></tr>
            <tr><th>One</th><td>1</td><td>2</td><td>3</td></tr>
            <tr><th>Two</th><th id="auto">x</th><td>4</td><th id="col" scope="col">y</th></tr>
            <tr><th>Three</th><td>5</td><th id="row" scope="ROWGROUP">z</th><td>6</td></tr>
            <tr><th>Four</th><th id="unknown" scope="sideways">w</th><td>7</td>
                <th id="colgroup" scope="colgroup">v</th></tr>
            <tr><td>8</td><th id="row-scoped" scope="row">u</th><td>9</td><td>10</td></tr>
        </table>
    </body></html>"#;
    let (mut world, entity) = input_canvas(markup, 400, 300);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let semantics = state.derive_semantics(&world);
    let role = |id: &str| semantics.get(state.element_handle(&world, id).unwrap()).unwrap().role;

    assert_eq!(role("auto"), UISemanticRole::Cell, "data shares its row and its column");
    assert_eq!(
        role("unknown"),
        UISemanticRole::Cell,
        "an unknown scope is the automatic state"
    );
    assert_eq!(role("col"), UISemanticRole::ColumnHeader);
    assert_eq!(role("colgroup"), UISemanticRole::ColumnHeader);
    assert_eq!(
        role("row"),
        UISemanticRole::RowHeader,
        "scope keywords ignore ASCII case"
    );
    assert_eq!(role("row-scoped"), UISemanticRole::RowHeader);
}

/// Cells with no table around them are wrapped in an anonymous table and
/// row, so they sit side by side in one row rather than stack as blocks;
/// a box that becomes a cell joins the row (CSS 2.1 §17.2.1).
#[test]
fn css21_17_2_1_cells_outside_a_table_lay_out_in_an_anonymous_table() {
    let markup = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; }
        #host { padding: 5px; }
        #a, #b { width: 30px; height: 10px; }
        .cell { display: table-cell; }
    </style></head><body><div id="host"><div id="a" class="cell"></div><div id="b"></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(markup, 400, 300);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let rect = |world: &acacia_ecs::World, id: &str| {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).unwrap();
        let handle = state.element_handle(world, id).unwrap();
        state.layout_rect(world, state.resolve(world, handle).unwrap()).unwrap()
    };
    let a = rect(&world, "a");
    assert_eq!((a.x(), a.y(), a.width(), a.height()), (5.0, 5.0, 30.0, 10.0));
    let b = rect(&world, "b");
    assert_eq!((b.x(), b.y()), (5.0, 15.0), "a block after the table stacks below it");

    with_canvas_mut(&mut world, entity, |world, state| {
        let b = state.resolve(world, state.element_handle(world, "b").unwrap()).unwrap();
        assert!(state.write_class_slot(world, b, "cell", true));
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let b = rect(&world, "b");
    assert_eq!((b.x(), b.y()), (35.0, 5.0), "the new cell joins the anonymous row");
    assert_eq!(rect(&world, "host").height(), 20.0);
}

#[test]
fn collection_table_header_resolves_column_sorts_descendant_and_draws_indicator() {
    let html = concat!(
        r#"<!DOCTYPE html><html><head><style>"#,
        r#"html, body { margin: 0; padding: 0; }"#,
        r#"table { width: 240px; height: 120px; }"#,
        r#"thead { height: 20px; }"#,
        r#"</style><template name="row"><tr id="row" acacia-item-key="$key" style="height: 20px;">"#,
        r#"<td id="label" acacia-bind-text="$item.label"></td></tr></template></head><body>"#,
        r#"<table id="table" acacia-items="rows" acacia-item-template="row" acacia-overscan="1">"#,
        r#"<thead><tr><th id="hdr" acacia-field="label" acacia-sortable style="width: 120px;">"#,
        r#"<span id="hdr-text">Label</span></th></tr></thead></table></body></html>"#,
    );
    let (mut world, entity) = input_canvas(html, 300, 200);
    with_canvas_mut(&mut world, entity, |world, state| {
        let table_node = state
            .resolve(world, state.element_handle(world, "table").unwrap())
            .unwrap();
        let table_taffy = world
            .get::<crate::components::UILayoutState>(table_node)
            .unwrap()
            .taffy_node
            .unwrap();
        assert_eq!(state.layout_tree.table_box(table_taffy), None);

        let header_handle = state.element_handle(world, "hdr").unwrap();
        let header = state.resolve(world, header_handle).unwrap();
        let header_text = state
            .resolve(world, state.element_handle(world, "hdr-text").unwrap())
            .unwrap();
        assert_eq!(state.table_column(world, header), Some((0, 0)));
        assert_eq!(state.table_column(world, header_text), Some((0, 0)));
        assert!(
            state.derive_semantics(world).get(header_handle).unwrap().actions.invoke,
            "sortable collection table header exposes invoke action"
        );

        assert_eq!(state.sort_table_column(world, header_text), Some((header, true)));
        let rect = acacia_core::Rect::new(0.0, 0.0, 120.0, 20.0);
        let mut geo = crate::geometry_cache::NodeGeometry::default();
        let paint_state = crate::systems::controls::TextInputPaintState {
            shaped: None,
            display_shaped: None,
            text: "",
            focused: false,
            caret: 0,
            caret_shown: false,
            selection: 0..0,
            composition_range: None,
            clip: None,
        };
        let views = crate::ecs_dom::UIWorldViews::new(world);
        crate::systems::controls::append_control_parts(
            &mut geo,
            views.tree(state),
            header,
            &rect,
            &rect,
            paint_state,
            1.0,
        );
        assert_eq!(geo.control_rects.len(), 4);
        assert_eq!(geo.control_rects[0].position[1], 8.0);
        assert_eq!(geo.control_rects[3].position[1], 11.0);
    });
}

#[test]
fn collection_backed_table_leaves_table_styled_nodes_without_table_boxes() {
    let html = concat!(
        r#"<!DOCTYPE html><html><head><style>"#,
        r#"html, body { margin: 0; padding: 0; }"#,
        r#"table#table { display: table; border-spacing: 0; width: 240px; height: 120px; }"#,
        r#"</style><template name="row"><tr id="row" acacia-item-key="$key" style="height: 20px;">"#,
        r#"<td id="label" acacia-bind-text="$item.label"></td></tr></template></head><body>"#,
        r#"<table id="table" acacia-items="rows" acacia-item-template="row">"#,
        r#"<thead><tr><th id="hdr" acacia-field="label" style="width: 120px;">Label</th></tr></thead>"#,
        r#"</table></body></html>"#,
    );
    let (world, entity) = input_canvas(html, 300, 200);
    let docs = world.resource::<UIDocumentStore>();
    let state = docs.get(entity).unwrap();
    let table_node = state
        .resolve(&world, state.element_handle(&world, "table").unwrap())
        .unwrap();
    let table_taffy = world
        .get::<crate::components::UILayoutState>(table_node)
        .unwrap()
        .taffy_node
        .unwrap();
    assert_eq!(state.layout_tree.table_box(table_taffy), None);
}
