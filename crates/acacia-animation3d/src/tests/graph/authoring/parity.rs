//! The schema and lowering must agree on every node kind: what the schema
//! declares is what lowering reads, required means lowering cannot do without
//! it, and each default is the value lowering assumes when it is absent.

use acacia_graph::{
    GRAPH_REQUIRED_PROPERTY, GraphDiagnostic, GraphElementId, GraphPort, GraphValue,
    NodeKindDescriptor, OpaqueTable, PortCapacity, PortDescriptor, PortDirection, PortId,
    PropertyDescriptor,
};

use crate::graph::authoring::AnimationGraphDescriptorKeys as Keys;

use super::builders::*;
use super::catalogue::*;

const LOWERED_KINDS: [&str; 19] = [
    Keys::NODE_PLAY_CLIP,
    Keys::NODE_REST_POSE,
    Keys::NODE_BLEND,
    Keys::NODE_BLEND_SPACE_1D,
    Keys::NODE_BLEND_SPACE_2D,
    Keys::NODE_ADDITIVE_BLEND,
    Keys::NODE_LAYER_BLEND,
    Keys::NODE_PLAYBACK_CHANNEL,
    Keys::NODE_SELECT,
    Keys::NODE_MIRROR,
    Keys::NODE_INERTIALIZE,
    Keys::NODE_IK_TWO_BONE,
    Keys::NODE_IK_CHAIN,
    Keys::NODE_LOOK_AT,
    Keys::NODE_FOOT_PLACEMENT,
    Keys::NODE_FULL_BODY_IK,
    Keys::NODE_MOTION_MATCH,
    Keys::NODE_MONTAGE_SLOT,
    Keys::NODE_OUTPUT,
];

#[test]
fn catalogue_declares_exactly_the_lowered_kinds() {
    let mut catalogued = catalogue()
        .iter()
        .map(|kind| kind.reference.key.as_str().to_string())
        .collect::<Vec<_>>();
    catalogued.sort();
    let mut lowered = LOWERED_KINDS.map(str::to_string).to_vec();
    lowered.sort();
    assert_eq!(catalogued, lowered);
}

#[test]
fn every_kind_compiles_with_every_declared_property() {
    for kind in catalogue() {
        let graph = KindGraph::complete(&kind);
        if let Err(failure) = compile(&graph.builder.graph) {
            panic!(
                "{} with every property set: {:?}",
                kind.reference.key,
                failure.diagnostics.as_slice()
            );
        }
    }
}

#[test]
fn instantiated_kinds_compile_once_exactly_their_required_properties_are_set() {
    for kind in catalogue() {
        let mut graph = KindGraph::new(&kind);
        let mut reported = Vec::new();
        while let Err(failure) = compile(&graph.builder.graph) {
            let property = failure
                .diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.element == Some(GraphElementId::Node(graph.node)))
                .find_map(|diagnostic| declared(&kind, diagnostic))
                .unwrap_or_else(|| {
                    panic!(
                        "{} failed without naming a declared property: {:?}",
                        kind.reference.key,
                        failure.diagnostics.as_slice()
                    )
                });
            assert!(
                property.required,
                "{} demands optional property {}",
                kind.reference.key, property.reference.key
            );
            assert!(
                !reported.contains(&property.reference.key),
                "{} reported {} after it was set",
                kind.reference.key,
                property.reference.key
            );
            reported.push(property.reference.key.clone());
            graph.set(property, graph.sample(property));
        }
        let required = kind
            .properties
            .iter()
            .filter(|property| property.required)
            .map(|property| property.reference.key.clone())
            .collect::<Vec<_>>();
        reported.sort();
        let mut expected = required;
        expected.sort();
        assert_eq!(reported, expected, "{}", kind.reference.key);
    }
}

#[test]
fn values_of_the_wrong_type_name_their_property() {
    for kind in catalogue() {
        for property in &kind.properties {
            let mut graph = KindGraph::complete(&kind);
            graph.set(property, wrong(property));
            assert_property_invalid(&kind, &graph, property);
        }
    }
}

#[test]
fn missing_required_properties_name_their_property() {
    for kind in catalogue() {
        for property in kind.properties.iter().filter(|property| property.required) {
            let mut graph = KindGraph::complete(&kind);
            graph.remove(property);
            assert_property_error(&kind, &graph, property, GRAPH_REQUIRED_PROPERTY);
        }
    }
}

#[test]
fn absent_properties_lower_as_their_declared_defaults() {
    for kind in catalogue() {
        for property in &kind.properties {
            let Some(default) = &property.default_value else {
                continue;
            };
            let mut graph = KindGraph::complete(&kind);
            graph.set(property, default.clone());
            let with_default = compile(&graph.builder.graph)
                .expect("compile with the declared default")
                .bytes;
            graph.remove(property);
            let absent = compile(&graph.builder.graph)
                .expect("compile without the property")
                .bytes;
            assert_eq!(
                with_default, absent,
                "{} {}",
                kind.reference.key, property.reference.key
            );
        }
    }
}

#[test]
fn only_optional_references_go_without_a_default() {
    for kind in catalogue() {
        for property in &kind.properties {
            let context = format!("{} {}", kind.reference.key, property.reference.key);
            if property.required {
                assert!(property.default_value.is_none(), "{context}");
            } else if property.default_value.is_none() {
                assert!(
                    matches!(
                        property.value_type.key.as_str(),
                        Keys::TYPE_RETARGET_MAP
                            | Keys::TYPE_FLOAT_PARAMETER
                            | Keys::TYPE_VEC3_PARAMETER
                    ),
                    "{context} is optional but has no default"
                );
            }
        }
    }
}

#[test]
fn defaults_hold_values_of_their_declared_type() {
    for kind in catalogue() {
        for property in &kind.properties {
            let Some(default) = &property.default_value else {
                continue;
            };
            let context = format!("{} {}", kind.reference.key, property.reference.key);
            match (property.value_type.key.as_str(), default) {
                (Keys::TYPE_FLOAT, GraphValue::F64(_))
                | (Keys::TYPE_INT, GraphValue::I64(_))
                | (Keys::TYPE_BOOL, GraphValue::Bool(_))
                | (Keys::TYPE_STRING, GraphValue::String(_))
                | (Keys::TYPE_RANGE, GraphValue::Vec2(_)) => {}
                (list_type, GraphValue::List(list)) => {
                    assert!(list.values.is_empty(), "{context}");
                    assert_eq!(
                        Some(list.element_type.key.as_str()),
                        element_type(list_type),
                        "{context}"
                    );
                }
                (value_type, default) => {
                    panic!("{context}: default {default:?} is not a {value_type}")
                }
            }
        }
    }
}

#[test]
fn undeclared_properties_are_rejected() {
    let undeclared = key("acacia.animation3d.property.undeclared");
    for kind in catalogue() {
        let mut graph = KindGraph::complete(&kind);
        graph
            .builder
            .node_mut(graph.node)
            .properties
            .insert(undeclared.clone(), GraphValue::Bool(true));
        let diagnostic = first_error(&graph);
        assert_eq!(diagnostic.code, "animation3d.property_unknown");
        assert_eq!(diagnostic.element, Some(GraphElementId::Node(graph.node)));
        assert_eq!(
            diagnostic.property.map(|property| property.key),
            Some(undeclared.clone())
        );
    }
}

#[test]
fn every_declared_port_must_be_present() {
    for kind in catalogue() {
        for declared in &kind.ports {
            let mut graph = KindGraph::complete(&kind);
            let removed = port(&mut graph, declared).id;
            graph
                .builder
                .node_mut(graph.node)
                .ports
                .retain(|candidate| candidate.id != removed);
            graph
                .builder
                .graph
                .edges
                .retain(|edge| edge.from.port != Some(removed) && edge.to.port != Some(removed));
            let diagnostic = first_error(&graph);
            assert_eq!(
                diagnostic.code, "animation3d.port_missing",
                "{} {}",
                kind.reference.key, declared.reference.key
            );
            assert_eq!(diagnostic.element, Some(GraphElementId::Node(graph.node)));
        }
    }
}

#[test]
fn ports_must_keep_their_declared_capacity_and_type() {
    for kind in catalogue() {
        for declared in &kind.ports {
            let mut graph = KindGraph::complete(&kind);
            let changed = port(&mut graph, declared);
            changed.capacity = match changed.capacity {
                PortCapacity::Single => PortCapacity::Multi,
                _ => PortCapacity::Single,
            };
            assert_port_error(
                &graph,
                port_id(&graph, declared),
                "animation3d.port_mismatch",
            );

            let mut graph = KindGraph::complete(&kind);
            port(&mut graph, declared).data_type = reference(Keys::TYPE_FLOAT);
            assert_port_error(
                &graph,
                port_id(&graph, declared),
                "animation3d.port_mismatch",
            );
        }
    }
}

#[test]
fn undeclared_and_repeated_ports_are_rejected() {
    let blend = kind(Keys::NODE_BLEND);
    let mut graph = KindGraph::complete(&blend);
    let extra = PortId::new();
    graph.builder.node_mut(graph.node).ports.push(GraphPort {
        id: extra,
        definition: reference("acacia.animation3d.port.blend.c"),
        direction: PortDirection::Input,
        data_type: reference(Keys::TYPE_POSE),
        capacity: PortCapacity::Single,
        default_value: None,
        order: 3,
        extensions: OpaqueTable::new(),
    });
    assert_port_error(&graph, extra, "animation3d.port_undeclared");

    let mut graph = KindGraph::complete(&blend);
    let node = graph.builder.node_mut(graph.node);
    let mut repeated = node.ports[0].clone();
    repeated.id = PortId::new();
    let repeated_id = repeated.id;
    node.ports.push(repeated);
    assert_port_error(&graph, repeated_id, "animation3d.port_duplicate");
}

fn declared<'a>(
    kind: &'a NodeKindDescriptor,
    diagnostic: &GraphDiagnostic,
) -> Option<&'a PropertyDescriptor> {
    let named = diagnostic.property.as_ref()?;
    kind.properties
        .iter()
        .find(|property| &property.reference == named)
}

fn element_type(list_type: &str) -> Option<&'static str> {
    Some(match list_type {
        Keys::TYPE_FLOAT_LIST => Keys::TYPE_FLOAT,
        Keys::TYPE_BONE_LIST => Keys::TYPE_BONE,
        Keys::TYPE_BLEND_ENTRY_1D_LIST => Keys::TYPE_BLEND_ENTRY_1D,
        Keys::TYPE_BLEND_ENTRY_2D_LIST => Keys::TYPE_BLEND_ENTRY_2D,
        Keys::TYPE_STATE_LIST => Keys::TYPE_STATE,
        Keys::TYPE_EFFECTOR_LIST => Keys::TYPE_EFFECTOR,
        Keys::TYPE_BONE_SETTING_LIST => Keys::TYPE_BONE_SETTING,
        _ => return None,
    })
}

fn port<'a>(graph: &'a mut KindGraph, declared: &PortDescriptor) -> &'a mut GraphPort {
    graph
        .builder
        .node_mut(graph.node)
        .ports
        .iter_mut()
        .find(|port| port.definition == declared.reference)
        .expect("instantiated node has every declared port")
}

fn port_id(graph: &KindGraph, declared: &PortDescriptor) -> PortId {
    graph
        .builder
        .graph
        .node(graph.node)
        .and_then(|node| {
            node.ports
                .iter()
                .find(|port| port.definition == declared.reference)
        })
        .expect("instantiated node has every declared port")
        .id
}

fn first_error(graph: &KindGraph) -> GraphDiagnostic {
    compile(&graph.builder.graph)
        .expect_err("graph should fail compilation")
        .diagnostics
        .into_vec()
        .remove(0)
}

fn assert_property_invalid(
    kind: &NodeKindDescriptor,
    graph: &KindGraph,
    property: &PropertyDescriptor,
) {
    assert_property_error(kind, graph, property, "animation3d.property_invalid");
}

fn assert_property_error(
    kind: &NodeKindDescriptor,
    graph: &KindGraph,
    property: &PropertyDescriptor,
    code: &str,
) {
    let failure = compile(&graph.builder.graph).expect_err("graph should fail compilation");
    assert!(
        failure.diagnostics.iter().any(|diagnostic| {
            diagnostic.code == code
                && diagnostic.element == Some(GraphElementId::Node(graph.node))
                && diagnostic.property.as_ref() == Some(&property.reference)
        }),
        "{} {}: {:?}",
        kind.reference.key,
        property.reference.key,
        failure.diagnostics.as_slice()
    );
}

fn assert_port_error(graph: &KindGraph, port: PortId, code: &str) {
    let diagnostic = first_error(graph);
    assert_eq!(diagnostic.code, code, "{diagnostic:?}");
    assert_eq!(diagnostic.element, Some(GraphElementId::Port(port)));
}
