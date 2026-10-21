use super::*;

fn tetrahedron() -> Atlas {
    generate(
        &[
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ],
        &[0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3],
        4,
        128,
    )
    .unwrap()
}

fn bytes(atlas: &Atlas) -> Vec<u8> {
    atlas
        .uvs
        .iter()
        .flatten()
        .flat_map(|v| v.to_bits().to_le_bytes())
        .chain(atlas.vertex_sources.iter().flat_map(|v| v.to_le_bytes()))
        .chain(atlas.indices.iter().flat_map(|v| v.to_le_bytes()))
        .chain(atlas.width.to_le_bytes())
        .chain(atlas.height.to_le_bytes())
        .collect()
}

#[test]
fn curved_surface_has_a_portable_parameterization() {
    let mut positions = Vec::new();
    let mut indices = Vec::new();
    for y in 0..7 {
        for x in 0..7 {
            positions.push([
                x as f32 / 8.0,
                y as f32 / 8.0,
                (x * x + y * y) as f32 / 128.0,
            ]);
            if x < 6 && y < 6 {
                let a = y * 7 + x;
                indices.extend_from_slice(&[a, a + 1, a + 7, a + 1, a + 8, a + 7]);
            }
        }
    }
    let atlas = generate(&positions, &indices, 4, 128).unwrap();
    let digest = bytes(&atlas)
        .iter()
        .fold(0xcbf29ce484222325_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
        });
    assert_eq!(
        digest, 11_682_888_782_862_349_543,
        "portable curved atlas byte contract"
    );
}

#[test]
fn generation_is_byte_deterministic_across_concurrent_calls() {
    let expected = bytes(&tetrahedron());
    let digest = expected.iter().fold(0xcbf29ce484222325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
    });
    assert_eq!(
        digest, 14_509_756_981_631_371_536,
        "portable atlas byte contract"
    );
    std::thread::scope(|scope| {
        let jobs: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| bytes(&tetrahedron())))
            .collect();
        for job in jobs {
            assert_eq!(job.join().unwrap(), expected);
        }
    });
}

#[test]
fn invalid_geometry_and_pack_options_are_rejected() {
    let triangle = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    for indices in [&[][..], &[0, 1], &[0, 1, 3], &[0, 0, 1]] {
        assert_eq!(
            generate(&triangle, indices, 4, 128),
            Err(GenerateError::InvalidMesh)
        );
    }
    assert_eq!(
        generate(&[[f32::NAN; 3]; 3], &[0, 1, 2], 4, 128),
        Err(GenerateError::InvalidMesh)
    );
    assert_eq!(
        generate(&triangle, &[0, 1, 2], 8, 16),
        Err(GenerateError::InvalidOptions)
    );
    assert_eq!(
        generate(&triangle, &[0, 1, 2], 0, 8192),
        Err(GenerateError::InvalidOptions)
    );
}

#[test]
fn original_vertex_references_follow_every_index_corner() {
    let atlas = tetrahedron();
    assert_eq!((atlas.width, atlas.height), (128, 128));
    let original = [0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3];
    assert!(atlas.vertex_sources.len() > 4);
    for (&index, source) in atlas.indices.iter().zip(original) {
        assert_eq!(atlas.vertex_sources[index as usize], source);
    }
}
