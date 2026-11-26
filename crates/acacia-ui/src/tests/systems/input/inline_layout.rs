#[test]
fn mixed_inline_content_contributes_to_scroll_bounds() {
    let html = r#"
        <style>
            html, body { display: flex; width: 100%; height: 100%; margin: 0; }
            #viewport {
                position: absolute;
                left: 10px;
                top: 10px;
                width: 100px;
                height: 30px;
                overflow: scroll;
                font-size: 18px;
                line-height: 22px;
            }
        </style>
        <div id="viewport">before <span>middle words wrap across several lines</span> after</div>
    "#;
    let (mut world, entity) = input_canvas(html, 240, 180);
    let viewport = node_index(&world, entity, "#viewport");

    drive_window_wheel(&mut world, [20.0, 20.0], &[], [0.0, -20.0]);
    ui_input_system(&mut world);

    let state = canvas(&world, entity);
    assert!(state.nodes[viewport as usize].scroll_offset[1] > 0.0);
}
