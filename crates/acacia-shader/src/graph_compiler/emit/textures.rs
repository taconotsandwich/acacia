use crate::graph_compiler::CompileError;
use crate::graph_compiler::ir::{NodeId, NodeKind, PortType};

use super::EmitCtx;

use PortType::*;

impl EmitCtx<'_> {
    /// Emit a node that samples a texture or reads its size. `emit_node`
    /// routes only those kinds here.
    pub(super) fn emit_texture(&mut self, id: NodeId, kind: &NodeKind) -> Result<(String, PortType), CompileError> {
        match kind {
            NodeKind::Sample2D | NodeKind::Sample2DLod | NodeKind::Sample2DGradient | NodeKind::Sample2DBias => {
                let tex = self.texture(id, Texture2D)?;
                let uv = self.req_coerced(id, 1, Vec2)?;
                let (function, args) = match kind {
                    NodeKind::Sample2DLod => ("textureSampleLevel", format!(", {}", self.req_coerced(id, 2, Float)?)),
                    NodeKind::Sample2DGradient => (
                        "textureSampleGrad",
                        format!(
                            ", {}, {}",
                            self.req_coerced(id, 2, Vec2)?,
                            self.req_coerced(id, 3, Vec2)?
                        ),
                    ),
                    NodeKind::Sample2DBias => ("textureSampleBias", format!(", {}", self.req_coerced(id, 2, Float)?)),
                    _ => ("textureSample", String::new()),
                };
                Ok((format!("{function}({tex}_texture, {tex}_sampler, {uv}{args})"), Vec4))
            }
            NodeKind::SampleCube => {
                let tex = self.texture(id, TextureCube)?;
                let dir = self.req_coerced(id, 1, Vec3)?;
                Ok((format!("textureSample({tex}_texture, {tex}_sampler, {dir})"), Vec4))
            }
            NodeKind::SampleArray => {
                let tex = self.texture(id, Texture2DArray)?;
                let uv = self.req_coerced(id, 1, Vec2)?;
                let layer = self.req_coerced(id, 2, Float)?;
                Ok((
                    format!("textureSample({tex}_texture, {tex}_sampler, {uv}, i32({layer}))"),
                    Vec4,
                ))
            }
            NodeKind::SampleRamp => {
                let tex = self.texture(id, Texture2D)?;
                let t = self.req_coerced(id, 1, Float)?;
                Ok((
                    format!("textureSample({tex}_texture, {tex}_sampler, vec2<f32>({t}, 0.5))"),
                    Vec4,
                ))
            }
            NodeKind::TextureSize => {
                let tex = self.texture(id, Texture2D)?;
                Ok((format!("vec2<f32>(textureDimensions({tex}_texture))"), Vec2))
            }
            _ => unreachable!("emit_node routes only texture nodes to emit_texture"),
        }
    }

    /// The binding base name of the texture on input 0, which must be of
    /// type `expected`.
    fn texture(&self, id: NodeId, expected: PortType) -> Result<String, CompileError> {
        let (tex, tex_ty) = self.req(id, 0)?;
        if tex_ty != expected {
            return Err(CompileError::IncompatibleTypes {
                from: tex_ty,
                to: expected,
            });
        }
        Ok(tex)
    }
}
