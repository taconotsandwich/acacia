use super::{EmitCtx, EmittedExpr, vec4_literal, wgsl_f32};
use crate::graph_compiler::CompileError;
use crate::graph_compiler::ir::{NodeIR, NodeKind, PortType};
use crate::graph_compiler::types::unify;
use crate::graph_compiler::validate::validate_mask;

use PortType::*;

impl<'g> EmitCtx<'g> {
    /// Emit a single value node (or, for `Split`, several) and register its
    /// output value(s).
    pub(super) fn emit_node(&mut self, node: &NodeIR) -> Result<(), CompileError> {
        let id = node.id;

        // `Split` produces four outputs and is handled inline; everything else
        // produces a single value `(expr, ty)`.
        let single: Option<(String, PortType)> = match &node.kind {
            // -- constants --
            NodeKind::ConstFloat(v) => Some((wgsl_f32(*v), Float)),
            NodeKind::ConstVec2(v) => Some((format!("vec2<f32>({}, {})", wgsl_f32(v[0]), wgsl_f32(v[1])), Vec2)),
            NodeKind::ConstVec3(v) => Some((
                format!("vec3<f32>({}, {}, {})", wgsl_f32(v[0]), wgsl_f32(v[1]), wgsl_f32(v[2])),
                Vec3,
            )),
            NodeKind::ConstVec4(v) => Some((vec4_literal(v), Vec4)),
            NodeKind::ConstColor(v) => Some((vec4_literal(v), Color)),
            NodeKind::ConstInt(v) => Some((format!("i32({v})"), Int)),
            NodeKind::ConstUInt(v) => Some((format!("{v}u"), UInt)),
            NodeKind::ConstBool(v) => Some((format!("{}u", u32::from(*v)), Bool)),

            // -- binary math --
            NodeKind::Add => Some(self.bin_op(id, "+")?),
            NodeKind::Subtract => Some(self.bin_op(id, "-")?),
            NodeKind::Multiply => Some(self.bin_op(id, "*")?),
            NodeKind::Divide => Some(self.bin_op(id, "/")?),
            NodeKind::Power => Some(self.bin_call(id, "pow")?),
            NodeKind::Min => Some(self.bin_call(id, "min")?),
            NodeKind::Max => Some(self.bin_call(id, "max")?),
            NodeKind::Step => Some(self.bin_call(id, "step")?),
            NodeKind::ATan2 => Some(self.bin_call(id, "atan2")?),

            // -- unary math --
            NodeKind::Sqrt => Some(self.unary_call(id, "sqrt")?),
            NodeKind::Abs => Some(self.unary_call(id, "abs")?),
            NodeKind::Saturate => Some(self.unary_call(id, "saturate")?),
            NodeKind::Sin => Some(self.unary_call(id, "sin")?),
            NodeKind::Cos => Some(self.unary_call(id, "cos")?),
            NodeKind::Tan => Some(self.unary_call(id, "tan")?),
            NodeKind::ASin => Some(self.unary_call(id, "asin")?),
            NodeKind::ACos => Some(self.unary_call(id, "acos")?),
            NodeKind::Normalize => Some(self.unary_call(id, "normalize")?),
            NodeKind::Negate => {
                let (x, t) = self.req(id, 0)?;
                Some((format!("-({x})"), t))
            }
            NodeKind::OneMinus => {
                let (x, t) = self.req(id, 0)?;
                let one = self.coerce("1.0", Float, t)?;
                Some((format!("({one} - {x})"), t))
            }

            // -- ternary math --
            NodeKind::Clamp => Some(self.ternary_call(id, "clamp")?),
            NodeKind::SmoothStep => Some(self.ternary_call(id, "smoothstep")?),
            NodeKind::Branch => Some(self.branch(id)?),
            NodeKind::Convert(to) => Some((self.req_coerced(id, 0, *to)?, *to)),
            NodeKind::Lerp => {
                let (a, at) = self.req(id, 0)?;
                let (b, bt) = self.req(id, 1)?;
                let (t_in, t_in_ty) = self.req(id, 2)?;
                let t = unify(at, bt).ok_or(CompileError::IncompatibleTypes { from: bt, to: at })?;
                let a = self.coerce(&a, at, t)?;
                let b = self.coerce(&b, bt, t)?;
                let f = self.coerce(&t_in, t_in_ty, Float)?;
                Some((format!("mix({a}, {b}, {f})"), t))
            }

            // -- vector ops --
            NodeKind::Dot => {
                let (a, at) = self.req(id, 0)?;
                let (b, bt) = self.req(id, 1)?;
                let t = unify(at, bt).ok_or(CompileError::IncompatibleTypes { from: bt, to: at })?;
                let a = self.coerce(&a, at, t)?;
                let b = self.coerce(&b, bt, t)?;
                Some((format!("dot({a}, {b})"), Float))
            }
            NodeKind::Cross => {
                let (a, at) = self.req(id, 0)?;
                let (b, bt) = self.req(id, 1)?;
                let a = self.coerce(&a, at, Vec3)?;
                let b = self.coerce(&b, bt, Vec3)?;
                Some((format!("cross({a}, {b})"), Vec3))
            }
            NodeKind::Length => {
                let (x, _t) = self.req(id, 0)?;
                Some((format!("length({x})"), Float))
            }
            NodeKind::Distance => {
                let (a, at) = self.req(id, 0)?;
                let (b, bt) = self.req(id, 1)?;
                let t = unify(at, bt).ok_or(CompileError::IncompatibleTypes { from: bt, to: at })?;
                let a = self.coerce(&a, at, t)?;
                let b = self.coerce(&b, bt, t)?;
                Some((format!("distance({a}, {b})"), Float))
            }
            NodeKind::Reflect => {
                let (i, it) = self.req(id, 0)?;
                let (n, nt) = self.req(id, 1)?;
                let t = unify(it, nt).ok_or(CompileError::IncompatibleTypes { from: nt, to: it })?;
                let i = self.coerce(&i, it, t)?;
                let n = self.coerce(&n, nt, t)?;
                Some((format!("reflect({i}, {n})"), t))
            }

            NodeKind::NormalUnpack | NodeKind::NormalStrength => {
                let normal = self.req_coerced(id, 0, Vec3)?;
                let strength = self.req_coerced(id, 1, Float)?;
                let normal = if matches!(node.kind, NodeKind::NormalUnpack) {
                    let decoded = format!("n{id}_decoded");
                    self.push_let(&decoded, &format!("({normal}) * 2.0 - 1.0"));
                    decoded
                } else {
                    normal
                };
                Some((format!("vec3<f32>(({normal}).xy * {strength}, ({normal}).z)"), Vec3))
            }
            NodeKind::NormalBlend => {
                self.helpers.insert("sg_normal_blend");
                let base = self.req_coerced(id, 0, Vec3)?;
                let detail = self.req_coerced(id, 1, Vec3)?;
                Some((format!("sg_normal_blend({base}, {detail})"), Vec3))
            }
            NodeKind::TangentToWorld => {
                self.helpers.insert("sg_tangent_to_world");
                let normal = self.req_coerced(id, 0, Vec3)?;
                Some((format!("sg_tangent_to_world(in, {normal})"), Vec3))
            }

            // -- channel --
            NodeKind::Combine => {
                let r = self.opt_coerced(id, 0, Float, "0.0")?;
                let g = self.opt_coerced(id, 1, Float, "0.0")?;
                let b = self.opt_coerced(id, 2, Float, "0.0")?;
                let a = self.opt_coerced(id, 3, Float, "1.0")?;
                Some((format!("vec4<f32>({r}, {g}, {b}, {a})"), Vec4))
            }
            NodeKind::Swizzle(mask) => {
                validate_mask(mask)?;
                let (x, xt) = self.req(id, 0)?;
                let v = self.coerce(&x, xt, Vec4)?;
                let ty = match mask.len() {
                    1 => Float,
                    2 => Vec2,
                    3 => Vec3,
                    4 => Vec4,
                    _ => return Err(CompileError::InvalidSwizzle(mask.clone())),
                };
                Some((format!("({v}).{mask}"), ty))
            }
            NodeKind::Split => {
                let (x, xt) = self.req(id, 0)?;
                let v = self.coerce(&x, xt, Vec4)?;
                let base = format!("n{id}");
                self.push_let(&base, &v);
                for (i, ch) in ['x', 'y', 'z', 'w'].into_iter().enumerate() {
                    let name = format!("n{id}_{ch}");
                    self.push_let(&name, &format!("{base}.{ch}"));
                    self.values.insert((id, i as u32), EmittedExpr { name, ty: Float });
                }
                return Ok(());
            }

            // -- input (world/camera), all nullary --
            NodeKind::ScreenPosition => {
                // Fragment builtin(position) holds raster coordinates, not clip
                // coordinates. Reproject the interpolated world position.
                self.helpers.insert("ndc_to_uv");
                let clip = format!("n{id}_clip");
                let ndc = format!("n{id}_ndc");
                self.push_let(&clip, "camera.view_proj * vec4<f32>(in.world_position, 1.0)");
                self.push_let(&ndc, &format!("{clip}.xy / max({clip}.w, 1e-6)"));
                Some((format!("ndc_to_uv({ndc})"), Vec2))
            }
            NodeKind::CameraPosition => Some(("camera.camera_position".to_string(), Vec3)),
            NodeKind::WorldPosition => Some(("in.world_position".to_string(), Vec3)),
            NodeKind::ViewDirection => Some((
                "normalize(camera.camera_position - in.world_position)".to_string(),
                Vec3,
            )),
            NodeKind::NormalDirection => Some(("normalize(in.world_normal)".to_string(), Vec3)),

            // -- vertex interpolators --
            // NOTE: `VertexPosition`/`VertexNormal` resolve to *world*-space
            // values (the only ones carried in `VertexOutput`); object-space
            // passthrough is deferred.
            NodeKind::VertexPosition => Some(("in.world_position".to_string(), Vec3)),
            NodeKind::VertexNormal => Some(("in.world_normal".to_string(), Vec3)),
            NodeKind::VertexUV => Some(("in.uv".to_string(), Vec2)),
            NodeKind::VertexColor => Some(("in.color".to_string(), Vec4)),

            // -- properties / textures --
            NodeKind::Property(pname) => {
                // Resolve the type and target without holding a borrow across
                // the mutation of `self.values`.
                let prop_ty = self
                    .graph
                    .properties
                    .iter()
                    .find(|p| &p.name == pname)
                    .map(|p| p.port_type)
                    .ok_or_else(|| CompileError::UnknownProperty(pname.clone()))?;
                match prop_ty {
                    Texture2D | TextureCube | Texture2DArray => {
                        let wgsl = self
                            .layout
                            .texture(pname)
                            .map(|t| t.wgsl_name.clone())
                            .ok_or_else(|| CompileError::UnknownProperty(pname.clone()))?;
                        // Textures are not `let`-bound; store the binding base name.
                        self.values.insert(
                            (id, 0),
                            EmittedExpr {
                                name: wgsl,
                                ty: prop_ty,
                            },
                        );
                        return Ok(());
                    }
                    ty => {
                        let wgsl = self
                            .layout
                            .uniform_field(pname)
                            .map(|u| u.wgsl_name.clone())
                            .ok_or_else(|| CompileError::UnknownProperty(pname.clone()))?;
                        Some((format!("material.{wgsl}"), ty))
                    }
                }
            }
            NodeKind::Sample2D | NodeKind::Sample2DLod | NodeKind::Sample2DGradient | NodeKind::Sample2DBias => {
                let (tex, tex_ty) = self.req(id, 0)?;
                if tex_ty != Texture2D {
                    return Err(CompileError::IncompatibleTypes {
                        from: tex_ty,
                        to: Texture2D,
                    });
                }
                let (uv, uv_ty) = self.req(id, 1)?;
                let uv = self.coerce(&uv, uv_ty, Vec2)?;
                let (function, args) = match &node.kind {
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
                Some((format!("{function}({tex}_texture, {tex}_sampler, {uv}{args})"), Vec4))
            }
            NodeKind::SampleCube => {
                let (tex, tex_ty) = self.req(id, 0)?;
                if tex_ty != TextureCube {
                    return Err(CompileError::IncompatibleTypes {
                        from: tex_ty,
                        to: TextureCube,
                    });
                }
                let dir = self.req_coerced(id, 1, Vec3)?;
                Some((format!("textureSample({tex}_texture, {tex}_sampler, {dir})"), Vec4))
            }
            NodeKind::SampleArray => {
                let (tex, tex_ty) = self.req(id, 0)?;
                if tex_ty != Texture2DArray {
                    return Err(CompileError::IncompatibleTypes {
                        from: tex_ty,
                        to: Texture2DArray,
                    });
                }
                let uv = self.req_coerced(id, 1, Vec2)?;
                let layer = self.req_coerced(id, 2, Float)?;
                Some((
                    format!("textureSample({tex}_texture, {tex}_sampler, {uv}, i32({layer}))"),
                    Vec4,
                ))
            }

            // -- UV --
            NodeKind::TilingOffset => {
                let uv = self.req_coerced(id, 0, Vec2)?;
                let tiling = self.req_coerced(id, 1, Vec2)?;
                let offset = self.req_coerced(id, 2, Vec2)?;
                Some((format!("(({uv}) * ({tiling}) + ({offset}))"), Vec2))
            }
            NodeKind::Rotate => {
                self.helpers.insert("sg_rotate_uv");
                let uv = self.req_coerced(id, 0, Vec2)?;
                let center = self.req_coerced(id, 1, Vec2)?;
                let angle = self.req_coerced(id, 2, Float)?;
                Some((format!("sg_rotate_uv({uv}, {center}, {angle})"), Vec2))
            }

            // -- Procedural --
            NodeKind::NoisePerlin => {
                self.helpers.insert("perlin_noise");
                let uv = self.req_coerced(id, 0, Vec2)?;
                let scale = self.req_coerced(id, 1, Float)?;
                Some((format!("perlin_noise(({uv}) * ({scale}))"), Float))
            }
            NodeKind::Checkerboard => {
                self.helpers.insert("sg_checker");
                let uv = self.req_coerced(id, 0, Vec2)?;
                let scale = self.req_coerced(id, 1, Float)?;
                Some((format!("sg_checker({uv}, {scale})"), Float))
            }
            NodeKind::NoiseSimplex => {
                self.helpers.insert("simplex_noise");
                let uv = self.req_coerced(id, 0, Vec2)?;
                let scale = self.req_coerced(id, 1, Float)?;
                Some((format!("simplex_noise(({uv}) * ({scale}))"), Float))
            }
            NodeKind::NoiseValue => {
                self.helpers.insert("value_noise");
                let uv = self.req_coerced(id, 0, Vec2)?;
                let scale = self.req_coerced(id, 1, Float)?;
                Some((format!("value_noise(({uv}) * ({scale}))"), Float))
            }
            NodeKind::NoiseVoronoi => {
                self.helpers.insert("voronoi_noise");
                let uv = self.req_coerced(id, 0, Vec2)?;
                let scale = self.req_coerced(id, 1, Float)?;
                Some((format!("voronoi_noise(({uv}) * ({scale}))"), Float))
            }

            // -- signed-distance shapes --
            NodeKind::ShapeCircle => {
                self.helpers.insert("sg_sd_circle");
                let uv = self.req_coerced(id, 0, Vec2)?;
                let center = self.req_coerced(id, 1, Vec2)?;
                let radius = self.req_coerced(id, 2, Float)?;
                Some((format!("sg_sd_circle({uv}, {center}, {radius})"), Float))
            }
            NodeKind::ShapeRect => {
                self.helpers.insert("sg_sd_rect");
                let uv = self.req_coerced(id, 0, Vec2)?;
                let center = self.req_coerced(id, 1, Vec2)?;
                let size = self.req_coerced(id, 2, Vec2)?;
                Some((format!("sg_sd_rect({uv}, {center}, {size})"), Float))
            }
            NodeKind::ShapeRoundedRect => {
                self.helpers.insert("sg_sd_rounded_rect");
                let uv = self.req_coerced(id, 0, Vec2)?;
                let center = self.req_coerced(id, 1, Vec2)?;
                let size = self.req_coerced(id, 2, Vec2)?;
                let radius = self.req_coerced(id, 3, Float)?;
                Some((format!("sg_sd_rounded_rect({uv}, {center}, {size}, {radius})"), Float))
            }
            NodeKind::ShapePolygon => {
                self.helpers.insert("sg_sd_polygon");
                let uv = self.req_coerced(id, 0, Vec2)?;
                let center = self.req_coerced(id, 1, Vec2)?;
                let radius = self.req_coerced(id, 2, Float)?;
                let sides = self.req_coerced(id, 3, Float)?;
                Some((format!("sg_sd_polygon({uv}, {center}, {radius}, {sides})"), Float))
            }

            // -- transform / UV --
            NodeKind::Polar => {
                self.helpers.insert("sg_polar");
                let uv = self.req_coerced(id, 0, Vec2)?;
                Some((format!("sg_polar({uv})"), Vec2))
            }
            NodeKind::Spherize => {
                self.helpers.insert("sg_spherize");
                let uv = self.req_coerced(id, 0, Vec2)?;
                let strength = self.req_coerced(id, 1, Float)?;
                Some((format!("sg_spherize({uv}, {strength})"), Vec2))
            }
            NodeKind::Flipbook => {
                self.helpers.insert("sg_flipbook");
                let uv = self.req_coerced(id, 0, Vec2)?;
                let frame = self.req_coerced(id, 1, Float)?;
                let cols = self.req_coerced(id, 2, Float)?;
                let rows = self.req_coerced(id, 3, Float)?;
                Some((format!("sg_flipbook({uv}, {frame}, {cols}, {rows})"), Vec2))
            }

            // -- math / range --
            NodeKind::Remap => {
                let (val, vt) = self.req(id, 0)?;
                let in_min = self.req_coerced(id, 1, vt)?;
                let in_max = self.req_coerced(id, 2, vt)?;
                let out_min = self.req_coerced(id, 3, vt)?;
                let out_max = self.req_coerced(id, 4, vt)?;
                Some((
                    format!(
                        "((({val}) - ({in_min})) / (({in_max}) - ({in_min})) * (({out_max}) - ({out_min})) + ({out_min}))"
                    ),
                    vt,
                ))
            }
            NodeKind::Refract => {
                let i = self.req_coerced(id, 0, Vec3)?;
                let n = self.req_coerced(id, 1, Vec3)?;
                let eta = self.req_coerced(id, 2, Float)?;
                Some((format!("refract({i}, {n}, {eta})"), Vec3))
            }

            // -- color --
            NodeKind::ColorSpaceConversion(mode) => {
                let func = match mode.as_str() {
                    "hsv_to_rgb" => "sg_hsv_to_rgb",
                    "rgb_to_hsv" => "sg_rgb_to_hsv",
                    "linear_to_srgb" => "sg_linear_to_srgb",
                    "srgb_to_linear" => "sg_srgb_to_linear",
                    _ => {
                        return Err(CompileError::Unsupported {
                            id,
                            kind: "ColorSpaceConversion",
                        });
                    }
                };
                self.helpers.insert(func);
                let c = self.req_coerced(id, 0, Vec3)?;
                Some((format!("{func}({c})"), Vec3))
            }

            // -- texture info --
            NodeKind::Gradient => {
                let (tex, tex_ty) = self.req(id, 0)?;
                if tex_ty != Texture2D {
                    return Err(CompileError::IncompatibleTypes {
                        from: tex_ty,
                        to: Texture2D,
                    });
                }
                let t = self.req_coerced(id, 1, Float)?;
                Some((
                    format!("textureSample({tex}_texture, {tex}_sampler, vec2<f32>({t}, 0.5))"),
                    Vec4,
                ))
            }
            NodeKind::TextureSize => {
                let (tex, tex_ty) = self.req(id, 0)?;
                if tex_ty != Texture2D {
                    return Err(CompileError::IncompatibleTypes {
                        from: tex_ty,
                        to: Texture2D,
                    });
                }
                Some((format!("vec2<f32>(textureDimensions({tex}_texture))"), Vec2))
            }

            // -- Custom function --
            NodeKind::CustomFunction(cf) => {
                self.custom_fns.insert(cf.fn_name.clone(), cf.wgsl.clone());
                let mut args = Vec::with_capacity(cf.inputs.len());
                for (i, &pty) in cf.inputs.iter().enumerate() {
                    let arg = self.req_coerced(id, i as u32, pty)?;
                    args.push(arg);
                }
                Some((format!("{}({})", cf.fn_name, args.join(", ")), cf.output))
            }

            NodeKind::Master => return Ok(()),
        };

        if let Some((expr, ty)) = single {
            let name = format!("n{id}");
            self.push_let(&name, &expr);
            self.values.insert((id, 0), EmittedExpr { name, ty });
        }
        Ok(())
    }
}
