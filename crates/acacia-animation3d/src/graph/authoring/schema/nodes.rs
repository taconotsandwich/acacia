use acacia_graph::{
    DynamicPortPolicy, NodeCapabilities, NodeKindDescriptor, PortCapacity, PortDescriptor,
    PortDirection, PortFlags, PortOrientation, descriptor,
};

use super::super::keys::AnimationGraphDescriptorKeys as Keys;
use super::properties::properties;

pub(super) fn nodes() -> Vec<NodeKindDescriptor> {
    [
        (Keys::NODE_PLAY_CLIP, "Play Clip", "Sources"),
        (Keys::NODE_REST_POSE, "Rest Pose", "Sources"),
        (Keys::NODE_BLEND_SPACE_1D, "Blend Space 1D", "Sources"),
        (Keys::NODE_BLEND_SPACE_2D, "Blend Space 2D", "Sources"),
        (Keys::NODE_MOTION_MATCH, "Motion Match", "Sources"),
        (Keys::NODE_BLEND, "Blend", "Blending"),
        (Keys::NODE_ADDITIVE_BLEND, "Additive Blend", "Blending"),
        (Keys::NODE_LAYER_BLEND, "Layer Blend", "Blending"),
        (Keys::NODE_INERTIALIZE, "Inertialize", "Blending"),
        (Keys::NODE_PLAYBACK_CHANNEL, "Playback Channel", "Flow"),
        (Keys::NODE_SELECT, "Select", "Flow"),
        (Keys::NODE_MONTAGE_SLOT, "Montage Slot", "Flow"),
        (Keys::NODE_MIRROR, "Mirror", "Pose"),
        (Keys::NODE_IK_TWO_BONE, "Two Bone IK", "Pose"),
        (Keys::NODE_IK_CHAIN, "Chain IK", "Pose"),
        (Keys::NODE_LOOK_AT, "Look At", "Pose"),
        (Keys::NODE_FOOT_PLACEMENT, "Foot Placement", "Pose"),
        (Keys::NODE_FULL_BODY_IK, "Full Body IK", "Pose"),
        (Keys::NODE_OUTPUT, "Output", "Output"),
    ]
    .into_iter()
    .map(|(key, title, category)| NodeKindDescriptor {
        reference: descriptor(key).expect("static animation node descriptor"),
        version: 1,
        title: title.into(),
        category: category.into(),
        icon: None,
        search_terms: vec![title.to_lowercase()],
        documentation: None,
        ports: ports(key),
        properties: properties(key),
        capabilities: NodeCapabilities::SELECTABLE
            | NodeCapabilities::MOVABLE
            | NodeCapabilities::DELETABLE
            | NodeCapabilities::COPYABLE
            | NodeCapabilities::DUPLICABLE
            | NodeCapabilities::GROUPABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: Vec::new(),
        view_key: None,
        instance_kind: None,
        ordered_children: false,
    })
    .collect()
}

fn ports(kind: &str) -> Vec<PortDescriptor> {
    let (inputs, output): (&[(&str, &str)], Option<&str>) = match kind {
        Keys::NODE_PLAY_CLIP => (&[], Some(Keys::PORT_PLAY_CLIP_POSE)),
        Keys::NODE_REST_POSE => (&[], Some(Keys::PORT_REST_POSE_POSE)),
        Keys::NODE_BLEND_SPACE_1D => (&[], Some(Keys::PORT_BLEND_SPACE_1D_POSE)),
        Keys::NODE_BLEND_SPACE_2D => (&[], Some(Keys::PORT_BLEND_SPACE_2D_POSE)),
        Keys::NODE_MOTION_MATCH => (&[], Some(Keys::PORT_MOTION_MATCH_POSE)),
        Keys::NODE_BLEND => (
            &[(Keys::PORT_BLEND_A, "A"), (Keys::PORT_BLEND_B, "B")],
            Some(Keys::PORT_BLEND_POSE),
        ),
        Keys::NODE_ADDITIVE_BLEND => (
            &[
                (Keys::PORT_ADDITIVE_BLEND_BASE, "Base"),
                (Keys::PORT_ADDITIVE_BLEND_ADDITIVE, "Additive"),
            ],
            Some(Keys::PORT_ADDITIVE_BLEND_POSE),
        ),
        Keys::NODE_LAYER_BLEND => (
            &[
                (Keys::PORT_LAYER_BLEND_BASE, "Base"),
                (Keys::PORT_LAYER_BLEND_OVERLAY, "Overlay"),
            ],
            Some(Keys::PORT_LAYER_BLEND_POSE),
        ),
        Keys::NODE_INERTIALIZE => (
            &[(Keys::PORT_INERTIALIZE_INPUT, "Input")],
            Some(Keys::PORT_INERTIALIZE_POSE),
        ),
        Keys::NODE_PLAYBACK_CHANNEL => (
            &[(Keys::PORT_PLAYBACK_CHANNEL_STATES_POSE, "States")],
            Some(Keys::PORT_PLAYBACK_CHANNEL_POSE),
        ),
        Keys::NODE_SELECT => (
            &[(Keys::PORT_SELECT_BRANCHES, "Branches")],
            Some(Keys::PORT_SELECT_POSE),
        ),
        Keys::NODE_MONTAGE_SLOT => (
            &[(Keys::PORT_MONTAGE_SLOT_SOURCE, "Source")],
            Some(Keys::PORT_MONTAGE_SLOT_POSE),
        ),
        Keys::NODE_MIRROR => (
            &[(Keys::PORT_MIRROR_INPUT, "Input")],
            Some(Keys::PORT_MIRROR_POSE),
        ),
        Keys::NODE_IK_TWO_BONE => (
            &[(Keys::PORT_IK_TWO_BONE_INPUT, "Input")],
            Some(Keys::PORT_IK_TWO_BONE_POSE),
        ),
        Keys::NODE_IK_CHAIN => (
            &[(Keys::PORT_IK_CHAIN_INPUT, "Input")],
            Some(Keys::PORT_IK_CHAIN_POSE),
        ),
        Keys::NODE_LOOK_AT => (
            &[(Keys::PORT_LOOK_AT_INPUT, "Input")],
            Some(Keys::PORT_LOOK_AT_POSE),
        ),
        Keys::NODE_FOOT_PLACEMENT => (
            &[(Keys::PORT_FOOT_PLACEMENT_INPUT, "Input")],
            Some(Keys::PORT_FOOT_PLACEMENT_POSE),
        ),
        Keys::NODE_FULL_BODY_IK => (
            &[(Keys::PORT_FULL_BODY_IK_INPUT, "Input")],
            Some(Keys::PORT_FULL_BODY_IK_POSE),
        ),
        Keys::NODE_OUTPUT => (&[(Keys::PORT_OUTPUT_INPUT, "Pose")], None),
        _ => unreachable!("the animation node catalogue only requests known ports"),
    };
    let mut ports: Vec<_> = inputs
        .iter()
        .enumerate()
        .map(|(order, (key, title))| {
            let multiple = matches!(
                *key,
                Keys::PORT_PLAYBACK_CHANNEL_STATES_POSE | Keys::PORT_SELECT_BRANCHES
            );
            port(key, title, PortDirection::Input, multiple, order as i32)
        })
        .collect();
    if let Some(key) = output {
        ports.push(port(
            key,
            "Pose",
            PortDirection::Output,
            true,
            ports.len() as i32,
        ));
    }
    ports
}

fn port(
    key: &str,
    title: &str,
    direction: PortDirection,
    multiple: bool,
    order: i32,
) -> PortDescriptor {
    PortDescriptor {
        reference: descriptor(key).expect("static animation port descriptor"),
        display_name: title.into(),
        direction,
        data_type: descriptor(Keys::TYPE_POSE).expect("static pose descriptor"),
        capacity: if multiple {
            PortCapacity::Multi
        } else {
            PortCapacity::Single
        },
        order,
        orientation: PortOrientation::Horizontal,
        default_value: None,
        flags: PortFlags::empty(),
    }
}
