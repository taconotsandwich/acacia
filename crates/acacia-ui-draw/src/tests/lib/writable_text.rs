use super::*;
fn write(world: &mut World, entity: Entity, value: &str) {
    with_canvas_mut(world, entity, |world, state| {
        let target = state.element_handle(world, "label").unwrap();
        acacia_ui_mount::set_presentation_text(world, state, target, value).unwrap();
    });
    placeholder_frame(world);
}

fn quads(world: &World) -> Vec<[f32; 4]> {
    world
        .resource::<UIDrawList>()
        .text_instances
        .iter()
        .map(|glyph| [glyph.position[0], glyph.position[1], glyph.size[0], glyph.size[1]])
        .collect()
}

#[test]
fn writable_text_slots_paint_like_authored_runs_without_changing_topology() {
    for (tag, style, wrapper) in [
        ("div", "display:flex; font-size:20px;", false),
        (
            "button",
            "display:flex; width:240px; height:64px; padding:8px; justify-content:center; align-items:center;",
            false,
        ),
        ("div", "display:block; width:90px; text-align:center;", false),
        (
            "div",
            "display:grid; width:180px; grid-template-columns:120px 60px; text-align:right;",
            false,
        ),
        ("span", "padding:2px; color:#ff0000;", true),
    ] {
        let document = |text: &str| {
            let content = format!("<{tag} id=\"label\" style=\"{style}\">{text}</{tag}>");
            let content = if wrapper {
                format!("<div>Before {content} after</div>")
            } else {
                content
            };
            format!(
                "<style>html,body {{width:100%;height:100%;margin:0}} \
                 body {{display:flex;flex-direction:column;align-items:center}}</style>{content}"
            )
        };
        let (mut dynamic, entity) = input_canvas(&document(""), 640, 480);
        let snapshot_topology = |world: &World| {
            let state = canvas(world, entity);
            let views = UIWorldViews::new(world);
            let tree = views.tree(&state);
            tree.pre_order()
                .map(|node| {
                    (
                        node,
                        tree.children(node).to_vec(),
                        tree.text_component(node).map(|text| text.authored.clone()),
                    )
                })
                .collect::<Vec<_>>()
        };
        let topology = snapshot_topology(&dynamic);
        for text in ["Ready", "A longer line of text", "", "Again"] {
            write(&mut dynamic, entity, text);
            let (mut authored, _) = input_canvas(&document(text), 640, 480);
            placeholder_frame(&mut authored);
            let actual = quads(&dynamic);
            let expected = quads(&authored);
            assert_eq!(actual.len(), expected.len(), "{tag} {style} {text:?}");
            for (a, b) in actual.iter().zip(expected.iter()) {
                for (a, b) in a.iter().zip(b) {
                    assert!(
                        (a - b).abs() < 1.1,
                        "{tag} {style} {text:?}: {actual:?} != {expected:?}"
                    );
                }
            }
            assert_eq!(snapshot_topology(&dynamic), topology);
        }
    }
}

#[test]
fn a_first_write_into_an_empty_element_leaves_the_rest_of_the_document_alone() {
    let (mut world, entity) = input_canvas(
        "<style>html,body{width:100%;height:100%;margin:0} body{display:flex;flex-direction:column}</style>\
         <div style=\"display:flex\"><span id=\"label\"></span><span>Mesh</span></div><div>Untouched</div>",
        640,
        480,
    );
    placeholder_frame(&mut world);
    let label = node_index(&world, entity, "#label");
    let shapes = {
        let state = canvas(&world, entity);
        let views = UIWorldViews::new(&world);
        let tree = views.tree(&state);
        tree.pre_order()
            .filter(|&node| tree.shaped_text(node).is_some())
            .count()
    };
    assert!(shapes > 0);
    with_canvas_mut(&mut world, entity, |world, state| {
        let target = state.element_handle(world, "label").unwrap();
        acacia_ui_mount::set_presentation_text(world, state, target, "Camera").unwrap();

        // The label's formatting context is added where it stands. Every shape is
        // kept, the label is the one node left to restyle, and only it and the
        // boxes it sits in are left to lay out again.
        assert!(state.inline_layout.contexts.contains_key(&label));
        let views = UIWorldViews::new(world);
        let tree = views.tree(state);
        assert_eq!(
            tree.pre_order()
                .filter(|&node| tree.shaped_text(node).is_some())
                .count(),
            shapes
        );
        let waiting = |flag| {
            let mut nodes: Vec<_> = tree
                .pre_order()
                .filter(|&node| tree.dirty(node).contains(flag))
                .collect();
            nodes.sort_unstable();
            nodes
        };
        let mut boxes = vec![label];
        while let Some(parent) = tree.parent(boxes[boxes.len() - 1]) {
            boxes.push(parent);
        }
        boxes.sort_unstable();
        assert_eq!(waiting(DirtyFlags::STYLE_DIRTY), [label]);
        assert_eq!(waiting(DirtyFlags::LAYOUT_DIRTY), boxes);
    });

    // What it lays out to is what a scaffold rebuilt around it lays out to.
    placeholder_frame(&mut world);
    let placed = quads(&world);
    assert!(!placed.is_empty());
    with_canvas_mut(&mut world, entity, |world, state| {
        state.rebuild_layout_scaffold(world);
    });
    placeholder_frame(&mut world);
    assert_eq!(quads(&world), placed);
}

#[test]
fn writable_text_slots_survive_font_and_dpi_invalidation() {
    let (mut world, entity) = input_canvas_scaled("<div id=\"label\" style=\"font-size:20px\"></div>", 400, 200, 1.0);
    write(&mut world, entity, "Ready");
    assert!(!quads(&world).is_empty());
    let label = node_index(&world, entity, "#label");
    let before = quads(&world);
    move_window_to_scale(&mut world, 800, 400, 2.0);
    rasterize_and_paint(&mut world);
    assert_eq!(before.len(), quads(&world).len());
    for glyph in shaped_glyphs(&world, entity, label) {
        assert!(atlas_region(&world, &glyph, 2.0).is_some());
    }
    let mut server = AssetServer::new();
    server.register_loader(acacia_text::FontLoader);
    let id = acacia_core::AssetId::new();
    let handle = server.load_from_bytes::<acacia_text::Font>(
        id,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../acacia-text/fonts/JetBrainsMono-Regular.ttf"
        )),
    );
    let mut pending = UIFontAssets::new();
    pending.catalog_scanned = true;
    pending.handles.insert(id, handle);
    world.insert_resource(server);
    world.insert_resource(pending);
    ui_font_asset_sync_system(&mut world);
    let fonts = world.remove_resource::<FontSystem>().unwrap();
    placeholder_frame(&mut world);
    assert!(
        UIWorldViews::new(&world)
            .tree(&canvas(&world, entity))
            .dirty(label)
            .contains(DirtyFlags::LAYOUT_DIRTY)
    );
    world.insert_resource(fonts);
    placeholder_frame(&mut world);
    assert!(!quads(&world).is_empty());
    write(&mut world, entity, "");
    assert!(quads(&world).is_empty());
}
