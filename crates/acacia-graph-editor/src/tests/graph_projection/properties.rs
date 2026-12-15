use acacia_core::AssetId;
use acacia_graph::{GraphAssetValue, GraphListValue, descriptor};

use super::*;

#[test]
fn empty_create_filter_passes_the_full_list_through_in_source_order() {
    let pairs = [("Add", "Math"), ("Multiply", "Math"), ("Sample Texture 2D", "Texture")];
    let candidates = create_candidates(&pairs);
    // A truly empty filter and a whitespace-only filter both mean "no filter".
    for filter in ["", "   "] {
        assert_eq!(
            rank_graph_create_options(&candidates, filter),
            vec![0, 1, 2],
            "filter {filter:?} must pass the source list through unchanged"
        );
    }
}

#[test]
fn create_rank_prefix_beats_substring_beats_category() {
    // "Map" is a prefix of "Map Range"'s label, a non-prefix substring of
    // "Remap"'s label, and only a category hit for "Add" (its "Mapping"
    // category); each candidate lands in a strictly better tier than the next,
    // so tier order overrides source order.
    let pairs = [
        ("Remap", "Math"),      // label substring
        ("Add", "Mapping"),     // category-only
        ("Map Range", "Range"), // label prefix
    ];
    let candidates = create_candidates(&pairs);
    // Prefix (index 2) first, then the label substring (index 0), then the
    // category-only hit (index 1).
    assert_eq!(rank_graph_create_options(&candidates, "Map"), vec![2, 0, 1]);
}

#[test]
fn create_rank_is_case_insensitive() {
    let pairs = [("Sample Texture 2D", "Texture"), ("Add", "Math")];
    let candidates = create_candidates(&pairs);
    // Mixed-case query matches the mixed-case label + category regardless of case.
    assert_eq!(rank_graph_create_options(&candidates, "sAmPlE"), vec![0]);
    assert_eq!(rank_graph_create_options(&candidates, "TEXTURE"), vec![0]);
}

#[test]
fn create_rank_preserves_source_order_within_a_tier() {
    // Three labels all starting with "co" stay in their authored order (the
    // partition is stable), and the two category-only hits keep source order too.
    let pairs = [
        ("Constant Float", "Constants"),
        ("Cosine", "Math"),
        ("Color", "Constants"),
        ("Add", "Combine"),  // category-only ("co" in "Combine")
        ("Split", "Cology"), // category-only, later in source order
    ];
    let candidates = create_candidates(&pairs);
    // Prefix tier keeps 0,1,2 in source order; category tier keeps 3 then 4.
    assert_eq!(rank_graph_create_options(&candidates, "co"), vec![0, 1, 2, 3, 4]);
}

#[test]
fn create_rank_drops_non_matches() {
    let pairs = [("Add", "Math"), ("Multiply", "Math")];
    let candidates = create_candidates(&pairs);
    assert!(rank_graph_create_options(&candidates, "texture").is_empty());
}

#[test]
fn node_property_rows_step_below_the_port_stack_in_stable_order() {
    let mut graph = rich_graph();
    {
        let node = &mut graph.nodes[0];
        node.properties.clear();
        node.properties
            .insert(DescriptorKey::new("a.one").unwrap(), GraphValue::F64(4.5));
        node.properties
            .insert(DescriptorKey::new("a.two").unwrap(), GraphValue::Bool(true));
        node.properties.insert(
            DescriptorKey::new("a.three").unwrap(),
            GraphValue::String("hi".to_string()),
        );
    }
    let node = &graph.nodes[0];
    let layout = node_layout(node, [0.0, 0.0], None);
    let rows = node_property_rows(node, layout, None, &[]);

    // One row per property, in ascending descriptor-key order (BTreeMap order):
    // "a.one" < "a.three" < "a.two".
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows.iter().map(|row| row.property.as_str()).collect::<Vec<_>>(),
        ["a.one", "a.three", "a.two"],
    );
    for row in &rows {
        assert_eq!(row.owner, node.id.value());
    }

    // The first row clears the port stack: it sits at exactly the panel top
    // node_layout reserves. Consecutive rows step by one PROPERTY_ROW_HEIGHT.
    let top = property_panel_top(node);
    assert_eq!(rows[0].y, layout.y + top);
    for pair in rows.windows(2) {
        assert_eq!(pair[1].y - pair[0].y, PROPERTY_ROW_HEIGHT);
    }
    // x/width inset the node rect by 8px on each edge.
    assert_eq!(rows[0].x, layout.x + 8.0);
    assert_eq!(rows[0].width, layout.width - 16.0);
}

#[test]
fn property_row_control_kind_matches_each_graph_value_kind() {
    let node = NodeId::new().value();
    let key = DescriptorKey::new("k.prop").unwrap();
    // The slider predicate is `(0.0..=1.0).contains`: a unit-range F64
    // (including the 0.0/1.0 bounds) is a slider; any other F64 is plain text.
    // Every non-F64 scalar is also text.
    let cases: &[(GraphValue, &str)] = &[
        (GraphValue::Bool(true), "bool"),
        (GraphValue::F64(0.5), "slider"),
        (GraphValue::F64(0.0), "slider"),
        (GraphValue::F64(1.0), "slider"),
        (GraphValue::F64(4.5), "text"),
        (GraphValue::F64(-0.25), "text"),
        (GraphValue::I64(7), "text"),
        (GraphValue::U64(9), "text"),
        (GraphValue::String("hi".to_string()), "text"),
        (GraphValue::Enum(DescriptorKey::new("k.mode.linear").unwrap()), "enum"),
        (GraphValue::Vec2([1.0, 2.0]), "vector"),
        (GraphValue::Vec3([1.0, 2.0, 3.0]), "vector"),
        (GraphValue::Vec4([1.0, 2.0, 3.0, 4.0]), "vector"),
        (GraphValue::Rect([1.0, 2.0, 3.0, 4.0]), "vector"),
        (GraphValue::Color([0.1, 0.2, 0.3, 0.4]), "color"),
    ];
    for (value, expected) in cases {
        let row = classify_property_row(node, &key, value, 0.0, 0.0, 100.0);
        assert_eq!(&row.control_kind, expected, "kind for {value:?}");
    }
}

#[test]
fn asset_property_row_carries_its_id_and_the_kind_it_offers() {
    let node = NodeId::new().value();
    let key = DescriptorKey::new("k.prop").unwrap();
    let asset = AssetId::new();
    let value = GraphValue::Asset(GraphAssetValue {
        asset,
        expected: Some(descriptor("k.kind").unwrap()),
    });
    let row = classify_property_row(node, &key, &value, 0.0, 0.0, 100.0);
    assert_eq!(row.control_kind, "asset");
    assert_eq!(row.value, asset.to_string());
    assert_eq!(row.asset_kind, "k.kind");
    assert_eq!(row.list_index, -1);

    // A nil reference reads as unset, so a picker opens on its None entry.
    let value = GraphValue::Asset(GraphAssetValue {
        asset: AssetId::NIL,
        expected: None,
    });
    let row = classify_property_row(node, &key, &value, 0.0, 0.0, 100.0);
    assert_eq!(row.control_kind, "asset");
    assert_eq!(row.value, "");
    assert_eq!(row.asset_kind, "");
}

#[test]
fn a_list_property_flattens_into_a_header_and_one_row_per_element() {
    let list_key = DescriptorKey::new("k.a.list").unwrap();
    let after = DescriptorKey::new("k.b.after").unwrap();
    let asset = AssetId::new();
    let mut node = GraphNode {
        id: NodeId::new(),
        kind: descriptor("k.node").unwrap(),
        kind_version: acacia_graph::BUILTIN_NODE_KIND_VERSION,
        position: [0.0, 0.0],
        authored_size: None,
        parent: None,
        order: None,
        properties: Default::default(),
        ports: Vec::new(),
        extensions: Default::default(),
    };
    let flat_height = node_layout(&node, [0.0, 0.0], None).height;
    node.properties.insert(
        list_key.clone(),
        GraphValue::List(GraphListValue {
            element_type: descriptor("k.type").unwrap(),
            values: vec![
                GraphValue::Asset(GraphAssetValue { asset, expected: None }),
                GraphValue::Vec2([1.0, 2.0]),
                GraphValue::Enum(DescriptorKey::new("k.mode.linear").unwrap()),
            ],
        }),
    );
    node.properties.insert(after, GraphValue::Bool(true));

    let layout = node_layout(&node, [0.0, 0.0], None);
    let rows = node_property_rows(&node, layout, None, &[]);
    let shape: Vec<_> = rows
        .iter()
        .map(|row| (row.control_kind, row.list_index, row.label.as_str()))
        .collect();
    assert_eq!(
        shape,
        [
            ("list", -1, descriptor_label(&list_key)),
            ("asset", 0, "Element 0"),
            ("vector", 1, "Element 1"),
            // An enum element has no popup of its own, so it reads as text.
            ("text", 2, "Element 2"),
            ("bool", -1, descriptor_label(&DescriptorKey::new("k.b.after").unwrap())),
        ]
    );
    assert_eq!(rows[0].value, "3");
    assert_eq!(rows[1].value, asset.to_string());
    assert_eq!(rows[3].value, "k.mode.linear");
    for pair in rows.windows(2) {
        assert_eq!(pair[1].y - pair[0].y, PROPERTY_ROW_HEIGHT);
    }
    assert!(layout.height >= flat_height + 5.0 * PROPERTY_ROW_HEIGHT);

    // An element row names its list and index, and no other row reads as one.
    assert_eq!(list_element(&rows[2].property), Some(("k.a.list", 1, Vec::new())));
    assert_eq!(list_element(&rows[0].property), None);
    assert_eq!(list_element(&rows[4].property), None);
}

#[test]
fn scalar_property_rows_carry_the_expected_value_text() {
    let node = NodeId::new().value();
    let key = DescriptorKey::new("k.prop").unwrap();
    // Slider and text rows carry the whole-value text `graph_value_text` renders;
    // an enum row carries the current option's short label; a bool row leaves the
    // text empty and rides `checked`.
    let slider = classify_property_row(node, &key, &GraphValue::F64(0.5), 0.0, 0.0, 100.0);
    assert_eq!(slider.value, "0.5");
    let text = classify_property_row(node, &key, &GraphValue::I64(7), 0.0, 0.0, 100.0);
    assert_eq!(text.value, "7");
    let enum_value = GraphValue::Enum(DescriptorKey::new("k.mode.linear").unwrap());
    let enum_row = classify_property_row(node, &key, &enum_value, 0.0, 0.0, 100.0);
    assert_eq!(enum_row.value, "linear");
    let toggle = classify_property_row(node, &key, &GraphValue::Bool(true), 0.0, 0.0, 100.0);
    assert!(toggle.checked);
    assert_eq!(toggle.value, "");
    // A non-color, non-multi row leaves the swatch fully transparent.
    assert_eq!(text.swatch, [0, 0, 0, 0]);
    assert!(!text.is_color);
}

#[test]
fn color_property_row_carries_swatch_and_four_channels() {
    let node = NodeId::new().value();
    let key = DescriptorKey::new("k.tint").unwrap();
    let value = GraphValue::Color([1.0, 0.0, 0.5, 1.0]);
    let row = classify_property_row(node, &key, &value, 0.0, 0.0, 100.0);
    assert_eq!(row.control_kind, "color");
    assert!(row.is_color);
    assert_eq!(row.component_count, 4);
    // Non-transparent swatch, quantized by `swatch_rgba`: r=255, g=0,
    // b=128 (0.5 rounds up), a=255.
    assert_eq!(row.swatch, [255, 0, 128, 255]);
    assert_ne!(row.swatch[3], 0);
    // The four channel texts match component_values exactly.
    let channels = component_values(&value).unwrap();
    assert_eq!(row.value_x, channels[0].to_string());
    assert_eq!(row.value_y, channels[1].to_string());
    assert_eq!(row.value_z, channels[2].to_string());
    assert_eq!(row.value_w, channels[3].to_string());
}

#[test]
fn vector_property_row_channels_round_trip_through_the_component_setter() {
    let node = NodeId::new().value();
    let key = DescriptorKey::new("k.offset").unwrap();
    let components = [1.5f64, -2.0, 3.25];
    let value = GraphValue::Vec3(components);
    let row = classify_property_row(node, &key, &value, 0.0, 0.0, 100.0);
    assert_eq!(row.control_kind, "vector");
    assert_eq!(row.component_count, 3);
    assert!(!row.is_color);
    // A Vec3 fills three channel texts and leaves the fourth empty.
    assert_eq!(row.value_w, "");
    // Each channel text parses back to its exact component via the same
    // `text.trim().parse::<f64>()` the by-text component setter
    // (`parse_graph_value_component_text`) uses, so an untouched field commits
    // an unchanged value.
    for (text, expected) in [&row.value_x, &row.value_y, &row.value_z].into_iter().zip(components) {
        assert_eq!(text.trim().parse::<f64>().unwrap(), expected);
    }
    let vec2 = classify_property_row(node, &key, &GraphValue::Vec2([1.5, -2.5]), 0.0, 0.0, 100.0);
    assert_eq!(vec2.control_kind, "vector");
    assert_eq!(vec2.component_count, 2);
    assert_eq!((vec2.value_x.as_str(), vec2.value_y.as_str()), ("1.5", "-2.5"));
    assert_eq!((vec2.value_z.as_str(), vec2.value_w.as_str()), ("", ""));
}

#[test]
fn list_property_formats_nested_list_elements_as_text_or_value_count() {
    let node = NodeId::new().value();
    let key = DescriptorKey::new("k.nested").unwrap();
    let text_list = GraphValue::List(acacia_graph::GraphListValue {
        element_type: acacia_graph::descriptor("k.text").unwrap(),
        values: vec![GraphValue::String("a".into()), GraphValue::String("b".into())],
    });
    let num_list = GraphValue::List(acacia_graph::GraphListValue {
        element_type: acacia_graph::descriptor("k.num").unwrap(),
        values: vec![GraphValue::I64(1), GraphValue::I64(2)],
    });
    let nested = GraphValue::List(acacia_graph::GraphListValue {
        element_type: acacia_graph::descriptor("k.list").unwrap(),
        values: vec![text_list, num_list],
    });
    let mut temp = rich_graph().nodes.into_iter().next().unwrap();
    temp.properties.clear();
    temp.properties.insert(key, nested);
    let layout = node_layout(&temp, [0.0, 0.0], None);
    let rows = node_property_rows(&temp, layout, None, &[]);
    let _ = node;
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1].value, "a, b");
    assert_eq!(rows[2].value, "2 values");
}

#[test]
fn projection_property_rows_span_every_node_in_ascending_node_order() {
    let mut graph = rich_graph();
    assert!(graph.nodes.len() >= 2, "fixture needs multiple nodes");
    for node in &mut graph.nodes {
        node.properties.clear();
        node.properties
            .insert(DescriptorKey::new("k.value").unwrap(), GraphValue::F64(0.5));
    }
    let projection = GraphProjector::default().project(&graph, &HashSet::new()).unwrap();
    // One row per node property, ordered ascending by node id (nodes are
    // id-sorted before projection) then property index -- the same ordering the
    // other row vectors carry.
    assert_eq!(projection.properties.len(), graph.nodes.len());
    let mut expected_ids = graph
        .nodes
        .iter()
        .map(|node| (node.id, node.id.value()))
        .collect::<Vec<_>>();
    expected_ids.sort();
    let expected_ids = expected_ids.into_iter().map(|(_, uuid)| uuid).collect::<Vec<_>>();
    assert_eq!(
        projection.properties.iter().map(|row| row.owner).collect::<Vec<_>>(),
        expected_ids,
    );
}

#[test]
fn node_projection_slices_partition_the_port_and_property_vectors() {
    let mut graph = rich_graph();
    assert!(graph.nodes.len() >= 2, "fixture needs multiple nodes");
    // Seed exactly one property on every node so the property slices are exercised
    // deterministically (the raw fixture nodes carry an uneven property count); the
    // ports come from the fixture as-is.
    for node in &mut graph.nodes {
        node.properties.clear();
        node.properties
            .insert(DescriptorKey::new("k.value").unwrap(), GraphValue::F64(0.5));
    }
    let projection = GraphProjector::default().project(&graph, &HashSet::new()).unwrap();

    // The per-node port/property slices tile each flat vector exactly -- the
    // contract the Slint node subtree relies on to render exactly its own rows by
    // index range (graph-port-rows[port-start + i]).
    let mut port_cursor = 0usize;
    let mut prop_cursor = 0usize;
    for node in &projection.nodes {
        // Contiguous and in node order: each slice starts where the previous ended
        // (the first at 0).
        assert_eq!(node.port_start, port_cursor, "port slices must be contiguous");
        assert_eq!(node.prop_start, prop_cursor, "property slices must be contiguous");
        // Every row inside a node's slice carries that node's id.
        for port in &projection.ports[node.port_start..node.port_start + node.port_count] {
            assert_eq!(port.node, node.id, "a port in a node's slice must carry its id");
        }
        for prop in &projection.properties[node.prop_start..node.prop_start + node.prop_count] {
            assert_eq!(
                prop.owner,
                node.id.value(),
                "a property in a node's slice must carry its id"
            );
        }
        port_cursor += node.port_count;
        prop_cursor += node.prop_count;
    }
    // The slices cover each flat vector with nothing left over: the last slice's
    // end is exactly the vector length, and the counts sum to the totals.
    assert_eq!(port_cursor, projection.ports.len(), "port slices must cover the vector");
    assert_eq!(
        prop_cursor,
        projection.properties.len(),
        "property slices must cover the vector"
    );
    assert_eq!(
        projection.properties.len(),
        projection.nodes.len(),
        "one seeded property per node"
    );
    assert!(!projection.ports.is_empty(), "fixture must exercise ports");
}
