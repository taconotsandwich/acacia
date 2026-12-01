use super::*;

impl<T> DedupIndex<T>
where
    T: Copy + Eq + Hash,
{
    #[cfg(test)]
    fn keys(&self) -> &[T] {
        &self.keys
    }
}

#[test]
fn dedup_index_assigns_dense_first_appearance_indices() {
    // Distinct keys get 0,1,2..., a repeat returns the prior index, and the
    // backing `keys` vec ends up as the deduped first-appearance order. This
    // is the contract `build_batch_resources` (bindless slot per material)
    // and the `BindlessInstanceSlots` map both depend on agreeing exactly.
    let mut keys = DedupIndex::with_capacity(5);
    assert_eq!(keys.index(10), (0, true));
    assert_eq!(keys.index(20), (1, true));
    assert_eq!(keys.index(10), (0, false)); // repeat -> same slot
    assert_eq!(keys.index(30), (2, true));
    assert_eq!(keys.index(20), (1, false)); // repeat -> same slot
    assert_eq!(keys.keys(), &[10, 20, 30]);

    // Same algorithm over the `(mesh_key, material_key)` batch keys.
    let mut batch_keys = DedupIndex::with_capacity(3);
    assert_eq!(batch_keys.index((1, 5)), (0, true));
    assert_eq!(batch_keys.index((1, 6)), (1, true));
    assert_eq!(batch_keys.index((1, 5)), (0, false));
}

fn dummy_mesh(format: MeshVertexAttributes) -> GpuMesh {
    GpuMesh {
        vertex_buffer: GpuBufferId::PLACEHOLDER,
        index_buffer: GpuBufferId::PLACEHOLDER,
        vertex_count: 4,
        index_count: 6,
        vertex_format: format,
        has_lightmap_uvs: false,
    }
}

#[test]
fn eligible_format_requires_position_normal_uv() {
    assert!(is_eligible_format(&dummy_mesh(MeshVertexAttributes::PositionNormalUv)));
    assert!(!is_eligible_format(&dummy_mesh(MeshVertexAttributes::Position)));
    assert!(!is_eligible_format(&dummy_mesh(MeshVertexAttributes::PositionNormal)));
}
