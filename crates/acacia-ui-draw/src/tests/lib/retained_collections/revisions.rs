use super::*;
fn unrelated_work(expected: fn(u32) -> Work) -> Vec<Work> {
    unrelated_work_with(MARKUP, expected)
}

fn unrelated_work_with(markup: &str, expected: fn(u32) -> Work) -> Vec<Work> {
    let (mut world, entity) = fixture_with(markup, 600);
    let panels = [
        node_index(&world, entity, "#hierarchy"),
        node_index(&world, entity, "#inspector"),
    ];
    let mut unrelated = Vec::new();
    let state = canvas(&world, entity);
    let mut stack = panels.to_vec();
    while let Some(node) = stack.pop() {
        unrelated.push(expected(node));
        stack.extend_from_slice(state.view().children(node));
    }
    drop(state);
    replace_oldest(&mut world, entity, 0, 600);
    settle(&mut world);
    take().into_iter().filter(|event| unrelated.contains(event)).collect()
}

#[test]
fn warmed_chart_builds_no_unrelated_inline_keys() {
    assert_eq!(unrelated_work(Work::InlineKey), vec![]);
}

#[test]
fn warmed_chart_reads_no_unrelated_placements() {
    assert_eq!(unrelated_work(Work::Placement), vec![]);
}

#[test]
fn warmed_chart_probes_no_unrelated_structural_selectors() {
    assert_eq!(unrelated_work(Work::StructuralProbe), vec![]);
}

#[test]
fn warmed_chart_keeps_independent_relation_readers_idle() {
    let markup = MARKUP.replace(
        ".bar:hover",
        "#hierarchy:empty, #inspector > span:first-child { color:green; } .bar:hover",
    );
    assert_eq!(unrelated_work_with(&markup, Work::StructuralProbe), vec![]);
}

fn reconciled(work: &[Work]) -> Vec<Work> {
    work.iter()
        .copied()
        .filter(|work| matches!(work, Work::Structure(_)))
        .collect()
}

#[test]
fn a_freed_copys_paragraph_keeps_later_restyles_out_of_every_other_paragraph() {
    let markup = MARKUP.replace(
        r#"acacia-item-key="$key"></div>"#,
        r#"acacia-item-key="$key">row</div>"#,
    );
    let (mut world, entity) = fixture_with(&markup, 2);
    acacia_ui_mount::apply_presentation_collection_diff(
        state_mut(&mut world, entity),
        collection(),
        &[UICollectionChange::Remove { key: key(0) }],
    )
    .unwrap();
    settle(&mut world);
    take();
    let chart = node_index(&world, entity, "#chart");
    state_mut(&mut world, entity)
        .live_node_mut(chart)
        .unwrap()
        .write_class("restyled", true);
    settle(&mut world);
    let work = take();
    assert!(work.contains(&Work::Style(chart)));
    assert_eq!(reconciled(&work), vec![]);
    assert!(!work.iter().any(|work| matches!(work, Work::InlineKey(_))));
}

#[test]
fn a_restyle_that_ends_a_paragraph_reconciles_only_that_paragraph() {
    let markup = MARKUP.replace(".bar:hover", "#hierarchy.flex { display:flex; } .bar:hover");
    let (mut world, entity) = fixture_with(&markup, 0);
    let hierarchy = node_index(&world, entity, "#hierarchy");
    let inspector = node_index(&world, entity, "#inspector");
    assert!(canvas(&world, entity).inline_layout.contexts.contains_key(&hierarchy));
    state_mut(&mut world, entity)
        .live_node_mut(hierarchy)
        .unwrap()
        .write_class("flex", true);
    settle(&mut world);
    let work = take();
    assert!(!canvas(&world, entity).inline_layout.contexts.contains_key(&hierarchy));
    assert_eq!(reconciled(&work), vec![Work::Structure(hierarchy)]);
    assert!(!work.contains(&Work::InlineKey(inspector)));
}

#[test]
fn a_new_copy_starts_no_paragraph_before_its_style_says_it_is_a_block() {
    let markup = MARKUP
        .replace(
            r#"acacia-item-key="$key"></div>"#,
            r#"acacia-item-key="$key"><span>row</span></div>"#,
        )
        .replace(".bar { flex-shrink", ".bar { display:flex; flex-shrink");
    let (mut world, entity) = fixture_with(&markup, 0);
    let chart = node_index(&world, entity, "#chart");
    acacia_ui_mount::replace_presentation_collection(state_mut(&mut world, entity), collection(), vec![record(1)])
        .unwrap();
    settle(&mut world);
    assert_eq!(reconciled(&take()), vec![Work::Structure(chart)]);
}

#[test]
fn structural_queries_observe_each_write_before_physical_topology_settlement() {
    let (mut world, entity) = fixture_with(dependencies::OUTSIDE, 0);
    let inspector = node_index(&world, entity, "#inspector");
    for populated in [true, false, true] {
        acacia_ui_mount::replace_presentation_collection(
            state_mut(&mut world, entity),
            collection(),
            if populated { vec![record(1)] } else { vec![] },
        )
        .unwrap();
        let state = state_mut(&mut world, entity);
        acacia_ui_mount::systems::style::settle_pending_styles(state);
        let color = state.style(inspector).color;
        assert_eq!(
            [color.r, color.g, color.b],
            if populated { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] }
        );
    }
    assert!(!take().iter().any(|work| matches!(work, Work::Structure(_))));
    settle(&mut world);
    assert_eq!(
        take().iter().filter(|work| matches!(work, Work::Structure(_))).count(),
        1
    );
    let color = canvas(&world, entity).style(inspector).color;
    assert_eq!([color.r, color.g, color.b], [0.0, 0.0, 1.0]);
}

#[test]
fn structural_selection_readers_follow_the_selected_tabs_key() {
    let markup = INLINE
        .replace(
            "</style>",
            r#"
        #selection-reader { color:red; }
        #selected-tab[aria-selected="true"] ~ #selection-reader { color:blue; }</style>
    "#,
        )
        .replace(
            "</body>",
            r#"
        <acacia-tabs id="tabs" value="one">
            <acacia-tab id="selected-tab" value="one">One</acacia-tab>
            <acacia-tab value="two">Two</acacia-tab>
        <acacia-tab-panel id="panel" value="one"></acacia-tab-panel>
        <acacia-tab-panel id="selection-reader" value="two">Reader</acacia-tab-panel></acacia-tabs></body>
    "#,
        );
    let (mut world, entity) = fixture_with(&markup, 0);
    let tabs = node_index(&world, entity, "#tabs");
    let reader = node_index(&world, entity, "#selection-reader");
    let color = canvas(&world, entity).style(reader).color;
    assert_eq!([color.r, color.g, color.b], [0.0, 0.0, 1.0]);
    state_mut(&mut world, entity)
        .live_node_mut(tabs)
        .unwrap()
        .set_value("value", "two");
    settle(&mut world);
    let color = canvas(&world, entity).style(reader).color;
    assert_eq!([color.r, color.g, color.b], [1.0, 0.0, 0.0]);
    assert!(take().contains(&Work::StructuralProbe(reader)));
}

#[test]
fn chart_update_leaves_unrelated_virtual_placements_idle() {
    let markup = MARKUP.replace(
        "<div id=\"hierarchy\"><span>Hierarchy</span></div>",
        "<acacia-list-view id=\"hierarchy\" acacia-items=\"rows\" acacia-item-template=\"bar\" \
         acacia-overscan=\"1\"></acacia-list-view>",
    );
    let (mut world, entity) = fixture_with(&markup, 600);
    acacia_ui_mount::replace_presentation_collection(
        state_mut(&mut world, entity),
        UICollectionId::from_name("rows"),
        (0..1000).map(record).collect(),
    )
    .unwrap();
    settle(&mut world);
    let hierarchy = node_index(&world, entity, "#hierarchy");
    let mut unrelated = vec![hierarchy];
    let mut cursor = 0;
    while cursor < unrelated.len() {
        unrelated.extend_from_slice(canvas(&world, entity).view().children(unrelated[cursor]));
        cursor += 1;
    }
    let boxes = |world: &World| {
        let state = canvas(world, entity);
        unrelated
            .iter()
            .map(|&node| {
                let rect = state.layout_rect(node).unwrap();
                [rect.x, rect.y, rect.width, rect.height].map(f32::to_bits)
            })
            .collect::<Vec<_>>()
    };
    let before = boxes(&world);
    take();
    replace_oldest(&mut world, entity, 0, 600);
    settle(&mut world);
    assert_eq!(boxes(&world), before);
    let reads: Vec<_> = take()
        .into_iter()
        .filter(|event| matches!(event, Work::Placement(node) if unrelated.contains(node)))
        .collect();
    assert_eq!(reads, vec![]);
}

const INLINE: &str = r#"<!DOCTYPE html><html><head><style>
html,body { margin:0; width:100%; height:100%; }
#line { width:100%; font-size:16px; line-height:20px; }
#edge.wide { padding-left:20px; border-right-width:3px; }
#box { display: inline-block; width:20px; height:20px; } #box.wide { width:80px; height:40px; }
</style><template name="bar"><div id="bar" acacia-item-key="$key" style="height: 20px"></div></template>
</head><body><div id="line">before <span id="edge">middle words</span><div id="box"></div> after</div>
<div id="chart" acacia-items="frames" acacia-item-template="bar"></div></body></html>"#;

#[test]
fn inline_readers_reach_text_edges_and_embedded_box_sizes() {
    let (mut world, entity) = fixture_with(INLINE, 0);
    let line = node_index(&world, entity, "#line");
    let edge = node_index(&world, entity, "#edge");
    let embedded = node_index(&world, entity, "#box");
    for (node, class) in [(edge, "wide"), (embedded, "wide")] {
        state_mut(&mut world, entity)
            .live_node_mut(node)
            .unwrap()
            .write_class(class, true);
        settle(&mut world);
        assert!(take().contains(&Work::InlineKey(line)));
    }
    state_mut(&mut world, entity)
        .live_node_mut(edge)
        .unwrap()
        .write_text("changed words that wrap to another line")
        .unwrap();
    settle(&mut world);
    assert!(take().contains(&Work::InlineKey(line)));
    assert_eq!(canvas(&world, entity).layout_rect(embedded).unwrap().width, 80.0);
    assert_eq!(canvas(&world, entity).layout_rect(embedded).unwrap().height, 40.0);
}

#[test]
fn viewport_and_font_arrival_reach_inline_readers() {
    let (mut world, entity) = fixture_with(INLINE, 0);
    let line = node_index(&world, entity, "#line");
    world.resource_mut::<WindowState>().width = 220;
    ui_frame_context_system(&mut world);
    settle(&mut world);
    assert!(take().contains(&Work::InlineKey(line)));
    let mut server = AssetServer::new();
    server.register_loader(acacia_ui_text::FontLoader);
    let id = acacia_core::AssetId::new();
    let handle = server.load_from_bytes::<acacia_ui_text::Font>(
        id,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../acacia-ui-text/fonts/JetBrainsMono-Regular.ttf"
        )),
    );
    let mut fonts = UIFontAssets::new();
    fonts.catalog_scanned = true;
    fonts.handles.insert(id, handle);
    world.insert_resource(server);
    world.insert_resource(fonts);
    ui_font_asset_sync_system(&mut world);
    settle(&mut world);
    assert!(take().contains(&Work::InlineKey(line)));
}

#[test]
fn ancestor_placement_and_scroll_reach_retained_descendants() {
    let markup = INLINE
        .replace(
            "#line { width:100%;",
            "#line { position:absolute; left:0; top:0; height:25px; overflow:scroll; width:140px;",
        )
        .replace("#box {", "#line.moved { left:30px; padding-top:12px; } #box {");
    let (mut world, entity) = fixture_with(&markup, 0);
    let line = node_index(&world, entity, "#line");
    let edge = node_index(&world, entity, "#edge");
    let old = canvas(&world, entity).layout_rect(edge).unwrap();
    state_mut(&mut world, entity)
        .live_node_mut(line)
        .unwrap()
        .write_class("moved", true);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let moved = canvas(&world, entity).layout_rect(edge).unwrap();
    assert_eq!(moved.x, old.x + 30.0);
    assert_eq!(moved.y, old.y + 12.0);
    assert!(take().contains(&Work::Placement(edge)));
    acacia_ui_mount::systems::scroll::scroll_to(state_mut(&mut world, entity), line, [0.0, 5.0]).unwrap();
    state_mut(&mut world, entity)
        .live_node_mut(line)
        .unwrap()
        .mark_dirty(DirtyFlags::LAYOUT_DIRTY);
    ui_layout_system(&mut world);
    assert_eq!(canvas(&world, entity).layout_rect(edge).unwrap().y, moved.y - 5.0);
    assert!(take().contains(&Work::Placement(edge)));
}

#[test]
fn structural_specificity_and_generated_content_follow_sibling_changes() {
    let markup = dependencies::OUTSIDE.replace(
        "#reader { background-color:var(--tone); }",
        r#"
        #inspector, #chart:not(:empty) + #inspector { background-color:red; }
        #inspector { background-color:green; }
        #inspector::before { display:block; content:"empty"; height:10px; }
        #chart:not(:empty) + #inspector::before { display:block; content:"populated"; height:25px; }
        "#,
    );
    let (mut world, entity) = fixture_with(&markup, 0);
    let inspector = node_index(&world, entity, "#inspector");
    let before = canvas(&world, entity).layout_rect(inspector).unwrap();
    acacia_ui_mount::replace_presentation_collection(state_mut(&mut world, entity), collection(), vec![record(1)])
        .unwrap();
    settle(&mut world);
    let state = canvas(&world, entity);
    let color = state.style(inspector).background_color;
    assert_eq!([color.r, color.g, color.b], [1.0, 0.0, 0.0]);
    assert!(state.layout_rect(inspector).unwrap().height > before.height);
    assert!(take().contains(&Work::StructuralProbe(inspector)));
}
