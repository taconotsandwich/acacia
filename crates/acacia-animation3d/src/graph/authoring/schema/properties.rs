use acacia_graph::{GraphListValue, GraphValue, PropertyDescriptor, descriptor};

use super::super::keys::AnimationGraphDescriptorKeys as Keys;

/// Properties of `kind` exactly as lowering reads them: a required property has
/// no default, and every default is the value lowering assumes when the
/// property is absent.
pub(super) fn properties(kind: &str) -> Vec<PropertyDescriptor> {
    match kind {
        Keys::NODE_PLAY_CLIP => vec![
            required(Keys::PROPERTY_CLIP, "Clip", Keys::TYPE_CLIP),
            optional(
                Keys::PROPERTY_RETARGET_MAP,
                "Retarget Map",
                Keys::TYPE_RETARGET_MAP,
            ),
            optional(
                Keys::PROPERTY_SPEED_PARAM,
                "Speed Parameter",
                Keys::TYPE_FLOAT_PARAMETER,
            ),
        ],
        Keys::NODE_BLEND | Keys::NODE_ADDITIVE_BLEND => vec![alpha()],
        Keys::NODE_LAYER_BLEND => vec![alpha(), mask()],
        Keys::NODE_BLEND_SPACE_1D => vec![
            required(
                Keys::PROPERTY_PARAM,
                "Parameter",
                Keys::TYPE_FLOAT_PARAMETER,
            ),
            list(
                Keys::PROPERTY_ENTRIES,
                "Entries",
                Keys::TYPE_BLEND_ENTRY_1D_LIST,
                Keys::TYPE_BLEND_ENTRY_1D,
            ),
        ],
        Keys::NODE_BLEND_SPACE_2D => vec![
            required(
                Keys::PROPERTY_PARAM_X,
                "X Parameter",
                Keys::TYPE_FLOAT_PARAMETER,
            ),
            required(
                Keys::PROPERTY_PARAM_Y,
                "Y Parameter",
                Keys::TYPE_FLOAT_PARAMETER,
            ),
            list(
                Keys::PROPERTY_ENTRIES,
                "Entries",
                Keys::TYPE_BLEND_ENTRY_2D_LIST,
                Keys::TYPE_BLEND_ENTRY_2D,
            ),
        ],
        Keys::NODE_STATE_MACHINE => vec![
            required(Keys::PROPERTY_STATES, "States", Keys::TYPE_STATE_LIST),
            list(
                Keys::PROPERTY_TRANSITIONS,
                "Transitions",
                Keys::TYPE_TRANSITION_LIST,
                Keys::TYPE_TRANSITION,
            ),
        ],
        Keys::NODE_SELECT => vec![required(
            Keys::PROPERTY_CONDITION_PARAM,
            "Branch Parameter",
            Keys::TYPE_INT_PARAMETER,
        )],
        Keys::NODE_MIRROR => vec![required(
            Keys::PROPERTY_MIRROR_MAP,
            "Mirror Map",
            Keys::TYPE_MIRROR_MAP,
        )],
        Keys::NODE_INERTIALIZE => vec![float(Keys::PROPERTY_DURATION, "Duration", 0.25)],
        Keys::NODE_IK_TWO_BONE => vec![
            bone(Keys::PROPERTY_ROOT_BONE, "Root Bone"),
            bone(Keys::PROPERTY_MID_BONE, "Mid Bone"),
            bone(Keys::PROPERTY_TIP_BONE, "Tip Bone"),
            target(),
            required(
                Keys::PROPERTY_POLE_PARAM,
                "Pole Parameter",
                Keys::TYPE_VEC3_PARAMETER,
            ),
            weight(),
        ],
        Keys::NODE_IK_CHAIN => vec![
            bone_chain(),
            target(),
            optional(
                Keys::PROPERTY_POLE_PARAM,
                "Pole Parameter",
                Keys::TYPE_VEC3_PARAMETER,
            ),
            weight(),
            integer(Keys::PROPERTY_MAX_ITERATIONS, "Maximum Iterations", 10),
            float(
                Keys::PROPERTY_CONVERGENCE_THRESHOLD,
                "Convergence Threshold",
                0.001,
            ),
            string(Keys::PROPERTY_SOLVER, "Solver", "FABRIK"),
            float(Keys::PROPERTY_SOFT_REACH, "Soft Reach Fraction", 0.0),
        ],
        Keys::NODE_LOOK_AT => vec![
            bone_chain(),
            list(
                Keys::PROPERTY_CHAIN_WEIGHTS,
                "Chain Weights",
                Keys::TYPE_FLOAT_LIST,
                Keys::TYPE_FLOAT,
            ),
            target(),
            float(Keys::PROPERTY_CLAMP_HORIZONTAL, "Horizontal Clamp", 90.0),
            float(Keys::PROPERTY_CLAMP_VERTICAL, "Vertical Clamp", 60.0),
            float(Keys::PROPERTY_SPEED, "Speed", 10.0),
        ],
        Keys::NODE_FOOT_PLACEMENT => vec![
            bone(Keys::PROPERTY_LEFT_FOOT_BONE, "Left Foot Bone"),
            bone(Keys::PROPERTY_RIGHT_FOOT_BONE, "Right Foot Bone"),
            required(
                Keys::PROPERTY_LEFT_IK_CHAIN,
                "Left Leg Chain",
                Keys::TYPE_TWO_BONE_CHAIN,
            ),
            required(
                Keys::PROPERTY_RIGHT_IK_CHAIN,
                "Right Leg Chain",
                Keys::TYPE_TWO_BONE_CHAIN,
            ),
            bone(Keys::PROPERTY_HIP_BONE, "Hip Bone"),
            float(Keys::PROPERTY_RAYCAST_HEIGHT, "Raycast Height", 1.5),
            float(Keys::PROPERTY_RAYCAST_DISTANCE, "Raycast Distance", 2.0),
            float(Keys::PROPERTY_FOOT_OFFSET, "Foot Offset", 0.05),
            float(
                Keys::PROPERTY_HIP_ADJUSTMENT_SPEED,
                "Hip Adjustment Speed",
                5.0,
            ),
            float(Keys::PROPERTY_MAX_CORRECTION, "Maximum Correction", 0.5),
        ],
        Keys::NODE_FULL_BODY_IK => vec![
            list(
                Keys::PROPERTY_EFFECTORS,
                "Effectors",
                Keys::TYPE_EFFECTOR_LIST,
                Keys::TYPE_EFFECTOR,
            ),
            list(
                Keys::PROPERTY_BONE_SETTINGS,
                "Bone Settings",
                Keys::TYPE_BONE_SETTING_LIST,
                Keys::TYPE_BONE_SETTING,
            ),
            integer(Keys::PROPERTY_ITERATIONS, "Iterations", 8),
            float(Keys::PROPERTY_MASS_MULTIPLIER, "Mass Multiplier", 1.0),
            value(
                Keys::PROPERTY_ALLOW_STRETCH,
                "Allow Stretch",
                Keys::TYPE_BOOL,
                GraphValue::Bool(false),
            ),
            float(Keys::PROPERTY_MAX_ANGLE, "Maximum Angle", 45.0),
            float(Keys::PROPERTY_OVER_RELAXATION, "Over Relaxation", 1.3),
            string(Keys::PROPERTY_ROOT_BEHAVIOR, "Root Behavior", "PrePull"),
        ],
        Keys::NODE_MOTION_MATCH => vec![
            required(
                Keys::PROPERTY_DATABASE,
                "Database",
                Keys::TYPE_MOTION_DATABASE,
            ),
            float(Keys::PROPERTY_POSE_WEIGHT, "Pose Weight", 1.0),
            float(Keys::PROPERTY_TRAJECTORY_WEIGHT, "Trajectory Weight", 1.0),
            integer(Keys::PROPERTY_QUERY_RATE, "Query Rate", 1),
            float(
                Keys::PROPERTY_INERTIALIZE_DURATION,
                "Inertialize Duration",
                0.15,
            ),
            float(Keys::PROPERTY_CHANGE_THRESHOLD, "Change Threshold", 0.1),
            value(
                Keys::PROPERTY_ASYNC_QUERIES,
                "Asynchronous Queries",
                Keys::TYPE_BOOL,
                GraphValue::Bool(false),
            ),
            optional(
                Keys::PROPERTY_DESIRED_VELOCITY_PARAM,
                "Desired Velocity Parameter",
                Keys::TYPE_VEC3_PARAMETER,
            ),
            optional(
                Keys::PROPERTY_DESIRED_FACING_PARAM,
                "Desired Facing Parameter",
                Keys::TYPE_VEC3_PARAMETER,
            ),
            float(
                Keys::PROPERTY_STEERING_HALF_LIFE,
                "Steering Half-Life",
                0.35,
            ),
        ],
        Keys::NODE_MONTAGE_SLOT => vec![
            required(Keys::PROPERTY_SLOT_NAME, "Slot Name", Keys::TYPE_STRING),
            mask(),
        ],
        Keys::NODE_REST_POSE | Keys::NODE_OUTPUT => Vec::new(),
        _ => unreachable!("the animation node catalogue only requests known properties"),
    }
}

fn property(
    key: &str,
    title: &str,
    value_type: &str,
    default_value: Option<GraphValue>,
    required: bool,
) -> PropertyDescriptor {
    PropertyDescriptor {
        reference: descriptor(key).expect("static animation property descriptor"),
        display_name: title.into(),
        value_type: descriptor(value_type).expect("static animation property type"),
        default_value,
        required,
        choices: Vec::new(),
        blank: None,
        element: None,
    }
}

fn required(key: &str, title: &str, value_type: &str) -> PropertyDescriptor {
    property(key, title, value_type, None, true)
}

fn optional(key: &str, title: &str, value_type: &str) -> PropertyDescriptor {
    property(key, title, value_type, None, false)
}

fn value(key: &str, title: &str, value_type: &str, default: GraphValue) -> PropertyDescriptor {
    property(key, title, value_type, Some(default), false)
}

fn float(key: &str, title: &str, default: f64) -> PropertyDescriptor {
    value(key, title, Keys::TYPE_FLOAT, GraphValue::F64(default))
}

fn integer(key: &str, title: &str, default: i64) -> PropertyDescriptor {
    value(key, title, Keys::TYPE_INT, GraphValue::I64(default))
}

fn string(key: &str, title: &str, default: &str) -> PropertyDescriptor {
    value(
        key,
        title,
        Keys::TYPE_STRING,
        GraphValue::String(default.into()),
    )
}

/// An optional list that defaults to empty; `list_type` names the property's
/// type and `element_type` the type of each element.
fn list(key: &str, title: &str, list_type: &str, element_type: &str) -> PropertyDescriptor {
    let empty = GraphValue::List(GraphListValue {
        element_type: descriptor(element_type).expect("static animation list element type"),
        values: Vec::new(),
    });
    value(key, title, list_type, empty)
}

fn bone(key: &str, title: &str) -> PropertyDescriptor {
    required(key, title, Keys::TYPE_BONE)
}

fn bone_chain() -> PropertyDescriptor {
    list(
        Keys::PROPERTY_BONE_CHAIN,
        "Bone Chain",
        Keys::TYPE_BONE_LIST,
        Keys::TYPE_BONE,
    )
}

fn mask() -> PropertyDescriptor {
    list(
        Keys::PROPERTY_MASK_WEIGHTS,
        "Bone Mask",
        Keys::TYPE_FLOAT_LIST,
        Keys::TYPE_FLOAT,
    )
}

fn alpha() -> PropertyDescriptor {
    required(
        Keys::PROPERTY_ALPHA_PARAM,
        "Alpha Parameter",
        Keys::TYPE_FLOAT_PARAMETER,
    )
}

fn target() -> PropertyDescriptor {
    required(
        Keys::PROPERTY_TARGET_PARAM,
        "Target Parameter",
        Keys::TYPE_VEC3_PARAMETER,
    )
}

fn weight() -> PropertyDescriptor {
    required(
        Keys::PROPERTY_BLEND_WEIGHT,
        "Weight Parameter",
        Keys::TYPE_FLOAT_PARAMETER,
    )
}
