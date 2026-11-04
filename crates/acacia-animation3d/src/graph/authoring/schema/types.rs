use acacia_graph::{GraphTypeDescriptor, descriptor};

use super::super::keys::AnimationGraphDescriptorKeys as Keys;

/// Every type the schema names: port and variable types, property value
/// types, and the element types of property lists.
pub(super) fn types() -> Vec<GraphTypeDescriptor> {
    [
        (Keys::TYPE_POSE, "Pose"),
        (Keys::TYPE_FLOAT, "Float"),
        (Keys::TYPE_BOOL, "Bool"),
        (Keys::TYPE_INT, "Int"),
        (Keys::TYPE_TRIGGER, "Trigger"),
        (Keys::TYPE_VEC3, "Vector3"),
        (Keys::TYPE_STRING, "String"),
        (Keys::TYPE_BONE, "Bone"),
        (Keys::TYPE_TWO_BONE_CHAIN, "Two Bone Chain"),
        (Keys::TYPE_FLOAT_PARAMETER, "Float Parameter"),
        (Keys::TYPE_INT_PARAMETER, "Int Parameter"),
        (Keys::TYPE_VEC3_PARAMETER, "Vector3 Parameter"),
        (Keys::TYPE_SKELETON, "Skeleton"),
        (Keys::TYPE_RANGE, "Range"),
        (Keys::TYPE_AXIS_LIMIT, "Axis Limit"),
        (Keys::TYPE_CLIP, "Animation Clip"),
        (Keys::TYPE_RETARGET_MAP, "Retarget Map"),
        (Keys::TYPE_MIRROR_MAP, "Mirror Map"),
        (Keys::TYPE_MOTION_DATABASE, "Motion Database"),
        (Keys::TYPE_BLEND_ENTRY_1D, "Blend Entry 1D"),
        (Keys::TYPE_BLEND_ENTRY_2D, "Blend Entry 2D"),
        (Keys::TYPE_STATE, "State"),
        (Keys::TYPE_EFFECTOR, "Effector"),
        (Keys::TYPE_BONE_SETTING, "Bone Setting"),
        (Keys::TYPE_FLOAT_LIST, "Float List"),
        (Keys::TYPE_BONE_LIST, "Bone List"),
        (Keys::TYPE_BLEND_ENTRY_1D_LIST, "Blend Entry 1D List"),
        (Keys::TYPE_BLEND_ENTRY_2D_LIST, "Blend Entry 2D List"),
        (Keys::TYPE_STATE_LIST, "State List"),
        (Keys::TYPE_EFFECTOR_LIST, "Effector List"),
        (Keys::TYPE_BONE_SETTING_LIST, "Bone Setting List"),
    ]
    .into_iter()
    .map(|(key, display_name)| GraphTypeDescriptor {
        reference: descriptor(key).expect("static animation type descriptor"),
        display_name: display_name.into(),
        color: None,
        variable_type: match key {
            Keys::TYPE_FLOAT_PARAMETER => Some(Keys::TYPE_FLOAT),
            Keys::TYPE_INT_PARAMETER => Some(Keys::TYPE_INT),
            Keys::TYPE_VEC3_PARAMETER => Some(Keys::TYPE_VEC3),
            _ => None,
        }
        .map(|data_type| descriptor(data_type).expect("static animation variable type")),
    })
    .collect()
}
