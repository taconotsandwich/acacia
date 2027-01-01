use super::{UIDocumentStore, input_canvas, ui_layout_system, ui_style_resolution_system};

fn laid_out(markup: &str) -> (acacia_ecs::World, acacia_core::Entity) {
    let (mut world, entity) = input_canvas(markup, 400, 300);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    (world, entity)
}

/// Each document sets the boxes it names in a canvas, so a test reads them by id.
macro_rules! rects {
    ($world:ident, $entity:ident, $rect:ident) => {
        let store = $world.resource::<UIDocumentStore>();
        let state = store.get($entity).unwrap();
        let $rect = |id: &str| {
            let handle = state.element_handle(&$world, id).unwrap();
            state
                .layout_rect(&$world, state.resolve(&$world, handle).unwrap())
                .unwrap()
        };
    };
}

#[test]
fn a_line_with_a_zero_line_height_is_a_line_box_of_zero_height() {
    let (world, entity) = laid_out(
        r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; }
        #zero { line-height: 0; font-size: 16px; }
        #shut { line-height: 0; font-size: 0; }
    </style></head><body>
        <div id="zero">one two</div>
        <div id="shut">one two</div>
    </body></html>"#,
    );
    rects!(world, entity, rect);
    assert_eq!(rect("zero").height(), 0.0);
    assert_eq!(rect("shut").height(), 0.0);
    assert_eq!(rect("shut").y(), 0.0);
}

#[test]
fn flex_container_in_a_zero_line_height_inline_block_keeps_its_items_boxes() {
    let (world, entity) = laid_out(
        r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; }
        div { display: inline-block; line-height: 0; }
        .f { width: 40px; display: flex; flex-wrap: wrap; outline: 2px solid; }
        .child { width: 20px; height: 20px; }
    </style></head><body>
        <div id="wrap" style="width: 30px">
            <div id="f" class="f">
                <div id="a" class="child"></div><div id="b" class="child"></div>
            </div>
        </div>
    </body></html>"#,
    );
    rects!(world, entity, rect);
    let (wrap, f, a, b) = (rect("wrap"), rect("f"), rect("a"), rect("b"));
    assert_eq!((f.width(), f.height()), (40.0, 20.0));
    assert_eq!((a.x() - f.x(), a.y() - f.y()), (0.0, 0.0));
    assert_eq!((b.x() - f.x(), b.y() - f.y()), (20.0, 0.0));
    assert_eq!(wrap.width(), 30.0);
    assert_eq!(
        wrap.height(),
        20.0,
        "the white space around the flex container makes no line box, and the container is 20px tall"
    );
}

#[test]
fn grid_items_with_a_zero_font_size_hold_an_inline_block_on_a_line_of_its_own_height() {
    let (world, entity) = laid_out(
        r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; }
        .grid { display: grid; font-size: 0; width: 100px; grid-template-columns: 50px 50px;
                align-items: start; }
        .item1 { padding-top: 25px; }
        .item2 { padding-bottom: 25px; }
        .item1::before, .item2::before { content: ''; display: inline-block; width: 25px; height: 25px;
                vertical-align: bottom; }
        .item2::before { vertical-align: top; }
    </style></head><body>
        <div class="grid"><div id="i1" class="item1"></div><div id="i2" class="item2"></div></div>
    </body></html>"#,
    );
    rects!(world, entity, rect);
    let (i1, i2) = (rect("i1"), rect("i2"));
    assert_eq!((i1.x(), i1.y(), i1.width(), i1.height()), (0.0, 0.0, 50.0, 50.0));
    assert_eq!((i2.x(), i2.y(), i2.width(), i2.height()), (50.0, 0.0, 50.0, 50.0));
}

#[test]
fn table_cell_with_a_zero_font_size_holds_inline_blocks_apart_by_a_space_of_no_width() {
    let (world, entity) = laid_out(
        r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; }
        .container { float: left; clear: left; }
        .table { border: 10px solid; padding: 10px; border-spacing: 0; }
        td { padding: 0; font-size: 0; }
        .wrap { display: inline-block; width: 100px; height: 10px; }
    </style></head><body>
        <div id="c" class="container"><table id="t" class="table"><tr><td id="td">
            <span id="a" class="wrap"></span> <span id="b" class="wrap"></span>
        </td></tr></table></div>
    </body></html>"#,
    );
    rects!(world, entity, rect);
    let (td, a, b) = (rect("td"), rect("a"), rect("b"));
    assert_eq!(
        td.width(),
        200.0,
        "the space between the inline blocks is as wide as a 0px font"
    );
    assert_eq!(td.height(), 10.0);
    assert_eq!(b.x() - a.x(), 100.0);
    assert_eq!(rect("t").width(), 240.0);
    assert_eq!(rect("c").width(), 240.0);
}

#[test]
fn wrapping_flex_with_min_width_intrinsic_keywords_overrides_smaller_width() {
    let (world, entity) = laid_out(
        r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; }
        div { display: inline-block; line-height: 0; }
        .flex { width: 10px; display: flex; flex-wrap: wrap; }
        .min-c { min-width: min-content; }
        .max-c { min-width: max-content; }
        .fit-c { min-width: fit-content; }
        .child { width: 20px; height: 20px; }
    </style></head><body>
        <div id="min" class="flex min-c"><div class="child"></div><div class="child"></div></div>
        <div id="max" class="flex max-c"><div class="child"></div><div class="child"></div></div>
        <div id="fit_wide" class="flex fit-c"><div class="child"></div><div class="child"></div></div>
        <div style="width: 30px">
            <div id="fit_30" class="flex fit-c"><div class="child"></div><div class="child"></div></div>
        </div>
        <div style="width: 10px">
            <div id="fit_10" class="flex fit-c"><div class="child"></div><div class="child"></div></div>
        </div>
    </body></html>"#,
    );
    rects!(world, entity, rect);
    assert_eq!(rect("min").width(), 20.0);
    assert_eq!(rect("max").width(), 40.0);
    assert_eq!(rect("fit_wide").width(), 40.0);
    assert_eq!(rect("fit_30").width(), 30.0);
    assert_eq!(rect("fit_10").width(), 20.0);
}

#[test]
fn grid_minmax_auto_zero_row_includes_baseline_alignment_shim() {
    let (world, entity) = laid_out(
        r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; }
        .grid { display: grid; position: relative; font-size: 0; height: 0; width: 0;
                grid-template-columns: 50px 50px; grid-template-rows: minmax(auto, 0px);
                align-items: baseline; }
        .item1 { padding-top: 25px; }
        .item2 { padding-bottom: 25px; }
        .item1::before, .item2::before { content: ''; display: inline-block; width: 25px; height: 25px;
                vertical-align: bottom; }
        .item2::before { vertical-align: top; }
        .area { position: absolute; left: 0; right: 0; top: 0; bottom: 0;
                grid-column: 1 / 3; grid-row: 1 / 2; }
    </style></head><body>
        <div class="grid">
            <div id="i1" class="item1"></div>
            <div id="i2" class="item2"></div>
            <div id="area" class="area"></div>
        </div>
    </body></html>"#,
    );
    rects!(world, entity, rect);
    let (i1, i2, area) = (rect("i1"), rect("i2"), rect("area"));
    assert_eq!((i1.x(), i1.y()), (0.0, 0.0));
    assert_eq!((i2.x(), i2.y()), (50.0, 50.0));
    assert_eq!((area.width(), area.height()), (100.0, 75.0));
}

#[test]
fn shrink_to_fit_table_applies_max_width_in_border_box_sizing() {
    let (world, entity) = laid_out(
        r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; }
        .container { float: left; clear: left; }
        .table { border: 10px solid; padding: 10px; border-spacing: 0; }
        td, .cell { padding: 0; font-size: 0; }
        .cell { display: table-cell; }
        .wrap { display: inline-block; width: 100px; height: 10px; }
    </style></head><body>
        <div id="c1" class="container"><table id="t1" class="table" style="max-width: 200px"><tr><td>
            <span class="wrap"></span> <span class="wrap"></span>
        </td></tr></table></div>
        <div id="c2" class="container">
            <div id="t2" class="table" style="display: table; box-sizing: content-box; max-width: 160px">
                <div class="cell"><span class="wrap"></span> <span class="wrap"></span></div>
            </div>
        </div>
    </body></html>"#,
    );
    rects!(world, entity, rect);
    assert_eq!(rect("t1").width(), 200.0);
    assert_eq!(rect("c1").width(), 200.0);
    assert_eq!(rect("t2").width(), 200.0);
    assert_eq!(rect("c2").width(), 200.0);
}
