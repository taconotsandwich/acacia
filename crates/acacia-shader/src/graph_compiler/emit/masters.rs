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

impl EmitCtx<'_> {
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
        f.push_str("@fragment\n");
        f.push_str("fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {\n");
        f.push_str(&self.body);
        let _ = writeln!(f, "    let _out_color = {color};");
        let _ = writeln!(
            f,
            "    let _out_alpha = {};",
            alpha.as_deref().unwrap_or("_out_color.w")
        );
        emit_alpha_cutoff(&mut f);
        let _ = writeln!(
            f,
            "    return apply_vertex_media(in, vec4<f32>(_out_color.xyz, _out_alpha));"
        );
        f.push_str("}\n");
        Ok(f)
    }

    /// Emit the deferred PBR fragment producing a `GBufferOutput`. Master inputs
    /// map directly onto the G-buffer channels; an unconnected
    /// normal falls back to the interpolated world normal.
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
        f.push_str("@fragment\n");
        f.push_str("fn fs_main(in: VertexOutput, @builtin(front_facing) front_facing: bool) -> GBufferOutput {\n");
        f.push_str(&self.body);
        let _ = writeln!(f, "    let _out_alpha = {alpha};");
        emit_alpha_cutoff(&mut f);
        let _ = writeln!(f, "    let _surface_normal = {normal};");
        let _ = writeln!(
            f,
            "    let _out_normal = select(-_surface_normal, _surface_normal, front_facing);"
        );
        let _ = writeln!(f, "    var out: GBufferOutput;");
        // A graph is a Standard surface of the default IOR, as
        // pbr/gbuffer_material.wgsl rests one: its dielectric F0 is 0.04, its
        // roughness keeps the same floor and its extension slab is empty.
        let _ = writeln!(
            f,
            "    out.albedo = gbuffer_pack_albedo(vec4<f32>({albedo}, encode_dielectric_f0(0.04)), in.gi_index);"
        );
        let _ = writeln!(f, "    out.normal = gbuffer_pack_normal(_out_normal, in.lightmap_uv);");
        let _ = writeln!(
            f,
            "    out.metallic_roughness = gbuffer_pack_mr(vec2<f32>({metallic}, max({roughness}, 0.04)), {ao});"
        );
        let _ = writeln!(
            f,
            "    out.emissive = vec4<f32>(({emission}) * camera.pre_exposure, 0.0);"
        );
        let _ = writeln!(f, "    out.model = GBUFFER_MODEL_STANDARD;");
        let _ = writeln!(f, "    return out;");
        f.push_str("}\n");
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

fn emit_alpha_cutoff(output: &mut String) {
    output.push_str("    if (material.alpha_cutoff > 0.0 && _out_alpha < material.alpha_cutoff) {\n");
    output.push_str("        discard;\n");
    output.push_str("    }\n");
}
