use std::fmt::Write as _;

use crate::graph_compiler::CompileError;
use crate::graph_compiler::ir::{NodeId, PortType};

use super::EmitCtx;
use PortType::{Float, Vec3, Vec4};

const UNLIT_PORT_COLOR: u32 = 0;
const UNLIT_PORT_ALPHA: u32 = 1;

const PBR_ALBEDO: u32 = 0;
const PBR_NORMAL: u32 = 1;
const PBR_METALLIC: u32 = 2;
const PBR_ROUGHNESS: u32 = 3;
const PBR_EMISSION: u32 = 4;
const PBR_AO: u32 = 5;
const PBR_ALPHA: u32 = 6;

/// The PBR hooks a graph answers with the defaults of a Standard surface: no
/// extension lobe, the default IOR, no attenuation, and the surface state the
/// engine writes into the material's own members.
const PBR_HOOKS: &str = "\
fn material_double_sided() -> bool { return material._acacia_double_sided != 0u; }
fn material_alpha_cutoff(in: VertexOutput) -> f32 { return material._acacia_alpha_cutoff; }
fn material_has_clearcoat() -> bool { return false; }
fn material_has_sheen() -> bool { return false; }
fn material_has_anisotropy() -> bool { return false; }
fn material_ior(in: VertexOutput) -> f32 { return 1.5; }
fn material_attenuation_color(in: VertexOutput) -> vec3<f32> { return vec3<f32>(1.0); }
fn material_attenuation_distance(in: VertexOutput) -> f32 { return 0.0; }
";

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

    /// Emit the PBR surface provider. Master inputs map onto the surface the
    /// PBR passes shade; an unconnected normal falls back to the interpolated
    /// world normal. A graph is a Standard surface of the default IOR: its
    /// dielectric F0 is 0.04 and its roughness keeps the same floor.
    pub(super) fn emit_pbr_master(&mut self, master_id: NodeId) -> Result<String, CompileError> {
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
        f.push_str("fn sample_pbr_surface(in: VertexOutput) -> PbrSurface {\n");
        f.push_str(&self.body);
        let _ = writeln!(f, "    var surface = pbr_surface_base(");
        let _ = writeln!(f, "        vec4<f32>({albedo}, {alpha}),");
        let _ = writeln!(f, "        {normal},");
        let _ = writeln!(f, "        {metallic},");
        let _ = writeln!(f, "        max({roughness}, 0.04),");
        let _ = writeln!(f, "        {ao},");
        let _ = writeln!(f, "        {emission},");
        let _ = writeln!(f, "        0.04,");
        let _ = writeln!(f, "        in.layer_mask,");
        let _ = writeln!(f, "    );");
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
        f.push_str(PBR_HOOKS);
        Ok(f)
    }

    fn master_vec3(&mut self, node: NodeId, port: u32, default: &str) -> Result<String, CompileError> {
        match self.input(node, port) {
            Some((n, t)) => self.coerce(&n, t, Vec3),
            None => Ok(default.to_string()),
        }
    }

    fn master_float(&mut self, node: NodeId, port: u32, default: &str) -> Result<String, CompileError> {
        match self.input(node, port) {
            Some((n, t)) => self.coerce(&n, t, Float),
            None => Ok(default.to_string()),
        }
    }
}
