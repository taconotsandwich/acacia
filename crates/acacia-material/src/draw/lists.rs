use super::*;

#[cfg(test)]
#[path = "../tests/draw/lists/mod.rs"]
mod tests;

/// ECS resource holding draw lists for the current frame.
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
    pub authored_custom: Vec<AuthoredDrawCommand>,
}

impl Resource for DrawLists {}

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
            authored_custom: Vec::new(),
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
        self.authored_custom.clear();
    }

    /// Give the slot of each entity drawn with lightmap UVs its published
    /// baked-lighting row, and every other drawn slot none. The selected mesh
    /// decides, so an LOD without UV1 loses the row.
    pub fn apply_gi_indices(&self, table: &mut InstanceTable, indices: &HashMap<u32, u32>) {
        let entity_draws = || {
            self.gbuffer
                .iter()
                .chain(self.unlit.iter())
                .chain(self.lit.iter())
                .chain(self.stylized.iter())
                .chain(self.transparent.iter())
                .chain(self.forward_pbr.iter())
                .chain(self.transmissive.iter())
                .filter(|command| command.instances.is_none())
        };
        let row = |command: &DrawCommand| {
            command
                .gpu_mesh
                .has_lightmap_uvs
                .then(|| indices.get(&command.entity_index).copied())
                .flatten()
        };
        // Rows last, so an entity with one draw that carries a row keeps it.
        for command in entity_draws().filter(|command| row(command).is_none()) {
            table.set_gi(command.slot, 0);
        }
        for command in self
            .authored_opaque
            .iter()
            .chain(self.authored_transparent.iter())
            .chain(self.authored_custom.iter())
            .filter(|command| command.instances.is_none())
        {
            table.set_gi(command.slot, 0);
        }
        for command in entity_draws() {
            if let Some(row) = row(command) {
                table.set_gi(command.slot, row);
            }
        }
    }

    /// Route an authored draw to the list of its tag. Built-in 3D passes read
    /// `authored_opaque` and `authored_transparent`; custom [`MaterialPassTag`]
    /// draws live in `authored_custom` for [`acacia_render::RendererListDesc`].
    pub fn push_authored(&mut self, command: AuthoredDrawCommand) {
        if command.tag == MaterialPassTag::OPAQUE {
            self.authored_opaque.push(command);
        } else if command.tag == MaterialPassTag::TRANSPARENT {
            self.authored_transparent.push(command);
        } else {
            self.authored_custom.push(command);
        }
    }
}

impl Default for DrawLists {
    fn default() -> Self {
        Self::new()
    }
}
