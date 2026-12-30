use acacia_mesh::Mesh;

/// Surface-frame kernel flag: rebuild normals from the deformed positions.
pub(super) const FLAG_REGENERATE_NORMALS: u32 = 1;
/// Surface-frame kernel flag: read positions from the stream and write them out.
pub(super) const FLAG_POSITION_STREAM: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct SurfaceFrameParams {
    pub(super) vertex_count: u32,
    pub(super) vertex_words: u32,
    pub(super) flags: u32,
    /// First vertex whose tangent is generated; earlier ones keep theirs.
    pub(super) generated_start: u32,
    pub(super) triangle_offset: u32,
    pub(super) padding: [u32; 3],
}

/// Vertex-to-triangle adjacency in one word buffer, built once per mesh.
///
/// Words `0..=vertex_count` hold each vertex's range into the incident
/// triangle list that follows them. That list names, in ascending order, one
/// triangle per corner the vertex occupies. The triangles' three corners
/// start at `triangle_offset`. Triangles follow the CPU normal and tangent
/// generators: indexed meshes read whole index triples, unindexed ones read
/// consecutive vertex triples, and a triangle with an out-of-range corner is
/// left out.
pub(super) struct MeshTopology {
    pub(super) words: Vec<u32>,
    pub(super) triangle_offset: u32,
}

impl MeshTopology {
    pub(super) fn new(mesh: &Mesh) -> Option<Self> {
        let vertex_count = mesh.vertex_count();
        let triangles = triangles(mesh);
        let mut counts = vec![0_u32; vertex_count + 1];
        for corner in triangles.iter().flatten() {
            counts[*corner as usize + 1] += 1;
        }
        for vertex in 0..vertex_count {
            counts[vertex + 1] += counts[vertex];
        }
        let reference_count = triangles.len() * 3;
        let triangle_offset = u32::try_from(vertex_count + 1 + reference_count).ok()?;
        let mut words = Vec::with_capacity(triangle_offset as usize + reference_count);
        words.extend_from_slice(&counts);
        words.resize(triangle_offset as usize, 0);
        let mut next = counts;
        for (triangle, corners) in triangles.iter().enumerate() {
            for &corner in corners {
                let slot = &mut next[corner as usize];
                words[vertex_count + 1 + *slot as usize] = triangle as u32;
                *slot += 1;
            }
        }
        words.extend(triangles.into_iter().flatten());
        Some(Self { words, triangle_offset })
    }
}

fn triangles(mesh: &Mesh) -> Vec<[u32; 3]> {
    let vertex_count = mesh.vertex_count();
    let indices = acacia_mesh::engine::indices(mesh);
    if indices.is_empty() {
        return (0..vertex_count.saturating_sub(2))
            .step_by(3)
            .map(|first| [first as u32, first as u32 + 1, first as u32 + 2])
            .collect();
    }
    indices
        .as_chunks::<3>()
        .0
        .iter()
        .copied()
        .filter(|corners| corners.iter().all(|&corner| (corner as usize) < vertex_count))
        .collect()
}

#[cfg(test)]
#[path = "../tests/skinned_mesh/topology.rs"]
mod tests;
