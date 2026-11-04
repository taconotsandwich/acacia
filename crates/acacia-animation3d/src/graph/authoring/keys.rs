use acacia_graph::{DescriptorRef, descriptor};

pub const ANIMATION_GRAPH_DOMAIN_KEY: &str = "acacia.animation3d";
pub const ANIMATION_GRAPH_DOMAIN_VERSION: u32 = 1;
pub const ANIMATION_GRAPH_COMPILER_VERSION: &str = "animation-graph-source-nodes";

pub fn animation_graph_domain() -> DescriptorRef {
    descriptor(ANIMATION_GRAPH_DOMAIN_KEY).expect("static Animation Graph domain key is valid")
}

pub struct AnimationGraphDescriptorKeys;

impl AnimationGraphDescriptorKeys {
    pub const EDGE_POSE: &'static str = "acacia.animation3d.edge.pose";

    pub const TYPE_POSE: &'static str = "acacia.animation3d.type.pose";
    pub const TYPE_FLOAT: &'static str = "acacia.animation3d.type.float";
    pub const TYPE_BOOL: &'static str = "acacia.animation3d.type.bool";
    pub const TYPE_INT: &'static str = "acacia.animation3d.type.int";
    pub const TYPE_TRIGGER: &'static str = "acacia.animation3d.type.trigger";
    pub const TYPE_VEC3: &'static str = "acacia.animation3d.type.vec3";
    pub const TYPE_STRING: &'static str = "acacia.animation3d.type.string";
    pub const TYPE_BONE: &'static str = "acacia.animation3d.type.bone";
    /// Exactly three bones, root to tip, as a list of [`Self::TYPE_BONE`].
    pub const TYPE_TWO_BONE_CHAIN: &'static str = "acacia.animation3d.type.two_bone_chain";
    pub const TYPE_FLOAT_PARAMETER: &'static str = "acacia.animation3d.type.float_parameter";
    pub const TYPE_INT_PARAMETER: &'static str = "acacia.animation3d.type.int_parameter";
    pub const TYPE_VEC3_PARAMETER: &'static str = "acacia.animation3d.type.vec3_parameter";
    pub const TYPE_BLEND_ENTRY_1D: &'static str = "acacia.animation3d.type.blend_entry_1d";
    pub const TYPE_BLEND_ENTRY_2D: &'static str = "acacia.animation3d.type.blend_entry_2d";
    pub const TYPE_STATE: &'static str = "acacia.animation3d.type.state";
    pub const TYPE_EFFECTOR: &'static str = "acacia.animation3d.type.effector";
    pub const TYPE_BONE_SETTING: &'static str = "acacia.animation3d.type.bone_setting";
    pub const TYPE_AXIS_LIMIT: &'static str = "acacia.animation3d.type.axis_limit";
    /// A `[min, max]` pair spanning one blend space axis.
    pub const TYPE_RANGE: &'static str = "acacia.animation3d.type.range";
    pub const TYPE_FLOAT_LIST: &'static str = "acacia.animation3d.type.float_list";
    pub const TYPE_BONE_LIST: &'static str = "acacia.animation3d.type.bone_list";
    pub const TYPE_BLEND_ENTRY_1D_LIST: &'static str =
        "acacia.animation3d.type.blend_entry_1d_list";
    pub const TYPE_BLEND_ENTRY_2D_LIST: &'static str =
        "acacia.animation3d.type.blend_entry_2d_list";
    pub const TYPE_STATE_LIST: &'static str = "acacia.animation3d.type.state_list";
    pub const TYPE_EFFECTOR_LIST: &'static str = "acacia.animation3d.type.effector_list";
    pub const TYPE_BONE_SETTING_LIST: &'static str = "acacia.animation3d.type.bone_setting_list";
    pub const TYPE_SKELETON: &'static str =
        <crate::skeleton::Skeleton as acacia_core::Asset>::TYPE_NAME;
    pub const TYPE_CLIP: &'static str =
        <crate::clip::AnimationClip3D as acacia_core::Asset>::TYPE_NAME;
    pub const TYPE_RETARGET_MAP: &'static str =
        <crate::retarget::RetargetMap as acacia_core::Asset>::TYPE_NAME;
    pub const TYPE_MIRROR_MAP: &'static str =
        <crate::graph::node::MirrorMapping as acacia_core::Asset>::TYPE_NAME;
    pub const TYPE_MOTION_DATABASE: &'static str =
        <crate::motion_matching::database::MotionDatabase as acacia_core::Asset>::TYPE_NAME;

    pub const NODE_PLAY_CLIP: &'static str = "acacia.animation3d.node.play_clip";
    pub const NODE_REST_POSE: &'static str = "acacia.animation3d.node.rest_pose";
    pub const NODE_BLEND: &'static str = "acacia.animation3d.node.blend";
    pub const NODE_BLEND_SPACE_1D: &'static str = "acacia.animation3d.node.blend_space_1d";
    pub const NODE_BLEND_SPACE_2D: &'static str = "acacia.animation3d.node.blend_space_2d";
    pub const NODE_ADDITIVE_BLEND: &'static str = "acacia.animation3d.node.additive_blend";
    pub const NODE_LAYER_BLEND: &'static str = "acacia.animation3d.node.layer_blend";
    pub const NODE_PLAYBACK_CHANNEL: &'static str = "acacia.animation3d.node.playback_channel";
    pub const NODE_SELECT: &'static str = "acacia.animation3d.node.select";
    pub const NODE_MIRROR: &'static str = "acacia.animation3d.node.mirror";
    pub const NODE_INERTIALIZE: &'static str = "acacia.animation3d.node.inertialize";
    pub const NODE_IK_TWO_BONE: &'static str = "acacia.animation3d.node.ik_two_bone";
    pub const NODE_IK_CHAIN: &'static str = "acacia.animation3d.node.ik_chain";
    pub const NODE_LOOK_AT: &'static str = "acacia.animation3d.node.look_at";
    pub const NODE_FOOT_PLACEMENT: &'static str = "acacia.animation3d.node.foot_placement";
    pub const NODE_FULL_BODY_IK: &'static str = "acacia.animation3d.node.full_body_ik";
    pub const NODE_MOTION_MATCH: &'static str = "acacia.animation3d.node.motion_match";
    pub const NODE_MONTAGE_SLOT: &'static str = "acacia.animation3d.node.montage_slot";
    pub const NODE_OUTPUT: &'static str = "acacia.animation3d.node.output";

    pub const PORT_PLAY_CLIP_POSE: &'static str = "acacia.animation3d.port.play_clip.pose";
    pub const PORT_REST_POSE_POSE: &'static str = "acacia.animation3d.port.rest_pose.pose";
    pub const PORT_BLEND_A: &'static str = "acacia.animation3d.port.blend.a";
    pub const PORT_BLEND_B: &'static str = "acacia.animation3d.port.blend.b";
    pub const PORT_BLEND_POSE: &'static str = "acacia.animation3d.port.blend.pose";
    pub const PORT_BLEND_SPACE_1D_POSE: &'static str =
        "acacia.animation3d.port.blend_space_1d.pose";
    pub const PORT_BLEND_SPACE_2D_POSE: &'static str =
        "acacia.animation3d.port.blend_space_2d.pose";
    pub const PORT_ADDITIVE_BLEND_BASE: &'static str =
        "acacia.animation3d.port.additive_blend.base";
    pub const PORT_ADDITIVE_BLEND_ADDITIVE: &'static str =
        "acacia.animation3d.port.additive_blend.additive";
    pub const PORT_ADDITIVE_BLEND_POSE: &'static str =
        "acacia.animation3d.port.additive_blend.pose";
    pub const PORT_LAYER_BLEND_BASE: &'static str = "acacia.animation3d.port.layer_blend.base";
    pub const PORT_LAYER_BLEND_OVERLAY: &'static str =
        "acacia.animation3d.port.layer_blend.overlay";
    pub const PORT_LAYER_BLEND_POSE: &'static str = "acacia.animation3d.port.layer_blend.pose";
    pub const PORT_PLAYBACK_CHANNEL_STATES_POSE: &'static str =
        "acacia.animation3d.port.playback_channel.states.pose";
    pub const PORT_PLAYBACK_CHANNEL_POSE: &'static str =
        "acacia.animation3d.port.playback_channel.pose";
    pub const PORT_SELECT_BRANCHES: &'static str = "acacia.animation3d.port.select.branches";
    pub const PORT_SELECT_POSE: &'static str = "acacia.animation3d.port.select.pose";
    pub const PORT_MIRROR_INPUT: &'static str = "acacia.animation3d.port.mirror.input";
    pub const PORT_MIRROR_POSE: &'static str = "acacia.animation3d.port.mirror.pose";
    pub const PORT_INERTIALIZE_INPUT: &'static str = "acacia.animation3d.port.inertialize.input";
    pub const PORT_INERTIALIZE_POSE: &'static str = "acacia.animation3d.port.inertialize.pose";
    pub const PORT_IK_TWO_BONE_INPUT: &'static str = "acacia.animation3d.port.ik_two_bone.input";
    pub const PORT_IK_TWO_BONE_POSE: &'static str = "acacia.animation3d.port.ik_two_bone.pose";
    pub const PORT_IK_CHAIN_INPUT: &'static str = "acacia.animation3d.port.ik_chain.input";
    pub const PORT_IK_CHAIN_POSE: &'static str = "acacia.animation3d.port.ik_chain.pose";
    pub const PORT_LOOK_AT_INPUT: &'static str = "acacia.animation3d.port.look_at.input";
    pub const PORT_LOOK_AT_POSE: &'static str = "acacia.animation3d.port.look_at.pose";
    pub const PORT_FOOT_PLACEMENT_INPUT: &'static str =
        "acacia.animation3d.port.foot_placement.input";
    pub const PORT_FOOT_PLACEMENT_POSE: &'static str =
        "acacia.animation3d.port.foot_placement.pose";
    pub const PORT_FULL_BODY_IK_INPUT: &'static str = "acacia.animation3d.port.full_body_ik.input";
    pub const PORT_FULL_BODY_IK_POSE: &'static str = "acacia.animation3d.port.full_body_ik.pose";
    pub const PORT_MOTION_MATCH_POSE: &'static str = "acacia.animation3d.port.motion_match.pose";
    pub const PORT_MONTAGE_SLOT_SOURCE: &'static str =
        "acacia.animation3d.port.montage_slot.source";
    pub const PORT_MONTAGE_SLOT_POSE: &'static str = "acacia.animation3d.port.montage_slot.pose";
    pub const PORT_OUTPUT_INPUT: &'static str = "acacia.animation3d.port.output.input";

    pub const TEMPLATE_REST_POSE: &'static str = "acacia.animation3d.template.rest_pose";

    pub const PROPERTY_SKELETON: &'static str = "acacia.animation3d.property.skeleton";
    pub const PROPERTY_RANGE_X: &'static str = "acacia.animation3d.property.range_x";
    pub const PROPERTY_RANGE_Y: &'static str = "acacia.animation3d.property.range_y";
    /// The span of an axis that does not author its own.
    pub const RANGE_DEFAULT: [f64; 2] = [0.0, 1.0];
    pub const PROPERTY_CLIP: &'static str = "acacia.animation3d.property.clip";
    pub const PROPERTY_RETARGET_MAP: &'static str = "acacia.animation3d.property.retarget_map";
    pub const PROPERTY_SPEED_PARAM: &'static str = "acacia.animation3d.property.speed_param";
    pub const PROPERTY_ALPHA_PARAM: &'static str = "acacia.animation3d.property.alpha_param";
    pub const PROPERTY_PARAM: &'static str = "acacia.animation3d.property.param";
    pub const PROPERTY_PARAM_X: &'static str = "acacia.animation3d.property.param_x";
    pub const PROPERTY_PARAM_Y: &'static str = "acacia.animation3d.property.param_y";
    pub const PROPERTY_ENTRIES: &'static str = "acacia.animation3d.property.entries";
    pub const PROPERTY_MASK_WEIGHTS: &'static str = "acacia.animation3d.property.mask_weights";
    pub const PROPERTY_STATES: &'static str = "acacia.animation3d.property.states";
    pub const PROPERTY_CONDITION_PARAM: &'static str =
        "acacia.animation3d.property.condition_param";
    pub const PROPERTY_MIRROR_MAP: &'static str = "acacia.animation3d.property.mirror_map";
    pub const PROPERTY_DURATION: &'static str = "acacia.animation3d.property.duration";
    pub const PROPERTY_ROOT_BONE: &'static str = "acacia.animation3d.property.root_bone";
    pub const PROPERTY_MID_BONE: &'static str = "acacia.animation3d.property.mid_bone";
    pub const PROPERTY_TIP_BONE: &'static str = "acacia.animation3d.property.tip_bone";
    pub const PROPERTY_TARGET_PARAM: &'static str = "acacia.animation3d.property.target_param";
    pub const PROPERTY_POLE_PARAM: &'static str = "acacia.animation3d.property.pole_param";
    pub const PROPERTY_BLEND_WEIGHT: &'static str = "acacia.animation3d.property.blend_weight";
    pub const PROPERTY_BONE_CHAIN: &'static str = "acacia.animation3d.property.bone_chain";
    pub const PROPERTY_MAX_ITERATIONS: &'static str = "acacia.animation3d.property.max_iterations";
    pub const PROPERTY_CONVERGENCE_THRESHOLD: &'static str =
        "acacia.animation3d.property.convergence_threshold";
    pub const PROPERTY_SOLVER: &'static str = "acacia.animation3d.property.solver";
    pub const PROPERTY_SOFT_REACH: &'static str = "acacia.animation3d.property.soft_reach";
    pub const PROPERTY_CHAIN_WEIGHTS: &'static str = "acacia.animation3d.property.chain_weights";
    pub const PROPERTY_CLAMP_HORIZONTAL: &'static str =
        "acacia.animation3d.property.clamp_horizontal";
    pub const PROPERTY_CLAMP_VERTICAL: &'static str = "acacia.animation3d.property.clamp_vertical";
    pub const PROPERTY_SPEED: &'static str = "acacia.animation3d.property.speed";
    pub const PROPERTY_LEFT_FOOT_BONE: &'static str = "acacia.animation3d.property.left_foot_bone";
    pub const PROPERTY_RIGHT_FOOT_BONE: &'static str =
        "acacia.animation3d.property.right_foot_bone";
    pub const PROPERTY_LEFT_IK_CHAIN: &'static str = "acacia.animation3d.property.left_ik_chain";
    pub const PROPERTY_RIGHT_IK_CHAIN: &'static str = "acacia.animation3d.property.right_ik_chain";
    pub const PROPERTY_HIP_BONE: &'static str = "acacia.animation3d.property.hip_bone";
    pub const PROPERTY_RAYCAST_HEIGHT: &'static str = "acacia.animation3d.property.raycast_height";
    pub const PROPERTY_RAYCAST_DISTANCE: &'static str =
        "acacia.animation3d.property.raycast_distance";
    pub const PROPERTY_FOOT_OFFSET: &'static str = "acacia.animation3d.property.foot_offset";
    pub const PROPERTY_HIP_ADJUSTMENT_SPEED: &'static str =
        "acacia.animation3d.property.hip_adjustment_speed";
    pub const PROPERTY_MAX_CORRECTION: &'static str = "acacia.animation3d.property.max_correction";
    pub const PROPERTY_EFFECTORS: &'static str = "acacia.animation3d.property.effectors";
    pub const PROPERTY_BONE_SETTINGS: &'static str = "acacia.animation3d.property.bone_settings";
    pub const PROPERTY_ITERATIONS: &'static str = "acacia.animation3d.property.iterations";
    pub const PROPERTY_MASS_MULTIPLIER: &'static str =
        "acacia.animation3d.property.mass_multiplier";
    pub const PROPERTY_ALLOW_STRETCH: &'static str = "acacia.animation3d.property.allow_stretch";
    pub const PROPERTY_MAX_ANGLE: &'static str = "acacia.animation3d.property.max_angle";
    pub const PROPERTY_OVER_RELAXATION: &'static str =
        "acacia.animation3d.property.over_relaxation";
    pub const PROPERTY_ROOT_BEHAVIOR: &'static str = "acacia.animation3d.property.root_behavior";
    pub const PROPERTY_DATABASE: &'static str = "acacia.animation3d.property.database";
    pub const PROPERTY_POSE_WEIGHT: &'static str = "acacia.animation3d.property.pose_weight";
    pub const PROPERTY_TRAJECTORY_WEIGHT: &'static str =
        "acacia.animation3d.property.trajectory_weight";
    pub const PROPERTY_QUERY_RATE: &'static str = "acacia.animation3d.property.query_rate";
    pub const PROPERTY_INERTIALIZE_DURATION: &'static str =
        "acacia.animation3d.property.inertialize_duration";
    pub const PROPERTY_CHANGE_THRESHOLD: &'static str =
        "acacia.animation3d.property.change_threshold";
    pub const PROPERTY_ASYNC_QUERIES: &'static str = "acacia.animation3d.property.async_queries";
    pub const PROPERTY_DESIRED_VELOCITY_PARAM: &'static str =
        "acacia.animation3d.property.desired_velocity_param";
    pub const PROPERTY_DESIRED_FACING_PARAM: &'static str =
        "acacia.animation3d.property.desired_facing_param";
    pub const PROPERTY_STEERING_HALF_LIFE: &'static str =
        "acacia.animation3d.property.steering_half_life";
    pub const PROPERTY_SLOT_NAME: &'static str = "acacia.animation3d.property.slot_name";
}
