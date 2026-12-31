use crate::graph_authoring::ShaderGraphDescriptorKeys as Keys;
use crate::graph_compiler::{NodeKind, PortType};

use super::nodes::{NodePlan, fixed};

/// Plans a UV transform, noise, pattern or signed-distance shape node, or
/// returns `None` for any other kind.
pub(super) fn plan_node(key: &str) -> Option<NodePlan> {
    let (kind, category) = match key {
        Keys::NODE_TILING_OFFSET => (NodeKind::TilingOffset, fixed(&[PortType::Vec2; 3], PortType::Vec2)),
        Keys::NODE_ROTATE => (
            NodeKind::Rotate,
            fixed(&[PortType::Vec2, PortType::Vec2, PortType::Float], PortType::Vec2),
        ),
        Keys::NODE_POLAR => (NodeKind::Polar, fixed(&[PortType::Vec2], PortType::Vec2)),
        Keys::NODE_SPHERIZE => (
            NodeKind::Spherize,
            fixed(&[PortType::Vec2, PortType::Float], PortType::Vec2),
        ),
        Keys::NODE_FLIPBOOK => (
            NodeKind::Flipbook,
            fixed(
                &[PortType::Vec2, PortType::Float, PortType::Float, PortType::Float],
                PortType::Vec2,
            ),
        ),
        Keys::NODE_NOISE_PERLIN => (
            NodeKind::NoisePerlin,
            fixed(&[PortType::Vec2, PortType::Float], PortType::Float),
        ),
        Keys::NODE_NOISE_SIMPLEX => (
            NodeKind::NoiseSimplex,
            fixed(&[PortType::Vec2, PortType::Float], PortType::Float),
        ),
        Keys::NODE_NOISE_VALUE => (
            NodeKind::NoiseValue,
            fixed(&[PortType::Vec2, PortType::Float], PortType::Float),
        ),
        Keys::NODE_NOISE_VORONOI => (
            NodeKind::NoiseVoronoi,
            fixed(&[PortType::Vec2, PortType::Float], PortType::Float),
        ),
        Keys::NODE_CHECKERBOARD => (
            NodeKind::Checkerboard,
            fixed(&[PortType::Vec2, PortType::Float], PortType::Float),
        ),
        Keys::NODE_SHAPE_CIRCLE => (
            NodeKind::ShapeCircle,
            fixed(&[PortType::Vec2, PortType::Vec2, PortType::Float], PortType::Float),
        ),
        Keys::NODE_SHAPE_RECT => (
            NodeKind::ShapeRect,
            fixed(&[PortType::Vec2, PortType::Vec2, PortType::Vec2], PortType::Float),
        ),
        Keys::NODE_SHAPE_ROUNDED_RECT => (
            NodeKind::ShapeRoundedRect,
            fixed(
                &[PortType::Vec2, PortType::Vec2, PortType::Vec2, PortType::Float],
                PortType::Float,
            ),
        ),
        Keys::NODE_SHAPE_POLYGON => (
            NodeKind::ShapePolygon,
            fixed(
                &[PortType::Vec2, PortType::Vec2, PortType::Float, PortType::Float],
                PortType::Float,
            ),
        ),
        _ => return None,
    };
    Some(NodePlan {
        kind,
        category,
        master: None,
    })
}
