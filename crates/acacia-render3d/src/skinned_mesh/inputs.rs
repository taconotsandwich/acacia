use acacia_core::SkinInfluence;
use acacia_core::engine::ToGlam;
use acacia_gpu::{BufferStore, FrameUploadBatch, GpuBufferId, GpuError};
use acacia_mesh::{Mesh, SURFACE_VERTEX_STRIDE};
use acacia_rhi::BufferUsages;

use super::{MorphTargetSet, MorphWeight, SkinnedMeshRenderer};

/// A joint word and a weight word per skin influence.
const INFLUENCE_WORDS: usize = 2;
const WEIGHT_WORDS: usize = 2;
const MATRIX_WORDS: usize = 16;

/// The kernel copies the output to the previous buffer before deforming.
pub(super) const FLAG_HISTORY: u32 = 1;
/// The kernel blends the morphed vertex through the skin matrices.
pub(super) const FLAG_SKINNED: u32 = 2;

pub(super) const VERTEX_WORDS: u32 = (SURFACE_VERTEX_STRIDE / size_of::<u32>() as u64) as u32;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct DeformationParams {
    pub(super) vertex_count: u32,
    pub(super) matrix_count: u32,
    pub(super) matrix_offset: u32,
    pub(super) vertex_words: u32,
    pub(super) morph_offset: u32,
    pub(super) morph_count: u32,
    pub(super) morph_vertex_count: u32,
    pub(super) flags: u32,
}

/// Word offsets of the per-entity input buffer: skin influences, then the
/// active (target, weight) pairs, then the skin matrices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DeformationInputLayout {
    pub(super) influence_words: usize,
    pub(super) morph_words: usize,
    pub(super) matrix_words: usize,
    pub(super) total_words: usize,
}

impl DeformationInputLayout {
    /// The skin influences take `influence_section` words from the start of
    /// the buffer, as [`pack_influences`] lays them out.
    pub(super) fn new(influence_section: usize, morph_capacity: usize, matrix_count: usize) -> Self {
        let influence_words = 0;
        let morph_words = influence_section;
        let matrix_words = morph_words + morph_capacity * WEIGHT_WORDS;
        // A binding is never empty, so an input-free entry keeps one word.
        let total_words = (matrix_words + matrix_count * MATRIX_WORDS).max(1);
        Self {
            influence_words,
            morph_words,
            matrix_words,
            total_words,
        }
    }

    pub(super) fn total_bytes(self) -> usize {
        self.total_words * size_of::<u32>()
    }
}

/// What one deformed mesh reads: the renderer's inputs, which follow the base
/// mesh's vertex order, as the drawn mesh's `vertex_count` vertices take
/// them. A LOD level reads the influences of its source vertices and the
/// renderer's morph targets gathered onto it.
#[derive(Clone, Copy)]
pub(super) struct DeformInputs<'a> {
    pub(super) renderer: &'a SkinnedMeshRenderer,
    pub(super) vertex_count: usize,
    pub(super) source_vertices: Option<&'a [u32]>,
    pub(super) morph_targets: Option<&'a MorphTargetSet>,
}

impl<'a> DeformInputs<'a> {
    /// The skin influences of drawn vertex `vertex`: those of its source
    /// vertex, which [`reads_base_vertices`] checked against the renderer's
    /// influences.
    pub(super) fn vertex_influences(&self, vertex: usize) -> &'a [SkinInfluence] {
        let source = self.source_vertices.map_or(vertex, |sources| sources[vertex] as usize);
        self.renderer.skin_influences().vertex(source).unwrap_or_default()
    }

    /// The words [`pack_influences`] packs the drawn vertices' influences in.
    pub(super) fn influence_section_words(&self) -> usize {
        let influences: usize = (0..self.vertex_count)
            .map(|vertex| self.vertex_influences(vertex).len())
            .sum();
        self.vertex_count + 1 + influences * INFLUENCE_WORDS
    }
}

/// Skinned and unskinned deformation both run the same kernel; skinning is on
/// unless the renderer has neither matrices nor influences.
pub(super) fn is_skinned(renderer: &SkinnedMeshRenderer) -> bool {
    !renderer.skin_matrices().is_empty() || renderer.skin_influences().vertex_count() != 0
}

/// Whether each vertex of `mesh` reads one vertex of `base`, the mesh whose
/// vertex order `renderer`'s inputs follow: `mesh` is `base` itself without
/// `source_vertices`, or a LOD level whose `source_vertices` name a base
/// vertex for each of its vertices. A skin holds one influence per base
/// vertex, at every level.
pub(super) fn reads_base_vertices(
    base: &Mesh,
    mesh: &Mesh,
    renderer: &SkinnedMeshRenderer,
    source_vertices: Option<&[u32]>,
) -> bool {
    let vertex_count = mesh.vertex_count();
    let base_count = base.vertex_count();
    let mapped = match source_vertices {
        None => vertex_count == base_count,
        Some(sources) => sources.len() == vertex_count && sources.iter().all(|&source| (source as usize) < base_count),
    };
    vertex_count != 0 && mapped && (!is_skinned(renderer) || renderer.skin_influences().vertex_count() == base_count)
}

/// Whether `renderer` can deform `mesh`, which reads `base`'s vertices as
/// [`reads_base_vertices`] says.
pub(super) fn valid_deformation_inputs(
    base: &Mesh,
    mesh: &Mesh,
    renderer: &SkinnedMeshRenderer,
    source_vertices: Option<&[u32]>,
) -> bool {
    // Morph extents are finite exactly when every delta and weighted sum is,
    // and the input buffer holds at most one weight per target.
    if !reads_base_vertices(base, mesh, renderer, source_vertices)
        || renderer
            .morphs
            .as_ref()
            .is_some_and(|morphs| morphs.bounds.is_none() || morphs.weights.len() > morphs.targets.target_count())
    {
        return false;
    }
    if !is_skinned(renderer) {
        return true;
    }
    // Weights are finite and not negative by construction; a vertex whose
    // weights are all zero has nothing to blend.
    let matrix_count = renderer.skin_matrices().len();
    let influences = renderer.skin_influences();
    renderer
        .skin_matrices()
        .iter()
        .all(|matrix| matrix.to_glam().to_cols_array().iter().all(|value| value.is_finite()))
        && (0..influences.vertex_count()).all(|vertex| {
            let mut total = 0.0;
            for influence in influences.vertex(vertex).unwrap_or_default() {
                if influence.weight > 0.0 {
                    if usize::from(influence.joint) >= matrix_count {
                        return false;
                    }
                    total += influence.weight;
                }
            }
            total > f32::EPSILON
        })
}

/// The drawn vertices' skin influences as the kernel reads them from the
/// start of the input buffer: word `v` is where vertex `v`'s influences
/// start and word `v + 1` where they end, then each influence's joint and
/// weight bits, vertex after vertex.
pub(super) fn pack_influences(deform: &DeformInputs<'_>) -> Vec<u32> {
    let mut words = Vec::with_capacity(deform.influence_section_words());
    let mut start = deform.vertex_count + 1;
    for vertex in 0..deform.vertex_count {
        words.push(start as u32);
        start += deform.vertex_influences(vertex).len() * INFLUENCE_WORDS;
    }
    words.push(start as u32);
    for vertex in 0..deform.vertex_count {
        for influence in deform.vertex_influences(vertex) {
            words.extend([u32::from(influence.joint), influence.weight.to_bits()]);
        }
    }
    words
}

pub(super) fn pack_weights(weights: &[MorphWeight]) -> Vec<u32> {
    weights
        .iter()
        .flat_map(|weight| [weight.target, weight.weight.to_bits()])
        .collect()
}

pub(super) fn pack_matrices(matrices: &[acacia_core::Matrix4x4]) -> Vec<u32> {
    let mut words = Vec::with_capacity(matrices.len() * MATRIX_WORDS);
    for matrix in matrices {
        words.extend(matrix.to_array().map(f32::to_bits));
    }
    words
}

pub(super) fn deform_output_usages() -> BufferUsages {
    BufferUsages::VERTEX
        .union(BufferUsages::STORAGE)
        .union(BufferUsages::COPY_SRC)
}

pub(super) fn deform_input_usages() -> BufferUsages {
    BufferUsages::STORAGE.union(BufferUsages::COPY_DST)
}

pub(super) fn deform_params_usages() -> BufferUsages {
    BufferUsages::UNIFORM.union(BufferUsages::COPY_DST)
}

pub(super) fn word_byte_offset(word_offset: usize) -> u64 {
    (word_offset * size_of::<u32>()) as u64
}

pub(super) fn queue_words(
    uploads: &mut FrameUploadBatch,
    buffers: &BufferStore,
    handle: GpuBufferId,
    word_offset: usize,
    words: &[u32],
) -> Result<(), GpuError> {
    if words.is_empty() {
        return Ok(());
    }
    uploads.write(
        buffers,
        handle,
        word_byte_offset(word_offset),
        bytemuck::cast_slice(words),
    )
}
