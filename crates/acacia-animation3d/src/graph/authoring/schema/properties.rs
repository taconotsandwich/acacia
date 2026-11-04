use std::collections::BTreeMap;

use acacia_core::AssetId;
use acacia_graph::{
    GraphAssetValue, GraphListValue, GraphMapValue, GraphValue, PropertyDescriptor, VariableId,
    descriptor,
};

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
            range(Keys::PROPERTY_RANGE_X, "Parameter Range"),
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
            range(Keys::PROPERTY_RANGE_X, "X Range"),
            range(Keys::PROPERTY_RANGE_Y, "Y Range"),
            list(
                Keys::PROPERTY_ENTRIES,
                "Entries",
                Keys::TYPE_BLEND_ENTRY_2D_LIST,
                Keys::TYPE_BLEND_ENTRY_2D,
            ),
        ],
        Keys::NODE_PLAYBACK_CHANNEL => {
            vec![required(
                Keys::PROPERTY_STATES,
                "States",
                Keys::TYPE_STATE_LIST,
            )]
        }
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
        blank: default_value.is_none().then(|| blank(value_type)).flatten(),
        default_value,
        required,
        choices: Vec::new(),
        element: element(value_type),
        choice_source: None,
    }
}

/// The value a field of `value_type` edits from while its property is unset.
/// Nil references read as unset everywhere, so a blank is never a value.
fn blank(value_type: &str) -> Option<GraphValue> {
    Some(match value_type {
        Keys::TYPE_CLIP
        | Keys::TYPE_RETARGET_MAP
        | Keys::TYPE_MIRROR_MAP
        | Keys::TYPE_MOTION_DATABASE
        | Keys::TYPE_SKELETON => nil_asset(value_type),
        Keys::TYPE_FLOAT_PARAMETER | Keys::TYPE_INT_PARAMETER | Keys::TYPE_VEC3_PARAMETER => {
            nil_variable()
        }
        Keys::TYPE_STRING => GraphValue::String(String::new()),
        Keys::TYPE_BONE => GraphValue::U64(0),
        Keys::TYPE_TWO_BONE_CHAIN => empty_list(Keys::TYPE_BONE),
        Keys::TYPE_STATE_LIST => empty_list(Keys::TYPE_STATE),
        _ => return None,
    })
}

fn empty_list(element_type: &str) -> GraphValue {
    GraphValue::List(GraphListValue {
        element_type: descriptor(element_type).expect("static animation element type"),
        values: Vec::new(),
    })
}

/// The element an insert adds to a list of `list_type`.
fn element(list_type: &str) -> Option<GraphValue> {
    Some(match list_type {
        Keys::TYPE_STATE_LIST => map(
            Keys::TYPE_STATE,
            [
                ("name", GraphValue::String(String::new())),
                ("tags", empty_list(Keys::TYPE_STRING)),
            ],
        ),
        Keys::TYPE_FLOAT_LIST => GraphValue::F64(1.0),
        Keys::TYPE_BONE_LIST | Keys::TYPE_TWO_BONE_CHAIN => GraphValue::U64(0),
        Keys::TYPE_BLEND_ENTRY_1D_LIST => {
            blend_entry(Keys::TYPE_BLEND_ENTRY_1D, GraphValue::F64(0.0))
        }
        Keys::TYPE_BLEND_ENTRY_2D_LIST => {
            blend_entry(Keys::TYPE_BLEND_ENTRY_2D, GraphValue::Vec2([0.0, 0.0]))
        }
        Keys::TYPE_EFFECTOR_LIST => map(
            Keys::TYPE_EFFECTOR,
            [
                ("bone_index", GraphValue::U64(0)),
                ("target_position_param", nil_variable()),
                ("target_rotation_param", nil_variable()),
                ("position_alpha", GraphValue::F64(1.0)),
                ("rotation_alpha", GraphValue::F64(1.0)),
                ("strength", GraphValue::F64(1.0)),
                ("chain_depth", GraphValue::U64(0)),
            ],
        ),
        Keys::TYPE_BONE_SETTING_LIST => map(
            Keys::TYPE_BONE_SETTING,
            [
                ("bone_index", GraphValue::U64(0)),
                ("rotation_stiffness", GraphValue::F64(0.0)),
                ("position_stiffness", GraphValue::F64(0.0)),
                ("preferred_angles", GraphValue::Vec3([0.0, 0.0, 0.0])),
                ("use_preferred_angles", GraphValue::Bool(false)),
                ("x_limit", free_axis()),
                ("y_limit", free_axis()),
                ("z_limit", free_axis()),
            ],
        ),
        _ => return None,
    })
}

fn blend_entry(entry_type: &str, position: GraphValue) -> GraphValue {
    map(
        entry_type,
        [
            ("position", position),
            ("clip", nil_asset(Keys::TYPE_CLIP)),
            ("retarget_map", nil_asset(Keys::TYPE_RETARGET_MAP)),
        ],
    )
}

fn free_axis() -> GraphValue {
    map(
        Keys::TYPE_AXIS_LIMIT,
        [
            ("kind", GraphValue::String("free".into())),
            ("min", GraphValue::F64(0.0)),
            ("max", GraphValue::F64(0.0)),
        ],
    )
}

fn map<const N: usize>(value_type: &str, fields: [(&str, GraphValue); N]) -> GraphValue {
    GraphValue::Map(GraphMapValue {
        value_type: descriptor(value_type).expect("static animation map type"),
        values: fields
            .into_iter()
            .map(|(field, value)| (field.to_string(), value))
            .collect::<BTreeMap<_, _>>(),
    })
}

fn nil_asset(asset_type: &str) -> GraphValue {
    GraphValue::Asset(GraphAssetValue {
        asset: AssetId::NIL,
        expected: Some(descriptor(asset_type).expect("static animation asset type")),
    })
}

fn nil_variable() -> GraphValue {
    GraphValue::Variable(VariableId::NIL)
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

/// The span of one blend space axis, as a `[min, max]` pair.
fn range(key: &str, title: &str) -> PropertyDescriptor {
    value(
        key,
        title,
        Keys::TYPE_RANGE,
        GraphValue::Vec2(Keys::RANGE_DEFAULT),
    )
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
