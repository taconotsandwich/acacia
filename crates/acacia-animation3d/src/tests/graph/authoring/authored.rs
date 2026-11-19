//! What an author starts from and is told: the template, the blanks and list
//! elements the schema declares, parameter ranges, and how a compiled graph
//! still names the authored nodes it came from.

use acacia_core::AssetId;
use acacia_graph::{
    GRAPH_REQUIRED_PROPERTY, GraphAssetValue, GraphDiagnostics, GraphDocument, GraphElementId,
    GraphListValue, GraphSchemaProvider, GraphValue, PropertyDescriptor, VariableId,
};

use crate::graph::authoring::{AnimationGraphDescriptorKeys as Keys, AnimationGraphSchema};
use crate::graph::descriptor::{compile_descriptor, decode_animation_graph_descriptor};
use crate::graph::node::GraphNode;

use super::builders::*;
use super::catalogue::{KindGraph, catalogue, kind};
use super::nodes_basic::{asset, play_clip};

fn found(graph: &GraphDocument) -> GraphDiagnostics {
    let mut out = GraphDiagnostics::new();
    AnimationGraphSchema::new().validate(graph, &mut out);
    out
}

fn codes(graph: &GraphDocument) -> Vec<String> {
    found(graph)
        .iter()
        .map(|diagnostic| diagnostic.code.to_string())
        .collect()
}

fn declared(kind_key: &str, property_key: &str) -> PropertyDescriptor {
    kind(kind_key)
        .properties
        .into_iter()
        .find(|property| property.reference.key.as_str() == property_key)
        .unwrap_or_else(|| panic!("{kind_key} declares {property_key}"))
}

#[test]
fn the_template_compiles_and_asks_only_for_a_skeleton() {
    let schema = AnimationGraphSchema::new().schema();
    let [template] = schema.templates.as_slice() else {
        panic!("one template: {:?}", schema.templates);
    };

    let graph = template.instantiate("Walk");

    compile(&graph).expect("a new graph must compile, or creating it fails");
    assert_eq!(codes(&graph), ["animation3d.missing_skeleton"]);
}

#[test]
fn naming_a_skeleton_clears_the_warning() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let play = play_clip(&mut builder, asset("clip"), None);
    builder.output(&play);
    assert!(codes(&builder.graph).is_empty());

    builder.graph.settings.clear();

    compile(&builder.graph).expect("a graph without a skeleton still compiles");
    assert_eq!(codes(&builder.graph), ["animation3d.missing_skeleton"]);
}

#[test]
fn undefaulted_fields_declare_the_blank_of_their_type() {
    let mut checked = 0;
    for kind in catalogue() {
        for property in kind.properties.iter() {
            let context = format!("{} {}", kind.reference.key, property.reference.key);
            let value_type = property.value_type.key.as_str();
            if property.default_value.is_some() {
                assert_eq!(property.blank, None, "{context}");
                continue;
            }
            let blank = property
                .blank
                .as_ref()
                .unwrap_or_else(|| panic!("{context} reads as absent in the inspector"));
            checked += 1;
            match (value_type, blank) {
                (
                    Keys::TYPE_CLIP
                    | Keys::TYPE_RETARGET_MAP
                    | Keys::TYPE_MIRROR_MAP
                    | Keys::TYPE_MOTION_DATABASE,
                    GraphValue::Asset(asset),
                ) => {
                    assert_eq!(asset.asset, AssetId::NIL, "{context}");
                    assert_eq!(
                        asset
                            .expected
                            .as_ref()
                            .map(|expected| expected.key.as_str()),
                        Some(value_type),
                        "{context}: the picker narrows by this"
                    );
                }
                (
                    Keys::TYPE_FLOAT_PARAMETER
                    | Keys::TYPE_INT_PARAMETER
                    | Keys::TYPE_VEC3_PARAMETER,
                    GraphValue::Variable(variable),
                ) => assert_eq!(*variable, VariableId::NIL, "{context}"),
                (Keys::TYPE_STRING, GraphValue::String(text)) => assert_eq!(text, "", "{context}"),
                (Keys::TYPE_BONE, GraphValue::U64(_)) => {}
                (Keys::TYPE_TWO_BONE_CHAIN | Keys::TYPE_STATE_LIST, GraphValue::List(list)) => {
                    assert!(list.values.is_empty(), "{context}")
                }
                (value_type, blank) => panic!("{context}: {blank:?} is no {value_type} blank"),
            }
        }
    }
    assert!(checked > 20, "the walk reached the catalogue: {checked}");
}

/// A channel plays states by name, so a state must have one. A new entry starts
/// blank, and the build says why it does not compile yet.
#[test]
fn a_state_without_a_name_is_reported_on_the_states_property() {
    let property = declared(Keys::NODE_PLAYBACK_CHANNEL, Keys::PROPERTY_STATES);
    let mut graph = KindGraph::complete(&kind(Keys::NODE_PLAYBACK_CHANNEL));
    let blank = property.element.clone().expect("declares an element");
    graph.set(
        &property,
        GraphValue::List(GraphListValue {
            element_type: reference(Keys::TYPE_STATE),
            values: vec![blank],
        }),
    );

    let failure = compile(&graph.builder.graph).expect_err("a state without a name");
    let message = &failure.diagnostics.as_slice()[0].message;
    assert!(
        message.contains("state name must not be empty"),
        "{message}"
    );
}

#[test]
fn a_blank_required_reference_reports_the_required_property_once() {
    for (kind_key, property_key) in [
        (Keys::NODE_PLAY_CLIP, Keys::PROPERTY_CLIP),
        (Keys::NODE_BLEND, Keys::PROPERTY_ALPHA_PARAM),
        (Keys::NODE_MIRROR, Keys::PROPERTY_MIRROR_MAP),
        (Keys::NODE_MOTION_MATCH, Keys::PROPERTY_DATABASE),
    ] {
        let property = declared(kind_key, property_key);
        let mut graph = KindGraph::complete(&kind(kind_key));
        graph.set(&property, property.blank.clone().expect("declares a blank"));

        let failure = compile(&graph.builder.graph).expect_err("blank required field");
        let diagnostic = &failure.diagnostics.as_slice()[0];
        assert_eq!(diagnostic.code, GRAPH_REQUIRED_PROPERTY, "{property_key}");
        assert_eq!(diagnostic.element, Some(GraphElementId::Node(graph.node)));
        assert_eq!(diagnostic.property.as_ref(), Some(&property.reference));
        // The editor's own required check reports it; the schema stays quiet.
        assert!(
            !codes(&graph.builder.graph)
                .iter()
                .any(|code| code == GRAPH_REQUIRED_PROPERTY),
            "{property_key}"
        );
    }
}

#[test]
fn a_blank_optional_reference_compiles_as_unset() {
    for (kind_key, property_key) in [
        (Keys::NODE_PLAY_CLIP, Keys::PROPERTY_RETARGET_MAP),
        (Keys::NODE_PLAY_CLIP, Keys::PROPERTY_SPEED_PARAM),
    ] {
        let property = declared(kind_key, property_key);
        let mut graph = KindGraph::complete(&kind(kind_key));
        graph.set(&property, property.blank.clone().expect("declares a blank"));

        compile(&graph.builder.graph).expect("an unset optional reference compiles");
    }
}

#[test]
fn every_declared_list_element_is_what_lowering_reads() {
    for (kind_key, property_key, filled) in [
        (
            Keys::NODE_BLEND_SPACE_1D,
            Keys::PROPERTY_ENTRIES,
            &["clip"][..],
        ),
        (
            Keys::NODE_BLEND_SPACE_2D,
            Keys::PROPERTY_ENTRIES,
            &["clip"][..],
        ),
        (Keys::NODE_FULL_BODY_IK, Keys::PROPERTY_EFFECTORS, &[][..]),
        (
            Keys::NODE_FULL_BODY_IK,
            Keys::PROPERTY_BONE_SETTINGS,
            &[][..],
        ),
        (Keys::NODE_IK_CHAIN, Keys::PROPERTY_BONE_CHAIN, &[][..]),
        (Keys::NODE_LOOK_AT, Keys::PROPERTY_BONE_CHAIN, &[][..]),
        (Keys::NODE_LAYER_BLEND, Keys::PROPERTY_MASK_WEIGHTS, &[][..]),
    ] {
        let property = declared(kind_key, property_key);
        let mut graph = KindGraph::complete(&kind(kind_key));
        let mut element = property
            .element
            .clone()
            .expect("the list declares its element");
        if let GraphValue::Map(map) = &mut element {
            for field in filled {
                map.values.insert(
                    (*field).to_string(),
                    GraphValue::Asset(GraphAssetValue {
                        asset: asset("element"),
                        expected: None,
                    }),
                );
            }
            // An author picks the variables an element reads.
            for value in map.values.values_mut() {
                if matches!(value, GraphValue::Variable(_)) {
                    *value = variable_value(graph.vec3);
                }
            }
        }
        let mut value = graph.sample(&property);
        let GraphValue::List(GraphListValue { values, .. }) = &mut value else {
            panic!("{property_key} is a list");
        };
        // Chains need more than one link to mean anything.
        let count = values.len().max(1);
        *values = vec![element; count];
        graph.set(&property, value);

        compile(&graph.builder.graph)
            .unwrap_or_else(|failure| panic!("{kind_key} {property_key}: {failure:?}"));
    }
}

#[test]
fn a_blend_entry_left_unset_points_at_its_list() {
    let property = declared(Keys::NODE_BLEND_SPACE_1D, Keys::PROPERTY_ENTRIES);
    let mut graph = KindGraph::complete(&kind(Keys::NODE_BLEND_SPACE_1D));
    let mut value = graph.sample(&property);
    let GraphValue::List(list) = &mut value else {
        panic!("entries are a list");
    };
    list.values = vec![property.element.clone().expect("element")];
    graph.set(&property, value);

    let failure = compile(&graph.builder.graph).expect_err("no clip chosen");
    let diagnostic = &failure.diagnostics.as_slice()[0];
    assert_eq!(diagnostic.element, Some(GraphElementId::Node(graph.node)));
    assert_eq!(diagnostic.property.as_ref(), Some(&property.reference));
}

#[test]
fn an_element_field_naming_no_variable_says_so() {
    let property = declared(Keys::NODE_FULL_BODY_IK, Keys::PROPERTY_EFFECTORS);
    let mut graph = KindGraph::complete(&kind(Keys::NODE_FULL_BODY_IK));
    let mut value = graph.sample(&property);
    let GraphValue::List(list) = &mut value else {
        panic!("effectors are a list");
    };
    list.values = vec![property.element.clone().expect("element")];
    graph.set(&property, value);

    let failure = compile(&graph.builder.graph).expect_err("no target chosen");
    let diagnostic = &failure.diagnostics.as_slice()[0];
    assert_eq!(diagnostic.code, "animation3d.parameter_missing");
    assert!(
        diagnostic.message.contains("names no variable"),
        "{}",
        diagnostic.message
    );
}

#[test]
fn a_montage_slot_needs_a_name() {
    let property = declared(Keys::NODE_MONTAGE_SLOT, Keys::PROPERTY_SLOT_NAME);
    let mut graph = KindGraph::complete(&kind(Keys::NODE_MONTAGE_SLOT));
    graph.set(&property, property.blank.clone().expect("declares a blank"));

    let failure = compile(&graph.builder.graph).expect_err("empty slot name");
    let diagnostic = &failure.diagnostics.as_slice()[0];
    assert_eq!(diagnostic.element, Some(GraphElementId::Node(graph.node)));
    assert_eq!(diagnostic.property.as_ref(), Some(&property.reference));
}

#[test]
fn an_inverted_parameter_range_is_rejected() {
    for (kind_key, property_key) in [
        (Keys::NODE_BLEND_SPACE_1D, Keys::PROPERTY_RANGE_X),
        (Keys::NODE_BLEND_SPACE_2D, Keys::PROPERTY_RANGE_Y),
    ] {
        let property = declared(kind_key, property_key);
        for bad in [GraphValue::Vec2([1.0, 1.0]), GraphValue::Vec2([2.0, 1.0])] {
            let mut graph = KindGraph::complete(&kind(kind_key));
            graph.set(&property, bad.clone());

            let failure = compile(&graph.builder.graph).expect_err("inverted range");
            let diagnostic = &failure.diagnostics.as_slice()[0];
            assert_eq!(diagnostic.code, "animation3d.property_invalid", "{bad:?}");
            assert_eq!(diagnostic.property.as_ref(), Some(&property.reference));
        }
    }
}

#[test]
fn a_sample_outside_its_range_warns_and_still_compiles() {
    let mut graph = KindGraph::complete(&kind(Keys::NODE_BLEND_SPACE_1D));
    assert!(codes(&graph.builder.graph).is_empty());

    let entries = declared(Keys::NODE_BLEND_SPACE_1D, Keys::PROPERTY_ENTRIES);
    let mut value = graph.sample(&entries);
    let GraphValue::List(list) = &mut value else {
        panic!("entries are a list");
    };
    let GraphValue::Map(entry) = &mut list.values[0] else {
        panic!("an entry is a map");
    };
    entry
        .values
        .insert("position".to_string(), GraphValue::F64(2.0));
    graph.set(&entries, value);

    compile(&graph.builder.graph).expect("a range does not change evaluation");
    let found = found(&graph.builder.graph);
    let diagnostic = found.iter().next().expect("one warning");
    assert_eq!(diagnostic.code, "animation3d.sample_out_of_range");
    assert_eq!(diagnostic.element, Some(GraphElementId::Node(graph.node)));
    assert!(
        diagnostic.message.contains("entry 0"),
        "{}",
        diagnostic.message
    );
}

#[test]
fn compiled_nodes_name_their_authored_source_through_the_artifact() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let play = play_clip(&mut builder, asset("clip"), None);
    builder.output(&play);

    let bytes = compile(&builder.graph).expect("compile").bytes;
    let decoded = decode_animation_graph_descriptor(&bytes).expect("decode");
    let runtime = compile_descriptor(&decoded).expect("compile for runtime");

    let source_of = |wanted: fn(&GraphNode) -> bool| {
        runtime
            .nodes
            .iter()
            .zip(&runtime.state_metadata)
            .find(|(node, _)| wanted(node))
            .expect("each node has debug info")
            .1
            .source_node
    };
    assert_eq!(
        source_of(|node| matches!(node, GraphNode::SampleClip { .. })),
        Some(play.id.uuid())
    );
    assert_eq!(
        source_of(|node| matches!(node, GraphNode::Output { .. })),
        None
    );
}

#[test]
fn parameter_field_types_name_the_variable_types_they_hold() {
    let schema = AnimationGraphSchema::new().schema();
    for (parameter, variable) in [
        (Keys::TYPE_FLOAT_PARAMETER, Keys::TYPE_FLOAT),
        (Keys::TYPE_INT_PARAMETER, Keys::TYPE_INT),
        (Keys::TYPE_VEC3_PARAMETER, Keys::TYPE_VEC3),
    ] {
        let declared = schema
            .types
            .iter()
            .find(|descriptor| descriptor.reference.key.as_str() == parameter)
            .expect("declared parameter type");
        assert_eq!(
            declared
                .variable_type
                .as_ref()
                .map(|variable_type| variable_type.key.as_str()),
            Some(variable)
        );
        assert!(
            schema
                .variable_types
                .iter()
                .any(|declared| declared.data_type.key.as_str() == variable),
            "{variable} can be created"
        );
    }
}
