use std::fmt::Write as _;
use std::ops::RangeInclusive;

use crate::ShaderGraphPbrLobes;
use crate::graph_compiler::CompileError;
use crate::graph_compiler::ir::{NodeId, PortType};

use super::EmitCtx;
use PortType::{Float, Vec2, Vec3, Vec4};

const UNLIT_PORT_COLOR: u32 = 0;
const UNLIT_PORT_ALPHA: u32 = 1;

const PBR_ALBEDO: u32 = 0;
const PBR_NORMAL: u32 = 1;
const PBR_METALLIC: u32 = 2;
const PBR_ROUGHNESS: u32 = 3;
const PBR_EMISSION: u32 = 4;
const PBR_AO: u32 = 5;
const PBR_ALPHA: u32 = 6;
const PBR_CLEARCOAT_FACTOR: u32 = 7;
const PBR_CLEARCOAT_ROUGHNESS: u32 = 8;
const PBR_CLEARCOAT_NORMAL: u32 = 9;
const PBR_SHEEN_COLOR: u32 = 10;
const PBR_SHEEN_ROUGHNESS: u32 = 11;
const PBR_SPECULAR_FACTOR: u32 = 12;
const PBR_SPECULAR_COLOR: u32 = 13;
const PBR_ANISOTROPY_STRENGTH: u32 = 14;
const PBR_ANISOTROPY_ROTATION: u32 = 15;
const PBR_ANISOTROPY_DIRECTION: u32 = 16;
const PBR_TRANSMISSION_FACTOR: u32 = 17;
const PBR_TRANSMISSION_THICKNESS: u32 = 18;

/// The normal-incidence reflectance of a graph's dielectric: the default
/// IOR's.
const DIELECTRIC_F0: &str = "0.04";

/// The PBR hooks a graph answers: the surface state the engine writes into
/// the material's own members, the slab lobes `lobes` holds, and the default
/// IOR without attenuation, which no input reaches.
fn pbr_hooks(lobes: ShaderGraphPbrLobes) -> String {
    format!(
        "\
fn material_double_sided() -> bool {{ return material._acacia_double_sided != 0u; }}
fn material_alpha_cutoff(in: VertexOutput) -> f32 {{ return material._acacia_alpha_cutoff; }}
fn material_has_clearcoat() -> bool {{ return {clearcoat}; }}
fn material_has_sheen() -> bool {{ return {sheen}; }}
fn material_has_anisotropy() -> bool {{ return {anisotropy}; }}
fn material_ior(in: VertexOutput) -> f32 {{ return 1.5; }}
fn material_attenuation_color(in: VertexOutput) -> vec3<f32> {{ return vec3<f32>(1.0); }}
fn material_attenuation_distance(in: VertexOutput) -> f32 {{ return 0.0; }}
",
        clearcoat = lobes.clearcoat,
        sheen = lobes.sheen,
        anisotropy = lobes.anisotropy,
    )
}

impl EmitCtx<'_> {
    /// Emit the unlit surface provider: the colour the unlit pass draws,
    /// before its alpha cutoff and vertex media.
    pub(super) fn emit_unlit_master(&mut self, master_id: NodeId) -> Result<String, CompileError> {
        let color = match self.input(master_id, UNLIT_PORT_COLOR) {
            Some((name, ty)) => self.coerce(&name, ty, Vec4)?,
            None => "vec4<f32>(1.0, 1.0, 1.0, 1.0)".to_string(),
        };
        let alpha = match self.input(master_id, UNLIT_PORT_ALPHA) {
            Some((name, ty)) => Some(self.coerce(&name, ty, Float)?),
            None => None,
        };

        let mut f = String::new();
        f.push_str("fn sample_unlit_surface(in: VertexOutput) -> vec4<f32> {\n");
        f.push_str(&self.body);
        let _ = writeln!(f, "    let _out_color = {color};");
        let _ = writeln!(
            f,
            "    return vec4<f32>(_out_color.xyz, {});",
            alpha.as_deref().unwrap_or("_out_color.w")
        );
        f.push_str("}\n");
        f.push_str("fn material_alpha_cutoff(in: VertexOutput) -> f32 { return material._acacia_alpha_cutoff; }\n");
        Ok(f)
    }

    /// Emit the PBR surface provider and the extension lobes it carries.
    /// Master inputs map onto the surface the PBR passes shade; an unconnected
    /// normal falls back to the interpolated world normal. A graph is a
    /// Standard surface of the default IOR: its dielectric F0 is 0.04 and its
    /// roughness keeps the same floor. A lobe is on when an edge feeds any of
    /// its inputs, and its unfed inputs take the built-in PBR material's
    /// defaults; a lobe no edge reaches stays at rest.
    pub(super) fn emit_pbr_master(&mut self, master_id: NodeId) -> Result<(String, ShaderGraphPbrLobes), CompileError> {
        let albedo = self.opt_coerced(master_id, PBR_ALBEDO, Vec3, "vec3<f32>(0.5, 0.5, 0.5)")?;
        let normal = self.master_normal(master_id, PBR_NORMAL)?;
        let metallic = self.opt_coerced(master_id, PBR_METALLIC, Float, "0.0")?;
        let roughness = self.opt_coerced(master_id, PBR_ROUGHNESS, Float, "0.5")?;
        let emission = self.opt_coerced(master_id, PBR_EMISSION, Vec3, "vec3<f32>(0.0, 0.0, 0.0)")?;
        let ao = self.opt_coerced(master_id, PBR_AO, Float, "1.0")?;
        let alpha = self.opt_coerced(master_id, PBR_ALPHA, Float, "1.0")?;
        let lobes = ShaderGraphPbrLobes {
            clearcoat: self.fed(master_id, PBR_CLEARCOAT_FACTOR..=PBR_CLEARCOAT_NORMAL),
            sheen: self.fed(master_id, PBR_SHEEN_COLOR..=PBR_SHEEN_ROUGHNESS),
            specular: self.fed(master_id, PBR_SPECULAR_FACTOR..=PBR_SPECULAR_COLOR),
            anisotropy: self.fed(master_id, PBR_ANISOTROPY_STRENGTH..=PBR_ANISOTROPY_DIRECTION),
            transmission: self.fed(master_id, PBR_TRANSMISSION_FACTOR..=PBR_TRANSMISSION_THICKNESS),
        };
        let lobe_fields = self.pbr_lobe_fields(master_id, lobes)?;

        let mut f = String::new();
        f.push_str("fn sample_pbr_surface(in: VertexOutput) -> PbrSurface {\n");
        f.push_str(&self.body);
        let _ = writeln!(f, "    var surface = pbr_surface_base(");
        let _ = writeln!(f, "        vec4<f32>({albedo}, {alpha}),");
        let _ = writeln!(f, "        {normal},");
        let _ = writeln!(f, "        {metallic},");
        let _ = writeln!(f, "        max({roughness}, 0.04),");
        let _ = writeln!(f, "        {ao},");
        let _ = writeln!(f, "        {emission},");
        let _ = writeln!(f, "        {DIELECTRIC_F0},");
        let _ = writeln!(f, "        in.layer_mask,");
        let _ = writeln!(f, "    );");
        f.push_str(&lobe_fields);
        let _ = writeln!(f, "    surface.gi_index = in.gi_index;");
        let _ = writeln!(f, "    surface.lightmap_uv = in.lightmap_uv;");
        let _ = writeln!(f, "    surface.geo_normal = normalize(in.world_normal);");
        let _ = writeln!(
            f,
            "    surface.receive_shadows = select(1u, 0u, \
             (in.instance_flags & INSTANCE_FLAG_NO_RECEIVE_SHADOWS) != 0u);"
        );
        let _ = writeln!(f, "    return surface;");
        f.push_str("}\n");
        f.push_str(&pbr_hooks(lobes));
        Ok((f, lobes))
    }

    /// The statements that set the fields of each lobe `lobes` holds on
    /// `surface`, clamped as the built-in PBR material clamps them.
    fn pbr_lobe_fields(&mut self, master: NodeId, lobes: ShaderGraphPbrLobes) -> Result<String, CompileError> {
        let mut f = String::new();
        if lobes.clearcoat {
            let factor = self.opt_coerced(master, PBR_CLEARCOAT_FACTOR, Float, "0.0")?;
            let roughness = self.opt_coerced(master, PBR_CLEARCOAT_ROUGHNESS, Float, "0.0")?;
            let normal = self.master_normal(master, PBR_CLEARCOAT_NORMAL)?;
            let _ = writeln!(f, "    surface.clearcoat = saturate({factor});");
            let _ = writeln!(f, "    surface.clearcoat_roughness = {roughness};");
            let _ = writeln!(f, "    surface.clearcoat_normal = {normal};");
        }
        if lobes.sheen {
            let color = self.opt_coerced(master, PBR_SHEEN_COLOR, Vec3, "vec3<f32>(0.0)")?;
            let roughness = self.opt_coerced(master, PBR_SHEEN_ROUGHNESS, Float, "0.0")?;
            let _ = writeln!(f, "    surface.sheen_color = max({color}, vec3<f32>(0.0));");
            let _ = writeln!(f, "    surface.sheen_roughness = saturate({roughness});");
        }
        if lobes.specular {
            let factor = self.opt_coerced(master, PBR_SPECULAR_FACTOR, Float, "1.0")?;
            let color = self.opt_coerced(master, PBR_SPECULAR_COLOR, Vec3, "vec3<f32>(1.0)")?;
            let _ = writeln!(f, "    let _out_specular = {factor};");
            let _ = writeln!(
                f,
                "    surface.specular_f0 = min(vec3<f32>({DIELECTRIC_F0}) * {color}, vec3<f32>(1.0)) * _out_specular;"
            );
            let _ = writeln!(f, "    surface.specular_f90 = _out_specular;");
        }
        if lobes.anisotropy {
            let strength = self.opt_coerced(master, PBR_ANISOTROPY_STRENGTH, Float, "0.0")?;
            let rotation = self.opt_coerced(master, PBR_ANISOTROPY_ROTATION, Float, "0.0")?;
            let direction = self.opt_coerced(master, PBR_ANISOTROPY_DIRECTION, Vec2, "vec2<f32>(1.0, 0.0)")?;
            self.helpers.insert("sg_anisotropy_tangent");
            let _ = writeln!(
                f,
                "    surface.aniso_t = sg_anisotropy_tangent(in, surface.normal, {direction}, {rotation});"
            );
            let _ = writeln!(
                f,
                "    surface.anisotropy = select(0.0, clamp({strength}, -1.0, 1.0), \
                 dot(surface.aniso_t, surface.aniso_t) > 0.0);"
            );
        }
        if lobes.transmission {
            let factor = self.opt_coerced(master, PBR_TRANSMISSION_FACTOR, Float, "0.0")?;
            let thickness = self.opt_coerced(master, PBR_TRANSMISSION_THICKNESS, Float, "0.0")?;
            let _ = writeln!(f, "    surface.transmission = saturate({factor});");
            let _ = writeln!(f, "    surface.thickness = max({thickness}, 0.0);");
        }
        Ok(f)
    }

    /// Whether an edge feeds any of `ports` on `node`.
    fn fed(&self, node: NodeId, mut ports: RangeInclusive<u32>) -> bool {
        ports.any(|port| self.input(node, port).is_some())
    }

    /// The normal fed to `port`, normalized, or the interpolated world normal.
    fn master_normal(&mut self, node: NodeId, port: u32) -> Result<String, CompileError> {
        match self.input(node, port) {
            Some((name, ty)) => Ok(format!("normalize({})", self.coerce(&name, ty, Vec3)?)),
            None => Ok("normalize(in.world_normal)".to_string()),
        }
    }
}
