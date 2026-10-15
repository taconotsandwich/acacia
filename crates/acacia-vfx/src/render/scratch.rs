// ---------------------------------------------------------------------------
// Per-frame instance prep scratch
// ---------------------------------------------------------------------------

struct VfxInstanceUpload {
    key: EmitterKey,
    max_particles: u32,
    instances: Vec<ParticleInstance3D>,
    /// Texture asset id authored by this emitter's effect, carried through to
    /// the cached [`EmitterInstances`] so the draw loop can bind it.
    texture: Option<AssetId>,
    /// What this emitter draws, decided from its effect's render mode.
    draw: EmitterDraw,
    /// How its particles blend.
    blend: BlendMode,
    /// Its per-draw settings (the stretch).
    uniform: VfxDrawUniform,
    /// This frame's ribbon vertices for an [`EmitterDraw::Trail`] emitter.
    /// Empty for every other draw — a mesh's vertices come from the asset, not
    /// from per-frame particle state, so they are uploaded straight from the
    /// resolved [`Mesh`](acacia_mesh::Mesh) instead of being staged here.
    vertices: Vec<VfxGeometryVertex>,
    /// Index list matching [`Self::vertices`].
    indices: Vec<u32>,
    /// Where this emitter draws among the others (see [`compare_draws`]).
    rank: DrawRank,
}

impl Default for VfxInstanceUpload {
    fn default() -> Self {
        #[cfg(feature = "particles3d")]
        let key = EmitterKey::three_d(Entity::new(0, 0));
        #[cfg(all(not(feature = "particles3d"), feature = "particles2d"))]
        let key = EmitterKey::two_d(Entity::new(0, 0));
        #[cfg(not(any(feature = "particles3d", feature = "particles2d")))]
        let key: EmitterKey =
            unreachable!("VfxInstanceUpload::default needs a particle-view feature");
        Self {
            key,
            max_particles: 0,
            instances: Vec::new(),
            texture: None,
            draw: EmitterDraw::Billboard,
            blend: BlendMode::Alpha,
            uniform: VfxDrawUniform::default(),
            vertices: Vec::new(),
            indices: Vec::new(),
            rank: DrawRank {
                sorting_order: 0,
                depth: None,
            },
        }
    }
}

impl VfxInstanceUpload {
    fn reset(&mut self) {
        self.max_particles = 0;
        self.texture = None;
        self.draw = EmitterDraw::Billboard;
        self.blend = BlendMode::Alpha;
        self.uniform = VfxDrawUniform::default();
        self.instances.clear();
        self.vertices.clear();
        self.indices.clear();
        self.rank = DrawRank {
            sorting_order: 0,
            depth: None,
        };
    }
}

#[derive(Default)]
struct VfxInstancePrepScratch {
    uploads: Vec<VfxInstanceUpload>,
    upload_count: usize,
    existing: HashSet<EmitterKey>,
    live: HashSet<EmitterKey>,
    /// An emitter's particle draw order, reused across emitters.
    order: Vec<u32>,
    /// The instances being reordered, reused across emitters.
    spare: Vec<ParticleInstance3D>,
    /// This frame's GPU pool draws, merged into the draw order.
    #[cfg(any(feature = "particles2d", feature = "particles3d"))]
    gpu: Vec<GpuStaged>,
    /// Effects already warned about for authoring `Mesh` without a mesh.
    ///
    /// Deliberately **not** cleared per frame: the warning names an authoring
    /// hole that will not fix itself, so it is emitted once per effect rather
    /// than once per effect per frame.
    warned_meshless: HashSet<AssetId>,
}

impl Resource for VfxInstancePrepScratch {}

impl VfxInstancePrepScratch {
    fn begin_frame(&mut self) {
        self.upload_count = 0;
        self.existing.clear();
        self.live.clear();
        #[cfg(any(feature = "particles2d", feature = "particles3d"))]
        self.gpu.clear();
        for upload in &mut self.uploads {
            upload.reset();
        }
    }

    fn next_upload(&mut self, key: EmitterKey) -> &mut VfxInstanceUpload {
        let index = self.upload_count;
        self.upload_count += 1;
        if index == self.uploads.len() {
            self.uploads.push(VfxInstanceUpload::default());
        }
        let upload = &mut self.uploads[index];
        upload.key = key;
        upload.reset();
        upload
    }

    fn active_uploads(&self) -> &[VfxInstanceUpload] {
        &self.uploads[..self.upload_count]
    }

    fn active_uploads_empty(&self) -> bool {
        self.upload_count == 0
    }

    /// The keys uploaded this frame in draw order, each with its draw
    /// uniform.
    fn draw_order(&self) -> Vec<(EmitterKey, VfxDrawUniform)> {
        let mut draws: Vec<(EmitterKey, DrawRank, VfxDrawUniform)> = self
            .active_uploads()
            .iter()
            .map(|upload| (upload.key, upload.rank, upload.uniform))
            .collect();
        #[cfg(any(feature = "particles2d", feature = "particles3d"))]
        draws.extend(self.gpu.iter().map(|gpu| (gpu.key, gpu.rank, gpu.uniform)));
        draws.sort_by(|a, b| compare_draws((a.0, a.1), (b.0, b.1)));
        draws
            .into_iter()
            .map(|(key, _, uniform)| (key, uniform))
            .collect()
    }
}
