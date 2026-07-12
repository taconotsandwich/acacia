//! WGSL emission.
//!
//! Each value node is lowered to one (or, for `Split`, several) `let` bindings
//! in the fragment body; the master node consumes the resulting values. Inputs
//! are resolved through the graph's edges and implicitly coerced via the type
//! lattice ([`crate::graph_compiler::types`]).
//!
//! The emitter produces *pre-preprocessor* WGSL (with `#import "../common/..."`)
//! so generated shaders are identical-in-kind to hand-written ones; the caller
//! resolves imports through `preprocess()`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

use crate::graph_compiler::helpers::builtin_helper;
use crate::graph_compiler::ir::{GraphIR, MasterType, NodeIR, NodeId, NodeKind, PortType};
use crate::graph_compiler::layout::{compute_layout, GraphMaterialLayout, TextureDim};
use crate::graph_compiler::types::{coerce_expr, unify};
use crate::graph_compiler::CompileError;

use PortType::*;

/// Unlit master input ports.
const UNLIT_PORT_COLOR: u32 = 0;
const UNLIT_PORT_ALPHA: u32 = 1;

/// PBR master input ports.
const PBR_ALBEDO: u32 = 0;
const PBR_NORMAL: u32 = 1;
const PBR_METALLIC: u32 = 2;
const PBR_ROUGHNESS: u32 = 3;
const PBR_EMISSION: u32 = 4;
const PBR_AO: u32 = 5;
const PBR_ALPHA: u32 = 6;

/// The deferred G-buffer output struct, matching `shaders/pbr/gbuffer.wgsl`.
const GBUFFER_STRUCT: &str = "struct GBufferOutput {\n\
    \x20   @location(0) albedo: vec4<f32>,\n\
    \x20   @location(1) normal: vec4<f32>,\n\
    \x20   @location(2) metallic_roughness: vec2<f32>,\n\
    \x20   @location(3) emissive: vec4<f32>,\n\
};\n";

/// Emit pre-preprocessor WGSL, the property layout, and any non-fatal warnings.
pub fn emit(
    graph: &GraphIR,
    master_id: NodeId,
    order: &[NodeId],
) -> Result<(String, GraphMaterialLayout, Vec<String>), CompileError> {
    let mut ctx = EmitCtx::new(graph, compute_layout(graph));

    for &id in order {
        if id == master_id {
            continue;
        }
        let node = node_by_id(graph, id)?;
        ctx.emit_node(node)?;
    }

    let fragment = match graph.master_type {
        MasterType::Unlit => ctx.emit_unlit_master(master_id)?,
        MasterType::Pbr => ctx.emit_pbr_master(master_id)?,
    };

    let mut out = String::new();
    let _ = writeln!(out, "// {}", graph.name);
    out.push_str("#import \"../common/uniforms.wgsl\"\n");
    out.push_str("#import \"../common/vertex.wgsl\"\n\n");
    out.push_str(&emit_bindings(&ctx.layout));
    // Shared helper functions, emitted once, in deterministic order, before the
    // fragment so they are declared before use.
    for id in &ctx.helpers {
        if let Some(body) = builtin_helper(id) {
            out.push_str(body);
            out.push('\n');
        }
    }
    for body in ctx.custom_fns.values() {
        out.push_str(body);
        if !body.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }
    if graph.master_type == MasterType::Pbr {
        out.push_str(GBUFFER_STRUCT);
        out.push('\n');
    }
    out.push_str(&fragment);

    let EmitCtx {
        layout, warnings, ..
    } = ctx;
    Ok((out, layout, warnings))
}

/// A WGSL value reference (`let` name) plus its graph type.
#[derive(Clone)]
struct EmittedExpr {
    name: String,
    ty: PortType,
}

struct EmitCtx<'g> {
    graph: &'g GraphIR,
    layout: GraphMaterialLayout,
    /// `(source_node, source_port) -> emitted value`.
    values: HashMap<(NodeId, u32), EmittedExpr>,
    /// Accumulated `let` statements for the fragment body.
    body: String,
    /// Built-in helper function ids referenced by the graph (emitted once).
    helpers: BTreeSet<&'static str>,
    /// Custom-function bodies, keyed by name (deduped, emitted once).
    custom_fns: BTreeMap<String, String>,
    warnings: Vec<String>,
}

impl<'g> EmitCtx<'g> {
    fn new(graph: &'g GraphIR, layout: GraphMaterialLayout) -> Self {
        Self {
            graph,
            layout,
            values: HashMap::new(),
            body: String::new(),
            helpers: BTreeSet::new(),
            custom_fns: BTreeMap::new(),
            warnings: Vec::new(),
        }
    }

    /// Require an input and coerce it to `to` in one step.
    fn req_coerced(
        &mut self,
        node: NodeId,
        port: u32,
        to: PortType,
    ) -> Result<String, CompileError> {
        let (name, from) = self.req(node, port)?;
        self.coerce(&name, from, to)
    }

    /// The value feeding `(node, port)`, if any edge connects there.
    fn input(&self, node: NodeId, port: u32) -> Option<(String, PortType)> {
        let edge = self
            .graph
            .edges
            .iter()
            .find(|e| e.target_node == node && e.target_port == port)?;
        self.values
            .get(&(edge.source_node, edge.source_port))
            .map(|v| (v.name.clone(), v.ty))
    }

    /// Required input — errors if nothing is connected.
    fn req(&self, node: NodeId, port: u32) -> Result<(String, PortType), CompileError> {
        self.input(node, port)
            .ok_or(CompileError::MissingInput { node, port })
    }

    /// Coerce `expr` (of type `from`) to `to`, recording a warning if lossy.
    fn coerce(&mut self, expr: &str, from: PortType, to: PortType) -> Result<String, CompileError> {
        match coerce_expr(expr, from, to) {
            Some((s, lossy)) => {
                if lossy {
                    self.warnings
                        .push(format!("lossy implicit conversion {from:?} -> {to:?}"));
                }
                Ok(s)
            }
            None => Err(CompileError::IncompatibleTypes { from, to }),
        }
    }

    /// Coerce an optional input, falling back to `default` when unconnected.
    fn opt_coerced(
        &mut self,
        node: NodeId,
        port: u32,
        to: PortType,
        default: &str,
    ) -> Result<String, CompileError> {
        match self.input(node, port) {
            Some((name, from)) => self.coerce(&name, from, to),
            None => Ok(default.to_string()),
        }
    }

    fn push_let(&mut self, name: &str, expr: &str) {
        let _ = writeln!(self.body, "    let {name} = {expr};");
    }

    /// Emit a single value node (or, for `Split`, several) and register its
    /// output value(s).
    fn emit_node(&mut self, node: &NodeIR) -> Result<(), CompileError> {
        let id = node.id;

        // `Split` produces four outputs and is handled inline; everything else
        // produces a single value `(expr, ty)`.
        let single: Option<(String, PortType)> = match &node.kind {
            // -- constants --
            NodeKind::ConstFloat(v) => Some((wgsl_f32(*v), Float)),
            NodeKind::ConstVec2(v) => Some((
                format!("vec2<f32>({}, {})", wgsl_f32(v[0]), wgsl_f32(v[1])),
                Vec2,
            )),
            NodeKind::ConstVec3(v) => Some((
                format!(
                    "vec3<f32>({}, {}, {})",
                    wgsl_f32(v[0]),
                    wgsl_f32(v[1]),
                    wgsl_f32(v[2])
                ),
                Vec3,
            )),
            NodeKind::ConstVec4(v) => Some((vec4_literal(v), Vec4)),
            NodeKind::ConstColor(v) => Some((vec4_literal(v), Color)),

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
            NodeKind::Lerp => {
                let (a, at) = self.req(id, 0)?;
                let (b, bt) = self.req(id, 1)?;
                let (t_in, t_in_ty) = self.req(id, 2)?;
                let t =
                    unify(at, bt).ok_or(CompileError::IncompatibleTypes { from: bt, to: at })?;
                let a = self.coerce(&a, at, t)?;
                let b = self.coerce(&b, bt, t)?;
                let f = self.coerce(&t_in, t_in_ty, Float)?;
                Some((format!("mix({a}, {b}, {f})"), t))
            }

            // -- vector ops --
            NodeKind::Dot => {
                let (a, at) = self.req(id, 0)?;
                let (b, bt) = self.req(id, 1)?;
                let t =
                    unify(at, bt).ok_or(CompileError::IncompatibleTypes { from: bt, to: at })?;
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
                let t =
                    unify(at, bt).ok_or(CompileError::IncompatibleTypes { from: bt, to: at })?;
                let a = self.coerce(&a, at, t)?;
                let b = self.coerce(&b, bt, t)?;
                Some((format!("distance({a}, {b})"), Float))
            }
            NodeKind::Reflect => {
                let (i, it) = self.req(id, 0)?;
                let (n, nt) = self.req(id, 1)?;
                let t =
                    unify(it, nt).ok_or(CompileError::IncompatibleTypes { from: nt, to: it })?;
                let i = self.coerce(&i, it, t)?;
                let n = self.coerce(&n, nt, t)?;
                Some((format!("reflect({i}, {n})"), t))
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
                    self.values
                        .insert((id, i as u32), EmittedExpr { name, ty: Float });
                }
                return Ok(());
            }

            // -- input (world/camera), all nullary --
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
            NodeKind::Sample2D => {
                let (tex, tex_ty) = self.req(id, 0)?;
                if tex_ty != Texture2D {
                    return Err(CompileError::IncompatibleTypes {
                        from: tex_ty,
                        to: Texture2D,
                    });
                }
                let (uv, uv_ty) = self.req(id, 1)?;
                let uv = self.coerce(&uv, uv_ty, Vec2)?;
                Some((
                    format!("textureSample({tex}_texture, {tex}_sampler, {uv})"),
                    Vec4,
                ))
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
                Some((
                    format!("textureSample({tex}_texture, {tex}_sampler, {dir})"),
                    Vec4,
                ))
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
                Some((
                    format!("sg_sd_rounded_rect({uv}, {center}, {size}, {radius})"),
                    Float,
                ))
            }
            NodeKind::ShapePolygon => {
                self.helpers.insert("sg_sd_polygon");
                let uv = self.req_coerced(id, 0, Vec2)?;
                let center = self.req_coerced(id, 1, Vec2)?;
                let radius = self.req_coerced(id, 2, Float)?;
                let sides = self.req_coerced(id, 3, Float)?;
                Some((
                    format!("sg_sd_polygon({uv}, {center}, {radius}, {sides})"),
                    Float,
                ))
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
                        })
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

    fn bin_op(&mut self, id: NodeId, op: &str) -> Result<(String, PortType), CompileError> {
        let (a, at) = self.req(id, 0)?;
        let (b, bt) = self.req(id, 1)?;
        let t = unify(at, bt).ok_or(CompileError::IncompatibleTypes { from: bt, to: at })?;
        let a = self.coerce(&a, at, t)?;
        let b = self.coerce(&b, bt, t)?;
        Ok((format!("({a} {op} {b})"), t))
    }

    fn bin_call(&mut self, id: NodeId, func: &str) -> Result<(String, PortType), CompileError> {
        let (a, at) = self.req(id, 0)?;
        let (b, bt) = self.req(id, 1)?;
        let t = unify(at, bt).ok_or(CompileError::IncompatibleTypes { from: bt, to: at })?;
        let a = self.coerce(&a, at, t)?;
        let b = self.coerce(&b, bt, t)?;
        Ok((format!("{func}({a}, {b})"), t))
    }

    fn unary_call(&mut self, id: NodeId, func: &str) -> Result<(String, PortType), CompileError> {
        let (x, t) = self.req(id, 0)?;
        Ok((format!("{func}({x})"), t))
    }

    fn ternary_call(&mut self, id: NodeId, func: &str) -> Result<(String, PortType), CompileError> {
        let (a, at) = self.req(id, 0)?;
        let (b, bt) = self.req(id, 1)?;
        let (c, ct) = self.req(id, 2)?;
        let t0 = unify(at, bt).ok_or(CompileError::IncompatibleTypes { from: bt, to: at })?;
        let t = unify(t0, ct).ok_or(CompileError::IncompatibleTypes { from: ct, to: t0 })?;
        let a = self.coerce(&a, at, t)?;
        let b = self.coerce(&b, bt, t)?;
        let c = self.coerce(&c, ct, t)?;
        Ok((format!("{func}({a}, {b}, {c})"), t))
    }

    fn emit_unlit_master(&mut self, master_id: NodeId) -> Result<String, CompileError> {
        let color = match self.input(master_id, UNLIT_PORT_COLOR) {
            Some((name, ty)) => self.coerce(&name, ty, Vec4)?,
            None => "vec4<f32>(1.0, 1.0, 1.0, 1.0)".to_string(),
        };
        let alpha = match self.input(master_id, UNLIT_PORT_ALPHA) {
            Some((name, ty)) => Some(self.coerce(&name, ty, Float)?),
            None => None,
        };

        let mut f = String::new();
        f.push_str("@fragment\n");
        f.push_str("fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {\n");
        f.push_str(&self.body);
        match alpha {
            Some(a) => {
                let _ = writeln!(f, "    let _out_color = {color};");
                let _ = writeln!(f, "    return vec4<f32>(_out_color.xyz, {a});");
            }
            None => {
                let _ = writeln!(f, "    return {color};");
            }
        }
        f.push_str("}\n");
        Ok(f)
    }

    /// Emit the deferred PBR fragment producing a `GBufferOutput`. Master inputs
    /// map directly onto the G-buffer channels (spec §5.7); an unconnected
    /// normal falls back to the interpolated world normal.
    fn emit_pbr_master(&mut self, master_id: NodeId) -> Result<String, CompileError> {
        let albedo = self.master_vec3(master_id, PBR_ALBEDO, "vec3<f32>(0.5, 0.5, 0.5)")?;
        let normal = match self.input(master_id, PBR_NORMAL) {
            Some((n, t)) => {
                let v = self.coerce(&n, t, Vec3)?;
                format!("normalize({v})")
            }
            None => "normalize(in.world_normal)".to_string(),
        };
        let metallic = self.master_float(master_id, PBR_METALLIC, "0.0")?;
        let roughness = self.master_float(master_id, PBR_ROUGHNESS, "0.5")?;
        let emission = self.master_vec3(master_id, PBR_EMISSION, "vec3<f32>(0.0, 0.0, 0.0)")?;
        let ao = self.master_float(master_id, PBR_AO, "1.0")?;
        let alpha = self.master_float(master_id, PBR_ALPHA, "1.0")?;

        let mut f = String::new();
        f.push_str("@fragment\n");
        f.push_str("fn fs_main(in: VertexOutput) -> GBufferOutput {\n");
        f.push_str(&self.body);
        let _ = writeln!(f, "    var out: GBufferOutput;");
        let _ = writeln!(f, "    out.albedo = vec4<f32>({albedo}, {alpha});");
        let _ = writeln!(f, "    out.normal = vec4<f32>({normal}, {ao});");
        let _ = writeln!(
            f,
            "    out.metallic_roughness = vec2<f32>({metallic}, {roughness});"
        );
        // emissive.w stores NDC depth for deferred world-position reconstruction.
        let _ = writeln!(
            f,
            "    out.emissive = vec4<f32>({emission}, in.clip_position.z);"
        );
        let _ = writeln!(f, "    return out;");
        f.push_str("}\n");
        Ok(f)
    }

    fn master_vec3(
        &mut self,
        node: NodeId,
        port: u32,
        default: &str,
    ) -> Result<String, CompileError> {
        match self.input(node, port) {
            Some((n, t)) => self.coerce(&n, t, Vec3),
            None => Ok(default.to_string()),
        }
    }

    fn master_float(
        &mut self,
        node: NodeId,
        port: u32,
        default: &str,
    ) -> Result<String, CompileError> {
        match self.input(node, port) {
            Some((n, t)) => self.coerce(&n, t, Float),
            None => Ok(default.to_string()),
        }
    }
}

/// Emit the `MaterialUniforms` struct (with explicit padding) and the
/// `@group(3)` texture/sampler bindings for a property layout.
fn emit_bindings(layout: &GraphMaterialLayout) -> String {
    let mut s = String::new();

    if !layout.uniforms.is_empty() {
        s.push_str("struct MaterialUniforms {\n");
        let mut cursor = 0u32;
        let mut pad = 0u32;
        for field in &layout.uniforms {
            while cursor < field.offset {
                let _ = writeln!(s, "    _pad{pad}: f32,");
                pad += 1;
                cursor += 4;
            }
            let _ = writeln!(s, "    {}: {},", field.wgsl_name, wgsl_type(field.ty));
            cursor = field.offset + field.size;
        }
        while cursor < layout.uniform_size {
            let _ = writeln!(s, "    _pad{pad}: f32,");
            pad += 1;
            cursor += 4;
        }
        s.push_str("};\n");
        s.push_str("@group(3) @binding(0) var<uniform> material: MaterialUniforms;\n");
    }

    for tex in &layout.textures {
        let wgsl_ty = match tex.dimension {
            TextureDim::D2 => "texture_2d<f32>",
            TextureDim::Cube => "texture_cube<f32>",
            TextureDim::D2Array => "texture_2d_array<f32>",
        };
        let _ = writeln!(
            s,
            "@group(3) @binding({}) var {}_texture: {wgsl_ty};",
            tex.texture_binding, tex.wgsl_name
        );
        let _ = writeln!(
            s,
            "@group(3) @binding({}) var {}_sampler: sampler;",
            tex.sampler_binding, tex.wgsl_name
        );
    }

    if !s.is_empty() {
        s.push('\n');
    }
    s
}

/// WGSL type name for a uniform field type.
fn wgsl_type(ty: PortType) -> &'static str {
    match ty {
        Float => "f32",
        Vec2 => "vec2<f32>",
        Vec3 => "vec3<f32>",
        Vec4 | Color => "vec4<f32>",
        Int => "i32",
        UInt => "u32",
        Bool => "u32",
        Mat3 => "mat3x3<f32>",
        Mat4 => "mat4x4<f32>",
        _ => "f32",
    }
}

fn vec4_literal(v: &[f32; 4]) -> String {
    format!(
        "vec4<f32>({}, {}, {}, {})",
        wgsl_f32(v[0]),
        wgsl_f32(v[1]),
        wgsl_f32(v[2]),
        wgsl_f32(v[3])
    )
}

fn node_by_id(graph: &GraphIR, id: NodeId) -> Result<&NodeIR, CompileError> {
    graph
        .nodes
        .iter()
        .find(|n| n.id == id)
        .ok_or(CompileError::UnknownNode(id))
}

/// Validate a swizzle mask: 1-4 chars, all from `xyzw` or all from `rgba`
/// (WGSL forbids mixing the two sets).
fn validate_mask(mask: &str) -> Result<(), CompileError> {
    let len = mask.chars().count();
    if len == 0 || len > 4 {
        return Err(CompileError::InvalidSwizzle(mask.to_string()));
    }
    let all_xyzw = mask.chars().all(|c| matches!(c, 'x' | 'y' | 'z' | 'w'));
    let all_rgba = mask.chars().all(|c| matches!(c, 'r' | 'g' | 'b' | 'a'));
    if !all_xyzw && !all_rgba {
        return Err(CompileError::InvalidSwizzle(mask.to_string()));
    }
    Ok(())
}

/// Format an `f32` as a WGSL float literal, always with a decimal point.
fn wgsl_f32(v: f32) -> String {
    if v.is_finite() && v.fract() == 0.0 {
        format!("{v:.1}")
    } else {
        format!("{v}")
    }
}
