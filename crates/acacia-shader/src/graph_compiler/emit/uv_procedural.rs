use crate::graph_compiler::CompileError;
use crate::graph_compiler::ir::{NodeId, NodeKind, PortType};

use super::EmitCtx;

use PortType::*;

impl EmitCtx<'_> {
    /// Emit a UV transform, noise, pattern or signed-distance shape node.
    /// `emit_node` routes only those kinds here.
    pub(super) fn emit_uv_procedural(
        &mut self,
        id: NodeId,
        kind: &NodeKind,
    ) -> Result<(String, PortType), CompileError> {
        match kind {
            NodeKind::TilingOffset => {
                let uv = self.req_coerced(id, 0, Vec2)?;
                let tiling = self.req_coerced(id, 1, Vec2)?;
                let offset = self.req_coerced(id, 2, Vec2)?;
                Ok((format!("(({uv}) * ({tiling}) + ({offset}))"), Vec2))
            }
            NodeKind::Rotate => self.helper_call(id, "sg_rotate_uv", &[Vec2, Vec2, Float], Vec2),
            NodeKind::Polar => self.helper_call(id, "sg_polar", &[Vec2], Vec2),
            NodeKind::Spherize => self.helper_call(id, "sg_spherize", &[Vec2, Float], Vec2),
            NodeKind::Flipbook => self.helper_call(id, "sg_flipbook", &[Vec2, Float, Float, Float], Vec2),
            NodeKind::NoisePerlin => self.noise(id, "perlin_noise"),
            NodeKind::NoiseSimplex => self.noise(id, "simplex_noise"),
            NodeKind::NoiseValue => self.noise(id, "value_noise"),
            NodeKind::NoiseVoronoi => self.noise(id, "voronoi_noise"),
            NodeKind::Checkerboard => self.helper_call(id, "sg_checker", &[Vec2, Float], Float),
            NodeKind::ShapeCircle => self.helper_call(id, "sg_sd_circle", &[Vec2, Vec2, Float], Float),
            NodeKind::ShapeRect => self.helper_call(id, "sg_sd_rect", &[Vec2, Vec2, Vec2], Float),
            NodeKind::ShapeRoundedRect => self.helper_call(id, "sg_sd_rounded_rect", &[Vec2, Vec2, Vec2, Float], Float),
            NodeKind::ShapePolygon => self.helper_call(id, "sg_sd_polygon", &[Vec2, Vec2, Float, Float], Float),
            _ => unreachable!("emit_node routes only UV and procedural nodes to emit_uv_procedural"),
        }
    }

    /// `helper(inputs...)`: a call to the built-in `helper` with each input
    /// coerced to its type, in port order.
    fn helper_call(
        &mut self,
        id: NodeId,
        helper: &'static str,
        inputs: &[PortType],
        output: PortType,
    ) -> Result<(String, PortType), CompileError> {
        self.helpers.insert(helper);
        let mut args = Vec::with_capacity(inputs.len());
        for (port, &ty) in (0u32..).zip(inputs) {
            args.push(self.req_coerced(id, port, ty)?);
        }
        Ok((format!("{helper}({})", args.join(", ")), output))
    }

    /// A noise `helper` sampled at the UV on input 0 scaled by input 1.
    fn noise(&mut self, id: NodeId, helper: &'static str) -> Result<(String, PortType), CompileError> {
        self.helpers.insert(helper);
        let uv = self.req_coerced(id, 0, Vec2)?;
        let scale = self.req_coerced(id, 1, Float)?;
        Ok((format!("{helper}(({uv}) * ({scale}))"), Float))
    }
}
