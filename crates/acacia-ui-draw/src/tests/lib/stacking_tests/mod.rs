use acacia_ui_paint::{UIColorMatrix, UIEffect};

use super::*;

#[test]
fn z_index_controls_paint_and_hit_test_order() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#high { position: absolute; left: 0; top: 0; width: 80px; height: 80px; background-color: red; z-index: 10; }
#low { position: absolute; left: 0; top: 0; width: 80px; height: 80px; background-color: blue; z-index: 0; }
</style></head><body><div id="high"></div><div id="low"></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    ui_paint_system(&mut world);

    let high = node_index(&world, entity, "#high");
    assert_eq!(
        hit_test_canvas_at(&world, &canvas(&world, entity), [10.0, 10.0]),
        Some(high),
        "the highest z-index sibling should receive the hit"
    );

    let rects = &world.resource::<UIDrawList>().rect_instances;
    let top = rects.last().expect("overlapping elements should paint rects");
    assert!(
        top.color[0] > 0.9 && top.color[2] < 0.1,
        "the highest z-index sibling should paint last"
    );
}

#[test]
fn appendix_e_seven_step_paint_and_hit_test_order() {
    // Stacking root #sc has background (Step 1), negative z-index (Step 2),
    // in-flow block (Step 3), float (Step 4), inline-block (Step 5),
    // positioned z-index: auto (Step 6), positive z-index (Step 7),
    // and outline (on top).
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#sc {
  position: relative; width: 200px; height: 200px; z-index: 0;
  background-color: rgb(10, 10, 10); outline: 2px solid rgb(200, 200, 200);
}
#neg { position: absolute; left: 10px; top: 10px; width: 80px; height: 80px; z-index: -1;
       background-color: rgb(255, 0, 0); }
#block { width: 80px; height: 20px; background-color: rgb(0, 255, 0); }
#flt { float: left; width: 60px; height: 20px; background-color: rgb(0, 0, 255); }
#inl { display: inline-block; width: 40px; height: 20px; background-color: rgb(255, 255, 0); }
#pos0 { position: absolute; left: 20px; top: 20px; width: 60px; height: 60px; z-index: auto;
        background-color: rgb(0, 255, 255); }
#pos1 { position: absolute; left: 30px; top: 30px; width: 50px; height: 50px; z-index: 5;
        background-color: rgb(255, 0, 255); }
</style></head><body>
<div id="sc">
  <div id="pos1"></div>
  <div id="pos0"></div>
  <div id="block"></div>
  <div id="flt"></div>
  <div id="inl"></div>
  <div id="neg"></div>
</div>
</body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    ui_paint_system(&mut world);

    let colors: Vec<[u8; 3]> = world
        .resource::<UIDrawList>()
        .rect_instances
        .iter()
        .map(|r| {
            [
                (r.color[0] * 255.0).round() as u8,
                (r.color[1] * 255.0).round() as u8,
                (r.color[2] * 255.0).round() as u8,
            ]
        })
        .collect();
    assert_eq!(
        colors,
        vec![
            [10, 10, 10],    // Step 1: stacking root bg
            [255, 0, 0],     // Step 2: negative z-index
            [0, 255, 0],     // Step 3: in-flow block
            [0, 0, 255],     // Step 4: float
            [255, 255, 0],   // Step 5: inline-block
            [0, 255, 255],   // Step 6: positioned auto/0
            [255, 0, 255],   // Step 7: positive z-index
            [200, 200, 200], // Step 10: outline above borders & content
        ]
    );

    let state = canvas(&world, entity);
    let sc = node_index(&world, entity, "#sc");
    let block = node_index(&world, entity, "#block");
    let neg = node_index(&world, entity, "#neg");
    let pos0 = node_index(&world, entity, "#pos0");
    let pos1 = node_index(&world, entity, "#pos1");
    // (35, 35) overlaps #pos1 (z:5), #pos0 (auto), #neg (-1), #sc: #pos1 wins.
    assert_eq!(hit_test_canvas_at(&world, &state, [35.0, 35.0]), Some(pos1));
    // (22, 22) overlaps #pos0 (auto), #neg (-1), #sc (outside #pos1): #pos0 wins.
    assert_eq!(hit_test_canvas_at(&world, &state, [22.0, 22.0]), Some(pos0));
    // (12, 12) overlaps #block (Step 3) and #neg (Step 2): in-flow block wins over negative z-index.
    assert_eq!(hit_test_canvas_at(&world, &state, [12.0, 12.0]), Some(block));
    // (85, 15) is outside #block (w:80) and #pos0/#pos1, inside #neg (Step 2) and #sc (Step 1): #neg wins.
    assert_eq!(hit_test_canvas_at(&world, &state, [85.0, 15.0]), Some(neg));
    // Outside children, inside #sc.
    assert_eq!(hit_test_canvas_at(&world, &state, [150.0, 150.0]), Some(sc));
}

#[test]
fn static_ignores_z_index_while_flex_and_grid_items_honor_it() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#static_parent { position: relative; width: 120px; height: 40px; }
#s_first { position: static; width: 60px; height: 20px; z-index: 50; background-color: rgb(255, 0, 0); }
#s_second { position: static; margin-top: -20px; width: 60px; height: 20px; z-index: 1;
            background-color: rgb(0, 255, 0); }
#flex_row { display: flex; width: 120px; height: 40px; }
#f_first { width: 60px; height: 40px; z-index: 10; background-color: rgb(0, 0, 255); }
#f_second { margin-left: -40px; width: 60px; height: 40px; z-index: 1; background-color: rgb(255, 255, 0); }
#grid_box { display: grid; grid-template-columns: 60px; width: 120px; height: 40px; }
#g_first { grid-column: 1; grid-row: 1; width: 60px; height: 40px; z-index: 8;
           background-color: rgb(255, 0, 255); }
#g_second { grid-column: 1; grid-row: 1; width: 60px; height: 40px; z-index: 2;
            background-color: rgb(0, 255, 255); }
</style></head><body>
<div id="static_parent"><div id="s_first"></div><div id="s_second"></div></div>
<div id="flex_row"><div id="f_first"></div><div id="f_second"></div></div>
<div id="grid_box"><div id="g_first"></div><div id="g_second"></div></div>
</body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    ui_paint_system(&mut world);

    let state = canvas(&world, entity);
    let s_first = node_index(&world, entity, "#s_first");
    let s_second = node_index(&world, entity, "#s_second");
    let f_first = node_index(&world, entity, "#f_first");
    let g_first = node_index(&world, entity, "#g_first");
    let r1 = state.layout_rect(&world, s_first).expect("s1");
    let r2 = state.layout_rect(&world, s_second).expect("s2");
    assert_eq!(
        r2.y(),
        r1.y(),
        "negative margin overlaps s_first and s_second: r1={r1:?} r2={r2:?}"
    );
    // Static non-flex/grid ignores z-index: source-order later #s_second stays on top of #s_first.
    assert_eq!(hit_test_canvas_at(&world, &state, [10.0, 10.0]), Some(s_second));
    // Flex and grid items honor z-index without explicit position != static.
    assert_eq!(hit_test_canvas_at(&world, &state, [30.0, 50.0]), Some(f_first));
    assert_eq!(hit_test_canvas_at(&world, &state, [30.0, 90.0]), Some(g_first));
}

#[test]
fn positioned_descendant_pierces_non_stacking_parent_and_isolates_under_stacking_parent() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#plain_parent { position: relative; left: 0; top: 0; width: 80px; height: 80px; }
#piercer { position: absolute; left: 0; top: 0; width: 80px; height: 80px; z-index: 20;
           background-color: rgb(255, 0, 0); }
#mid { position: absolute; left: 0; top: 0; width: 80px; height: 80px; z-index: 10;
       background-color: rgb(0, 255, 0); }
#trapped_parent { position: relative; left: 100px; top: 0; width: 80px; height: 80px; isolation: isolate; }
#trapped { position: absolute; left: 0; top: 0; width: 80px; height: 80px; z-index: 99;
           background-color: rgb(0, 0, 255); }
#cover { position: absolute; left: 100px; top: 0; width: 80px; height: 80px; z-index: 1;
         background-color: rgb(255, 255, 0); }
</style></head><body>
<div id="plain_parent"><div id="piercer"></div></div>
<div id="mid"></div>
<div id="trapped_parent"><div id="trapped"></div></div>
<div id="cover"></div>
</body></html>"#;
    let (mut world, entity) = input_canvas(doc, 220, 120);
    ui_paint_system(&mut world);

    let state = canvas(&world, entity);
    let piercer = node_index(&world, entity, "#piercer");
    let cover = node_index(&world, entity, "#cover");
    // #plain_parent does NOT establish a stacking context (z-index: auto), so #piercer competes at root -> beats #mid.
    assert_eq!(hit_test_canvas_at(&world, &state, [20.0, 20.0]), Some(piercer));
    // #trapped_parent has `isolation: isolate`, trapping #trapped (z:99) beneath sibling #cover (z:1).
    assert_eq!(hit_test_canvas_at(&world, &state, [120.0, 20.0]), Some(cover));
}

#[test]
fn group_opacity_isolates_parent_and_children_into_one_layer_and_leaves_leaf_unisolated() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#group { position: absolute; left: 0; top: 0; width: 80px; height: 80px; opacity: 0.5;
         background-color: rgb(255, 0, 0); }
#child { position: absolute; left: 20px; top: 20px; width: 40px; height: 40px;
         background-color: rgb(0, 255, 0); }
#leaf { position: absolute; left: 100px; top: 0; width: 40px; height: 40px; opacity: 0.5;
        background-color: rgb(0, 0, 255); }
</style></head><body>
<div id="group"><div id="child"></div></div>
<div id="leaf"></div>
</body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 200, 100);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    assert_eq!(
        list.layers.len(),
        2,
        "root + single group-opacity layer for #group only"
    );
    let (_, chain) = list.layers.chains().next().expect("one layer chain");
    assert_eq!(chain, [UIEffect::ColorMatrix(UIColorMatrix::opacity(0.5))]);
    // Inside #group's isolated surface, both rects paint opaque (alpha = 1.0) so overlapping
    // #child replaces #group cleanly before compositing the whole group at 0.5 alpha.
    assert_eq!(list.rect_instances[0].color[3], 1.0);
    assert_eq!(list.rect_instances[1].color[3], 1.0);
    // Single-primitive leaf keeps pre-multiplied alpha directly without an offscreen surface.
    assert_eq!(list.rect_instances[2].color[3], 0.5);
}

#[test]
fn backdrop_root_isolates_when_descendant_reads_backdrop() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#isolator { position: absolute; left: 0; top: 0; width: 80px; height: 80px; isolation: isolate; }
#reader { position: absolute; left: 10px; top: 10px; width: 40px; height: 40px;
          backdrop-filter: blur(4px); }
</style></head><body>
<div id="isolator"><div id="reader"></div></div>
</body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 100, 100);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    // Expect root + isolator backdrop-root layer + #reader's backdrop layer.
    assert!(
        list.layers.len() >= 3,
        "isolator creates a backdrop-root layer: {}",
        list.layers.len()
    );
}

/// A translucent box whose shadow and border overlap is faded as one group,
/// through a layer of its own: fading each on its own would let the shadow
/// show through the border where they overlap. A box with no background
/// counts its shadow among what overlaps.
#[test]
fn a_translucent_box_with_a_shadow_and_a_border_fades_as_one_group() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#box { width: 40px; height: 40px; opacity: 0.5;
  border: 2px solid #ff0000; box-shadow: 4px 4px 0 #000000; }
</style></head><body><div id="box"></div></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 120, 120);
    ui_paint_system(&mut world);

    let list = world.resource::<UIDrawList>();
    assert!(
        list.layers
            .chains()
            .any(|(_, chain)| chain.contains(&UIEffect::ColorMatrix(UIColorMatrix::opacity(0.5)))),
        "the box is faded through a group layer"
    );
}

/// A field draws its value itself, with no child to isolate. Struck through,
/// that value is two primitives, the glyphs and the rule drawn over them, so
/// a translucent field fades the two as one group; plain, it is one primitive
/// and fades on its own with no layer.
#[test]
fn a_translucent_struck_through_field_fades_as_one_group() {
    let doc = |decoration: &str| {
        format!(
            r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }}
#f {{ opacity: 0.5; width: 100px; height: 30px; padding: 0; border: none;
  background-color: transparent; color: #ff0000; font-size: 24px; text-decoration: {decoration}; }}
</style></head><body><input id="f" type="text" value="Ag"></input></body></html>"#
        )
    };
    let (mut world, _entity) = input_canvas(&doc("line-through"), 120, 120);
    ui_paint_system(&mut world);
    assert!(
        world
            .resource::<UIDrawList>()
            .layers
            .chains()
            .any(|(_, chain)| chain.contains(&UIEffect::ColorMatrix(UIColorMatrix::opacity(0.5)))),
        "the glyphs and their rule are faded through a group layer"
    );

    let (mut world, _entity) = input_canvas(&doc("none"), 120, 120);
    ui_paint_system(&mut world);
    assert!(
        world.resource::<UIDrawList>().layers.is_empty(),
        "plain text pays for no surface"
    );
}
