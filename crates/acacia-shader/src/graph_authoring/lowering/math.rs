use crate::graph_authoring::ShaderGraphDescriptorKeys as Keys;
use crate::graph_compiler::{NodeKind, PortType};

use super::nodes::{NodePlan, fixed};

/// Plans an arithmetic, scalar math, logic or vector math node, or returns
/// `None` for any other kind.
pub(super) fn plan_node(key: &str) -> Option<NodePlan> {
    let (kind, category) = match key {
        Keys::NODE_ADD => (NodeKind::Add, fixed(&[PortType::Float; 2], PortType::Float)),
        Keys::NODE_SUBTRACT => (NodeKind::Subtract, fixed(&[PortType::Float; 2], PortType::Float)),
        Keys::NODE_MULTIPLY => (NodeKind::Multiply, fixed(&[PortType::Float; 2], PortType::Float)),
        Keys::NODE_DIVIDE => (NodeKind::Divide, fixed(&[PortType::Float; 2], PortType::Float)),
        Keys::NODE_POWER => (NodeKind::Power, fixed(&[PortType::Float; 2], PortType::Float)),
        Keys::NODE_MIN => (NodeKind::Min, fixed(&[PortType::Float; 2], PortType::Float)),
        Keys::NODE_MAX => (NodeKind::Max, fixed(&[PortType::Float; 2], PortType::Float)),
        Keys::NODE_STEP => (NodeKind::Step, fixed(&[PortType::Float; 2], PortType::Float)),
        Keys::NODE_ATAN2 => (NodeKind::ATan2, fixed(&[PortType::Float; 2], PortType::Float)),
        Keys::NODE_SQRT => (NodeKind::Sqrt, fixed(&[PortType::Float; 1], PortType::Float)),
        Keys::NODE_ABS => (NodeKind::Abs, fixed(&[PortType::Float; 1], PortType::Float)),
        Keys::NODE_NEGATE => (NodeKind::Negate, fixed(&[PortType::Float; 1], PortType::Float)),
        Keys::NODE_ONE_MINUS => (NodeKind::OneMinus, fixed(&[PortType::Float; 1], PortType::Float)),
        Keys::NODE_SATURATE => (NodeKind::Saturate, fixed(&[PortType::Float; 1], PortType::Float)),
        Keys::NODE_SIN => (NodeKind::Sin, fixed(&[PortType::Float; 1], PortType::Float)),
        Keys::NODE_COS => (NodeKind::Cos, fixed(&[PortType::Float; 1], PortType::Float)),
        Keys::NODE_TAN => (NodeKind::Tan, fixed(&[PortType::Float; 1], PortType::Float)),
        Keys::NODE_ASIN => (NodeKind::ASin, fixed(&[PortType::Float; 1], PortType::Float)),
        Keys::NODE_ACOS => (NodeKind::ACos, fixed(&[PortType::Float; 1], PortType::Float)),
        Keys::NODE_LERP => (NodeKind::Lerp, fixed(&[PortType::Float; 3], PortType::Float)),
        Keys::NODE_CLAMP => (NodeKind::Clamp, fixed(&[PortType::Float; 3], PortType::Float)),
        Keys::NODE_SMOOTH_STEP => (NodeKind::SmoothStep, fixed(&[PortType::Float; 3], PortType::Float)),
        Keys::NODE_REMAP => (NodeKind::Remap, fixed(&[PortType::Float; 5], PortType::Float)),
        Keys::NODE_BRANCH => (
            NodeKind::Branch,
            fixed(&[PortType::Bool, PortType::Float, PortType::Float], PortType::Float),
        ),
        Keys::NODE_DOT => (NodeKind::Dot, fixed(&[PortType::Vec3; 2], PortType::Float)),
        Keys::NODE_CROSS => (NodeKind::Cross, fixed(&[PortType::Vec3; 2], PortType::Vec3)),
        Keys::NODE_NORMALIZE => (NodeKind::Normalize, fixed(&[PortType::Vec3], PortType::Vec3)),
        Keys::NODE_LENGTH => (NodeKind::Length, fixed(&[PortType::Vec3], PortType::Float)),
        Keys::NODE_DISTANCE => (NodeKind::Distance, fixed(&[PortType::Vec3; 2], PortType::Float)),
        Keys::NODE_REFLECT => (NodeKind::Reflect, fixed(&[PortType::Vec3; 2], PortType::Vec3)),
        Keys::NODE_REFRACT => (
            NodeKind::Refract,
            fixed(&[PortType::Vec3, PortType::Vec3, PortType::Float], PortType::Vec3),
        ),
        _ => return None,
    };
    Some(NodePlan {
        kind,
        category,
        master: None,
    })
}
