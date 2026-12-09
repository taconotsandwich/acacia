use super::*;

#[cfg(test)]
#[path = "../tests/draw/lists/mod.rs"]
mod tests;

/// Multi-batch GPU-driven draw parameters.
///
/// Describes K distinct meshes concatenated into a single unified vertex buffer
/// and a single unified index buffer, all sharing one unlit material. Paired
/// with the `array<DrawIndexedIndirectArgs>` the multi-batch `GpuCullFeature`
/// produces, the unlit forward pass binds these unified buffers once and issues
/// ONE `multi_draw_indexed_indirect(indirect_args, 0, batch_count)`. Each
/// sub-draw's per-batch `index_count` / `first_index` / `base_vertex` /
/// `first_instance` were pre-filled into the cull's `indirect_args` (via
/// `MultiBatchArgs`), so no `index_count` patch is needed here.
#[derive(Clone, Debug)]
pub struct MultiBatchDraw {
    /// Unified vertex buffer holding every batch's vertices, concatenated.
    pub vertex_buffer: GpuBufferId,
    /// Unified index buffer holding every batch's indices, concatenated.
    pub index_buffer: GpuBufferId,
    /// Number of batches (= number of `multi_draw_indexed_indirect` sub-draws).
    pub batch_count: u32,
}

/// Opt-in gate for the GPU-driven instanced draw path.
///
/// When this resource is present with `enabled == true` AND the render graph
/// exposes the `instance_data` / `visible_instances` / `indirect_args` buffers
/// produced by `GpuCullFeature`, the unlit forward pass draws on the GPU-driven
/// path. When the resource is absent (the default) or disabled, the legacy
/// per-command draw loop runs unchanged, so existing pipelines are byte-identical.
///
/// Two GPU-driven variants:
/// - `batches == None` (homogeneous, #4): N instances of ONE shared mesh +
///   material via a single `draw_indexed_indirect`.
/// - `batches == Some(..)` (multi-batch, #5): K distinct meshes sharing one
///   material via a single `multi_draw_indexed_indirect`, with per-batch counts
///   computed by the GPU cull.
pub struct GpuDrivenDraw {
    pub enabled: bool,
    /// Multi-batch parameters. `None` selects the homogeneous #4 path.
    pub batches: Option<MultiBatchDraw>,
}

impl Resource for GpuDrivenDraw {}

/// Opt-in gate for the bindless multi-material GPU-driven draw.
///
/// A sibling flag to `GpuDrivenDraw` (kept separate so `GpuDrivenDraw` stays
/// byte-identical and the #4/#5 paths are untouched). When this resource is
/// present with `enabled == true` AND a `BindlessTextures` registry resource is
/// present AND the GPU-driven path is already active, the unlit forward pass
/// selects the `bindless_pipeline` and binds the group-3 bindless texture array.
/// Each instance then samples its own albedo from that array via its
/// `InstanceData::material_id`, so N differently-textured instances draw in ONE
/// GPU-driven call with no per-draw texture rebind. Absent the resource (the
/// default) the existing GPU-driven and legacy paths run unchanged.
pub struct BindlessDraw {
    pub enabled: bool,
}

impl Resource for BindlessDraw {}

/// ECS resource holding sorted draw lists for the current frame.
pub struct DrawLists {
    pub unlit: Vec<DrawCommand>,
    pub lit: Vec<DrawCommand>,
    pub gbuffer: Vec<DrawCommand>,
    pub stylized: Vec<DrawCommand>,
    pub transparent: Vec<DrawCommand>,
    /// Opaque PBR draws with more extension lobes than the G-buffer holds,
    /// rendered by the forward-extended opaque pass after deferred lighting.
    /// Kept out of the `gbuffer` bucket (and therefore out of the GPU-driven
    /// bindless batches, which only consume `unlit`/`lit`) so they never
    /// enter the deferred path.
    pub forward_pbr: Vec<DrawCommand>,
    /// Transmissive PBR draws (transmission lobe), rendered by the forward
    /// transmissive pass after the scene-color snapshot so refraction can
    /// sample the opaque content behind them. Depth-wise these are opaque
    /// draws (depth prepass + shadow casting stay on), not transparent ones.
    pub transmissive: Vec<DrawCommand>,
    pub authored_opaque: Vec<AuthoredDrawCommand>,
    pub authored_transparent: Vec<AuthoredDrawCommand>,
}

impl Resource for DrawLists {}

fn material_instance_key(material_id: MaterialId) -> u32 {
    let uuid = material_id.0.uuid();
    let bytes = uuid.as_bytes();
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

fn instance_data_for_command(cmd: &DrawCommand) -> InstanceData {
    InstanceData {
        model_matrix: cmd.model_matrix.to_cols_array_2d(),
        previous_model_matrix: cmd.model_matrix.to_cols_array_2d(),
        bounds_center: cmd.bounds_center.to_array(),
        bounds_radius: cmd.bounds_radius,
        mesh_id: 0,
        material_id: material_instance_key(cmd.material_id),
        entity_index: cmd.entity_index,
        lod_level: 0,
        crossfade_factor: cmd.lod_fade,
        gi_index: 0,
        _padding: [0.0; 2],
    }
}

fn instance_data_for_authored(cmd: &AuthoredDrawCommand) -> InstanceData {
    InstanceData {
        model_matrix: cmd.model_matrix.to_cols_array_2d(),
        previous_model_matrix: cmd.model_matrix.to_cols_array_2d(),
        bounds_center: cmd.bounds_center.to_array(),
        bounds_radius: cmd.bounds_radius,
        mesh_id: 0,
        material_id: material_instance_key(cmd.material_id),
        entity_index: cmd.entity_index,
        lod_level: 0,
        crossfade_factor: 0.0,
        gi_index: 0,
        _padding: [0.0; 2],
    }
}

impl DrawLists {
    pub fn new() -> Self {
        Self {
            unlit: Vec::new(),
            lit: Vec::new(),
            gbuffer: Vec::new(),
            stylized: Vec::new(),
            transparent: Vec::new(),
            forward_pbr: Vec::new(),
            transmissive: Vec::new(),
            authored_opaque: Vec::new(),
            authored_transparent: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.unlit.clear();
        self.lit.clear();
        self.gbuffer.clear();
        self.stylized.clear();
        self.transparent.clear();
        self.forward_pbr.clear();
        self.transmissive.clear();
        self.authored_opaque.clear();
        self.authored_transparent.clear();
    }

    /// Sort each draw list bucket by sort key.
    pub fn sort(&mut self) {
        self.unlit.sort_by_key(|cmd| cmd.sort_key);
        self.lit.sort_by_key(|cmd| cmd.sort_key);
        self.gbuffer.sort_by_key(|cmd| cmd.sort_key);
        self.stylized.sort_by_key(|cmd| cmd.sort_key);
        self.transparent.sort_by_key(|cmd| cmd.sort_key);
        self.forward_pbr.sort_by_key(|cmd| cmd.sort_key);
        self.transmissive.sort_by_key(|cmd| cmd.sort_key);
        self.authored_opaque.sort_by_key(|cmd| cmd.sort_key);
        self.authored_transparent.sort_by_key(|cmd| cmd.sort_key);
    }

    pub fn rebuild_indirect_draws(&mut self, indirect: &mut IndirectDrawBuffer) {
        indirect.clear();
        let mut authored_row = self.number_instance_rows();
        // `forward_pbr` / `transmissive` are chained last so existing draws
        // keep their indirect slots and instance indices; adding a lobe or
        // transmissive material never perturbs the byte layout of a frame
        // that has none.
        for cmd in self
            .gbuffer
            .iter_mut()
            .chain(self.unlit.iter_mut())
            .chain(self.lit.iter_mut())
            .chain(self.stylized.iter_mut())
            .chain(self.transparent.iter_mut())
            .chain(self.forward_pbr.iter_mut())
            .chain(self.transmissive.iter_mut())
        {
            if cmd.instances.is_some() {
                cmd.indirect_args_offset = None;
                continue;
            }
            cmd.indirect_args_offset = indirect.push_draw(
                cmd.entity_index,
                DrawIndexedIndirectArgs {
                    index_count: cmd.gpu_mesh.index_count,
                    instance_count: 1,
                    first_index: 0,
                    base_vertex: 0,
                    first_instance: cmd.instance_row,
                },
            );
        }
        for cmd in self
            .authored_opaque
            .iter_mut()
            .chain(self.authored_transparent.iter_mut())
        {
            cmd.indirect_args_offset = indirect.push_draw(
                cmd.entity_index,
                DrawIndexedIndirectArgs {
                    index_count: cmd.gpu_mesh.index_count,
                    instance_count: 1,
                    first_index: 0,
                    base_vertex: 0,
                    first_instance: authored_row,
                },
            );
            authored_row += 1;
        }
    }

    /// Numbers each frame draw's row of the frame instance buffer: the row
    /// [`InstanceBuffer::push`] gives the record [`Self::instance_records`]
    /// yields for it. The buffer keeps every record that dithers nothing
    /// ahead of the crossfading ones, so the frame draws with a zero
    /// `lod_fade` come first in bucket order, then the authored draws, then
    /// the crossfading draws in bucket order. Returns the first authored row.
    fn number_instance_rows(&mut self) -> u32 {
        let authored = self.authored_opaque.len() + self.authored_transparent.len();
        let frame_draws: Vec<&mut DrawCommand> = self
            .gbuffer
            .iter_mut()
            .chain(self.unlit.iter_mut())
            .chain(self.lit.iter_mut())
            .chain(self.stylized.iter_mut())
            .chain(self.transparent.iter_mut())
            .chain(self.forward_pbr.iter_mut())
            .chain(self.transmissive.iter_mut())
            .filter(|cmd| cmd.instances.is_none())
            .collect();
        let steady = frame_draws.iter().filter(|cmd| cmd.lod_fade == 0.0).count() as u32;
        let mut steady_row = 0;
        let mut fading_row = steady + authored as u32;
        for cmd in frame_draws {
            let row = if cmd.lod_fade == 0.0 {
                &mut steady_row
            } else {
                &mut fading_row
            };
            cmd.instance_row = *row;
            *row += 1;
        }
        steady
    }

    fn instance_records(&self) -> impl Iterator<Item = InstanceData> + '_ {
        let ordinary = self
            .gbuffer
            .iter()
            .chain(self.unlit.iter())
            .chain(self.lit.iter())
            .chain(self.stylized.iter())
            .chain(self.transparent.iter())
            .chain(self.forward_pbr.iter())
            .chain(self.transmissive.iter())
            .filter(|command| command.instances.is_none())
            .map(instance_data_for_command);
        let authored = self
            .authored_opaque
            .iter()
            .chain(self.authored_transparent.iter())
            .map(instance_data_for_authored);
        ordinary.chain(authored).enumerate().map(|(index, mut record)| {
            record.mesh_id = index.min(u32::MAX as usize) as u32;
            record
        })
    }

    /// Refills `instances` with one record per frame draw and numbers each
    /// draw's row of it, the row [`DrawCommand::instance_range`] draws.
    pub fn rebuild_instance_buffer(&mut self, instances: &mut InstanceBuffer) {
        self.number_instance_rows();
        instances.clear();
        for record in self.instance_records() {
            instances.push(record);
        }
    }

    pub fn apply_gi_indices(&self, instances: &mut InstanceBuffer, indices: &std::collections::HashMap<u32, u32>) {
        let selected = self
            .gbuffer
            .iter()
            .chain(self.unlit.iter())
            .chain(self.lit.iter())
            .chain(self.stylized.iter())
            .chain(self.transparent.iter())
            .chain(self.forward_pbr.iter())
            .chain(self.transmissive.iter())
            .filter(|command| command.gpu_mesh.has_lightmap_uvs)
            .filter_map(|command| {
                indices
                    .get(&command.entity_index)
                    .map(|&row| (command.entity_index, row))
            })
            .collect();
        instances.set_gi_indices(&selected);
    }

    pub fn push_authored(&mut self, command: AuthoredDrawCommand) {
        match command.phase {
            MaterialPassPhase::Opaque => self.authored_opaque.push(command),
            MaterialPassPhase::Transparent => self.authored_transparent.push(command),
            MaterialPassPhase::Shadow | MaterialPassPhase::DepthOnly | MaterialPassPhase::Ui => {}
        }
    }
}

impl Default for DrawLists {
    fn default() -> Self {
        Self::new()
    }
}
