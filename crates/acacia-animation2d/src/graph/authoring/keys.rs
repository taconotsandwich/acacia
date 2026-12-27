//! Descriptor keys for the `"acacia.animation2d"` graph domain.

use acacia_core::Asset;
use acacia_graph::{DescriptorRef, descriptor};

use crate::graph::ANIMATION_GRAPH_2D_DOMAIN_KEY;
use crate::skeleton::Skeleton2D;
use crate::tracks::AnimationClip2D;

pub const ANIMATION_GRAPH_2D_DOMAIN_VERSION: u32 = 0;
pub const ANIMATION_GRAPH_2D_COMPILER_VERSION: &str = "animation2d-graph-v0";

pub fn animation_graph_2d_domain() -> DescriptorRef {
    descriptor(ANIMATION_GRAPH_2D_DOMAIN_KEY).expect("static 2D animation graph domain key is valid")
}

pub struct AnimationGraph2DDescriptorKeys;

impl AnimationGraph2DDescriptorKeys {
    pub const EDGE_POSE: &'static str = "acacia.animation2d.edge.pose";

    pub const TYPE_POSE: &'static str = "acacia.animation2d.type.pose";
    pub const TYPE_FLOAT: &'static str = "acacia.animation2d.type.float";
    pub const TYPE_BOOL: &'static str = "acacia.animation2d.type.bool";
    pub const TYPE_INT: &'static str = "acacia.animation2d.type.int";
    pub const TYPE_TRIGGER: &'static str = "acacia.animation2d.type.trigger";
    pub const TYPE_STRING: &'static str = "acacia.animation2d.type.string";
    pub const TYPE_FLOAT_PARAMETER: &'static str = "acacia.animation2d.type.float_parameter";
    pub const TYPE_RANGE: &'static str = "acacia.animation2d.type.range";
    pub const TYPE_FLOAT_LIST: &'static str = "acacia.animation2d.type.float_list";
    pub const TYPE_BLEND_ENTRY_1D: &'static str = "acacia.animation2d.type.blend_entry_1d";
    pub const TYPE_BLEND_ENTRY_2D: &'static str = "acacia.animation2d.type.blend_entry_2d";
    pub const TYPE_STATE: &'static str = "acacia.animation2d.type.state";
    pub const TYPE_BLEND_ENTRY_1D_LIST: &'static str = "acacia.animation2d.type.blend_entry_1d_list";
    pub const TYPE_BLEND_ENTRY_2D_LIST: &'static str = "acacia.animation2d.type.blend_entry_2d_list";
    pub const TYPE_STATE_LIST: &'static str = "acacia.animation2d.type.state_list";
    pub const TYPE_SKELETON: &'static str = Skeleton2D::TYPE_NAME;
    pub const TYPE_CLIP: &'static str = AnimationClip2D::TYPE_NAME;

    pub const NODE_REST_POSE: &'static str = "acacia.animation2d.node.rest_pose";
    pub const NODE_PLAY_CLIP: &'static str = "acacia.animation2d.node.play_clip";
    pub const NODE_BLEND2: &'static str = "acacia.animation2d.node.blend2";
    pub const NODE_ADDITIVE: &'static str = "acacia.animation2d.node.additive";
    pub const NODE_BLEND_SPACE_1D: &'static str = "acacia.animation2d.node.blend_space_1d";
    pub const NODE_BLEND_SPACE_2D: &'static str = "acacia.animation2d.node.blend_space_2d";
    pub const NODE_PLAYBACK_CHANNEL: &'static str = "acacia.animation2d.node.playback_channel";
    pub const NODE_MONTAGE_SLOT: &'static str = "acacia.animation2d.node.montage_slot";
    pub const NODE_OUTPUT: &'static str = "acacia.animation2d.node.output";

    pub const PORT_REST_POSE_POSE: &'static str = "acacia.animation2d.port.rest_pose.pose";
    pub const PORT_PLAY_CLIP_POSE: &'static str = "acacia.animation2d.port.play_clip.pose";
    pub const PORT_BLEND2_A: &'static str = "acacia.animation2d.port.blend2.a";
    pub const PORT_BLEND2_B: &'static str = "acacia.animation2d.port.blend2.b";
    pub const PORT_BLEND2_POSE: &'static str = "acacia.animation2d.port.blend2.pose";
    pub const PORT_ADDITIVE_BASE: &'static str = "acacia.animation2d.port.additive.base";
    pub const PORT_ADDITIVE_ADDITIVE: &'static str = "acacia.animation2d.port.additive.additive";
    pub const PORT_ADDITIVE_POSE: &'static str = "acacia.animation2d.port.additive.pose";
    pub const PORT_BLEND_SPACE_1D_POSE: &'static str = "acacia.animation2d.port.blend_space_1d.pose";
    pub const PORT_BLEND_SPACE_2D_POSE: &'static str = "acacia.animation2d.port.blend_space_2d.pose";
    pub const PORT_PLAYBACK_CHANNEL_STATES_POSE: &'static str = "acacia.animation2d.port.playback_channel.states.pose";
    pub const PORT_PLAYBACK_CHANNEL_POSE: &'static str = "acacia.animation2d.port.playback_channel.pose";
    pub const PORT_MONTAGE_SLOT_SOURCE: &'static str = "acacia.animation2d.port.montage_slot.source";
    pub const PORT_MONTAGE_SLOT_POSE: &'static str = "acacia.animation2d.port.montage_slot.pose";
    pub const PORT_OUTPUT_INPUT: &'static str = "acacia.animation2d.port.output.input";

    pub const TEMPLATE_REST_POSE: &'static str = "acacia.animation2d.template.rest_pose";

    pub const PROPERTY_SKELETON: &'static str = "acacia.animation2d.property.skeleton";
    pub const PROPERTY_CLIP: &'static str = "acacia.animation2d.property.clip";
    pub const PROPERTY_LOOP_MODE: &'static str = "acacia.animation2d.property.loop_mode";
    pub const PROPERTY_SPEED: &'static str = "acacia.animation2d.property.speed";
    pub const PROPERTY_SPEED_PARAM: &'static str = "acacia.animation2d.property.speed_param";
    pub const PROPERTY_ALPHA: &'static str = "acacia.animation2d.property.alpha";
    pub const PROPERTY_ALPHA_PARAM: &'static str = "acacia.animation2d.property.alpha_param";
    pub const PROPERTY_MASK_WEIGHTS: &'static str = "acacia.animation2d.property.mask_weights";
    pub const PROPERTY_PARAM: &'static str = "acacia.animation2d.property.param";
    pub const PROPERTY_PARAM_X: &'static str = "acacia.animation2d.property.param_x";
    pub const PROPERTY_PARAM_Y: &'static str = "acacia.animation2d.property.param_y";
    pub const PROPERTY_RANGE_X: &'static str = "acacia.animation2d.property.range_x";
    pub const PROPERTY_RANGE_Y: &'static str = "acacia.animation2d.property.range_y";
    pub const PROPERTY_ENTRIES: &'static str = "acacia.animation2d.property.entries";
    pub const PROPERTY_SYNC_GROUP: &'static str = "acacia.animation2d.property.sync_group";
    pub const PROPERTY_SYNC_MARKER_BASED: &'static str = "acacia.animation2d.property.sync_marker_based";
    pub const PROPERTY_STATES: &'static str = "acacia.animation2d.property.states";
    pub const PROPERTY_SLOT_NAME: &'static str = "acacia.animation2d.property.slot_name";

    pub const RANGE_DEFAULT: [f64; 2] = [0.0, 1.0];
}
