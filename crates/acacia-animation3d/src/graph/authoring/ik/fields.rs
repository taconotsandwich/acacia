//! The fields each inverse kinematics kind has, and what each one takes.

use super::super::keys::AnimationGraphDescriptorKeys as Keys;

#[derive(Clone, Copy)]
pub(super) enum Spec {
    Bone,
    Variable(&'static str),
    OptionalVariable(&'static str),
    Number(f64),
    Integer(u64, u64),
    Toggle(bool),
    Choice(&'static [&'static str]),
    Vector,
    Bones,
    /// Exactly three bones, root to tip.
    Chain,
    Numbers,
    Records(&'static Record),
    Limit,
}

#[derive(Clone, Copy)]
pub(super) struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub spec: Spec,
}

pub(super) struct Record {
    pub element_type: &'static str,
    pub item: &'static str,
    pub fields: &'static [Field],
}

const fn field(key: &'static str, label: &'static str, spec: Spec) -> Field {
    Field { key, label, spec }
}

const VEC3: Spec = Spec::Variable(Keys::TYPE_VEC3);
const FLOAT: Spec = Spec::Variable(Keys::TYPE_FLOAT);
const U8_MAX: u64 = u8::MAX as u64;
pub(super) const U16_MAX: u64 = u16::MAX as u64;

static EFFECTOR: Record = Record {
    element_type: Keys::TYPE_EFFECTOR,
    item: "Effector",
    fields: &[
        field("bone_index", "Bone", Spec::Bone),
        field("target_position_param", "Position Target", VEC3),
        field("target_rotation_param", "Rotation Target", VEC3),
        field("position_alpha", "Position Alpha", Spec::Number(1.0)),
        field("rotation_alpha", "Rotation Alpha", Spec::Number(0.0)),
        field("strength", "Strength", Spec::Number(1.0)),
        field("chain_depth", "Chain Depth", Spec::Integer(2, U16_MAX)),
    ],
};

static BONE_SETTING: Record = Record {
    element_type: Keys::TYPE_BONE_SETTING,
    item: "Bone Setting",
    fields: &[
        field("bone_index", "Bone", Spec::Bone),
        field(
            "rotation_stiffness",
            "Rotation Stiffness",
            Spec::Number(0.0),
        ),
        field(
            "position_stiffness",
            "Position Stiffness",
            Spec::Number(0.0),
        ),
        field("preferred_angles", "Preferred Angles", Spec::Vector),
        field(
            "use_preferred_angles",
            "Use Preferred Angles",
            Spec::Toggle(false),
        ),
        field("x_limit", "X Limit", Spec::Limit),
        field("y_limit", "Y Limit", Spec::Limit),
        field("z_limit", "Z Limit", Spec::Limit),
    ],
};

/// The fields lowering reads for `kind`, with the defaults it assumes.
pub(super) fn fields(kind: &str) -> &'static [Field] {
    const TWO_BONE: &[Field] = &[
        field(Keys::PROPERTY_ROOT_BONE, "Root Bone", Spec::Bone),
        field(Keys::PROPERTY_MID_BONE, "Mid Bone", Spec::Bone),
        field(Keys::PROPERTY_TIP_BONE, "Tip Bone", Spec::Bone),
        field(Keys::PROPERTY_TARGET_PARAM, "Target", VEC3),
        field(Keys::PROPERTY_POLE_PARAM, "Pole", VEC3),
        field(Keys::PROPERTY_BLEND_WEIGHT, "Weight", FLOAT),
    ];
    const CHAIN: &[Field] = &[
        field(Keys::PROPERTY_BONE_CHAIN, "Bone Chain", Spec::Bones),
        field(Keys::PROPERTY_TARGET_PARAM, "Target", VEC3),
        field(
            Keys::PROPERTY_POLE_PARAM,
            "Pole",
            Spec::OptionalVariable(Keys::TYPE_VEC3),
        ),
        field(Keys::PROPERTY_BLEND_WEIGHT, "Weight", FLOAT),
        field(
            Keys::PROPERTY_SOLVER,
            "Solver",
            Spec::Choice(&["FABRIK", "CCD"]),
        ),
        field(
            Keys::PROPERTY_MAX_ITERATIONS,
            "Maximum Iterations",
            Spec::Integer(10, U8_MAX),
        ),
        field(
            Keys::PROPERTY_CONVERGENCE_THRESHOLD,
            "Convergence Threshold",
            Spec::Number(0.001),
        ),
        field(
            Keys::PROPERTY_SOFT_REACH,
            "Soft Reach Fraction",
            Spec::Number(0.0),
        ),
    ];
    const LOOK_AT: &[Field] = &[
        field(Keys::PROPERTY_BONE_CHAIN, "Bone Chain", Spec::Bones),
        field(Keys::PROPERTY_CHAIN_WEIGHTS, "Chain Weights", Spec::Numbers),
        field(Keys::PROPERTY_TARGET_PARAM, "Target", VEC3),
        field(
            Keys::PROPERTY_CLAMP_HORIZONTAL,
            "Horizontal Clamp",
            Spec::Number(90.0),
        ),
        field(
            Keys::PROPERTY_CLAMP_VERTICAL,
            "Vertical Clamp",
            Spec::Number(60.0),
        ),
        field(Keys::PROPERTY_SPEED, "Speed", Spec::Number(10.0)),
    ];
    const FOOT: &[Field] = &[
        field(Keys::PROPERTY_LEFT_FOOT_BONE, "Left Foot Bone", Spec::Bone),
        field(Keys::PROPERTY_LEFT_IK_CHAIN, "Left Leg Chain", Spec::Chain),
        field(
            Keys::PROPERTY_RIGHT_FOOT_BONE,
            "Right Foot Bone",
            Spec::Bone,
        ),
        field(
            Keys::PROPERTY_RIGHT_IK_CHAIN,
            "Right Leg Chain",
            Spec::Chain,
        ),
        field(Keys::PROPERTY_HIP_BONE, "Hip Bone", Spec::Bone),
        field(
            Keys::PROPERTY_RAYCAST_HEIGHT,
            "Raycast Height",
            Spec::Number(1.5),
        ),
        field(
            Keys::PROPERTY_RAYCAST_DISTANCE,
            "Raycast Distance",
            Spec::Number(2.0),
        ),
        field(
            Keys::PROPERTY_FOOT_OFFSET,
            "Foot Offset",
            Spec::Number(0.05),
        ),
        field(
            Keys::PROPERTY_HIP_ADJUSTMENT_SPEED,
            "Hip Adjustment Speed",
            Spec::Number(5.0),
        ),
        field(
            Keys::PROPERTY_MAX_CORRECTION,
            "Maximum Correction",
            Spec::Number(0.5),
        ),
    ];
    const FULL_BODY: &[Field] = &[
        field(
            Keys::PROPERTY_EFFECTORS,
            "Effectors",
            Spec::Records(&EFFECTOR),
        ),
        field(
            Keys::PROPERTY_BONE_SETTINGS,
            "Bone Settings",
            Spec::Records(&BONE_SETTING),
        ),
        field(
            Keys::PROPERTY_ITERATIONS,
            "Iterations",
            Spec::Integer(8, U8_MAX),
        ),
        field(
            Keys::PROPERTY_MASS_MULTIPLIER,
            "Mass Multiplier",
            Spec::Number(1.0),
        ),
        field(
            Keys::PROPERTY_ALLOW_STRETCH,
            "Allow Stretch",
            Spec::Toggle(false),
        ),
        field(
            Keys::PROPERTY_MAX_ANGLE,
            "Maximum Angle",
            Spec::Number(45.0),
        ),
        field(
            Keys::PROPERTY_OVER_RELAXATION,
            "Over Relaxation",
            Spec::Number(1.3),
        ),
        field(
            Keys::PROPERTY_ROOT_BEHAVIOR,
            "Root Behavior",
            Spec::Choice(&["PrePull", "Pinned", "Free"]),
        ),
    ];
    match kind {
        Keys::NODE_IK_TWO_BONE => TWO_BONE,
        Keys::NODE_IK_CHAIN => CHAIN,
        Keys::NODE_LOOK_AT => LOOK_AT,
        Keys::NODE_FOOT_PLACEMENT => FOOT,
        Keys::NODE_FULL_BODY_IK => FULL_BODY,
        _ => &[],
    }
}
