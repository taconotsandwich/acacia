use acacia_graph::{GraphChoice, GraphDocument, GraphValue, PortCapacity};

use crate::graph::authoring::{AnimationGraphDescriptorKeys as Keys, graph_choices};

use super::builders::*;
use super::nodes_basic::{asset, play_clip};

fn values(graph: &GraphDocument, source: &str, filter: Option<&str>) -> Vec<String> {
    graph_choices(graph, source, filter)
        .unwrap_or_else(|error| panic!("{source}: {error}"))
        .into_iter()
        .map(|choice| choice.value)
        .collect()
}

fn slot(builder: &mut GraphBuilder, name: &str) -> NodeHandle {
    builder.node(
        Keys::NODE_MONTAGE_SLOT,
        Some(Keys::PORT_MONTAGE_SLOT_POSE),
        &[(Keys::PORT_MONTAGE_SLOT_SOURCE, PortCapacity::Single)],
        props([(
            Keys::PROPERTY_SLOT_NAME,
            GraphValue::String(name.to_string()),
        )]),
    )
}

fn state(name: &str, tags: &[&str]) -> GraphValue {
    map([
        ("name", GraphValue::String(name.to_string())),
        (
            "tags",
            list(
                tags.iter()
                    .map(|tag| GraphValue::String((*tag).to_string()))
                    .collect(),
            ),
        ),
    ])
}

/// A graph whose output is one playback channel with the given states, each
/// posed by the one clip.
fn channel_graph(states: Vec<GraphValue>) -> GraphBuilder {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let pose = play_clip(&mut builder, asset("idle"), None);
    let inputs = states.len();
    let channel = builder.node(
        Keys::NODE_PLAYBACK_CHANNEL,
        Some(Keys::PORT_PLAYBACK_CHANNEL_POSE),
        &[(Keys::PORT_PLAYBACK_CHANNEL_STATES_POSE, PortCapacity::Multi)],
        props([(Keys::PROPERTY_STATES, list(states))]),
    );
    for order in 0..inputs {
        builder.connect(
            &pose,
            &channel,
            Keys::PORT_PLAYBACK_CHANNEL_STATES_POSE,
            Some(order as i32),
        );
    }
    builder.output(&channel);
    builder
}

#[test]
fn parameters_are_offered_in_authored_order_and_filtered_by_type() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    builder.variable("speed", Keys::TYPE_FLOAT, Some(GraphValue::F64(1.0)));
    builder.variable("grounded", Keys::TYPE_BOOL, Some(GraphValue::Bool(true)));
    // Authoring may leave a variable without a default, and a task can name it.
    builder.variable("turn", Keys::TYPE_FLOAT, None);
    builder.variable("step", Keys::TYPE_INT, Some(GraphValue::I64(1)));
    builder.variable(
        "aim",
        Keys::TYPE_VEC3,
        Some(GraphValue::Vec3([0.0, 0.0, 0.0])),
    );
    builder.variable("jump", Keys::TYPE_TRIGGER, None);
    let graph = &builder.graph;

    assert_eq!(
        values(graph, "parameters", Some("float")),
        ["speed", "turn"]
    );
    assert_eq!(values(graph, "parameters", Some("bool")), ["grounded"]);
    assert_eq!(values(graph, "parameters", Some("int")), ["step"]);
    assert_eq!(values(graph, "parameters", Some("vector3")), ["aim"]);
    assert_eq!(values(graph, "parameters", Some("trigger")), ["jump"]);
    assert_eq!(
        values(graph, "parameters", None),
        ["speed", "grounded", "turn", "step", "aim", "jump"]
    );
}

#[test]
fn slots_are_the_named_montage_slots_once_each() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    slot(&mut builder, "UpperBody");
    slot(&mut builder, "");
    slot(&mut builder, "Face");
    slot(&mut builder, "UpperBody");

    assert_eq!(values(&builder.graph, "slots", None), ["Face", "UpperBody"]);
}

#[test]
fn tags_are_what_the_states_of_every_channel_declare() {
    let builder = channel_graph(vec![
        state("Idle", &["grounded"]),
        state("Run", &["moving", "grounded"]),
    ]);

    assert_eq!(values(&builder.graph, "tags", None), ["grounded", "moving"]);
}

#[test]
fn a_channel_is_named_by_its_lowered_id_and_lists_its_states_by_index() {
    let builder = channel_graph(vec![state("Idle", &[]), state("Run", &[])]);
    let lowered = compile_decode(&builder.graph);
    let id = lowered
        .nodes
        .iter()
        .find_map(|node| match node {
            crate::graph::descriptor::AnimationNodeDescriptor::PlaybackChannel { id, .. } => {
                Some(id.0.to_string())
            }
            _ => None,
        })
        .expect("the channel lowers");

    let channels = graph_choices(&builder.graph, "channels", None).unwrap();
    assert_eq!(
        channels,
        [GraphChoice {
            value: id.clone(),
            label: format!("Channel {id}"),
        }]
    );

    let states = graph_choices(&builder.graph, "states", Some(&id)).unwrap();
    assert_eq!(
        states,
        [
            GraphChoice {
                value: "0".to_string(),
                label: "Idle".to_string(),
            },
            GraphChoice {
                value: "1".to_string(),
                label: "Run".to_string(),
            },
        ]
    );
    assert_eq!(values(&builder.graph, "states", Some("999")), [""; 0]);
    assert_eq!(values(&builder.graph, "states", None), [""; 0]);
}

#[test]
fn a_graph_that_does_not_lower_still_names_what_needs_no_lowering() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    builder.variable("speed", Keys::TYPE_FLOAT, None);

    assert_eq!(values(&builder.graph, "parameters", None), ["speed"]);
    assert!(graph_choices(&builder.graph, "channels", None).is_err());
    assert!(graph_choices(&builder.graph, "states", Some("1")).is_err());
}

#[test]
fn a_source_the_graph_does_not_know_is_an_error() {
    let builder = GraphBuilder::new(asset("skeleton"));

    let error = graph_choices(&builder.graph, "bones", None).unwrap_err();

    assert!(error.contains("bones"), "{error}");
}
