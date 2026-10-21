use super::*;
use crate::{ModelInfluence, ModelMesh, ModelMorph, ModelSkin};

#[test]
fn split_vertices_preserve_shared_skin_influences_and_morph_deltas() {
    let mesh = ModelMesh {
        positions: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ],
        indices: vec![0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3],
        skin: Some(0),
        morph_targets: vec![0],
        ..ModelMesh::default()
    };
    let document = ModelDocument {
        meshes: vec![mesh.clone(), mesh],
        skins: vec![ModelSkin {
            influences: (0..4)
                .map(|i| ModelInfluence {
                    joints: vec![i],
                    weights: vec![1.0],
                })
                .collect(),
            ..ModelSkin::default()
        }],
        morphs: vec![ModelMorph {
            name: "Shape".into(),
            default_weight: 0.25,
            position_deltas: (0..4).map(|i| [i as f32, 0.0, 0.0]).collect(),
            normal_deltas: (0..4).map(|i| [0.0, i as f32, 0.0]).collect(),
        }],
        ..ModelDocument::default()
    };
    let mut settings = ModelImportSettings::default();
    settings.lightmap_uvs.generate_lightmap_uvs = true;
    settings.lightmap_uvs.resolution = 128;
    let generated = prepare(&document, &settings).unwrap();
    for mesh in &generated.meshes {
        let skin = &generated.skins[mesh.skin.unwrap()];
        let morph = &generated.morphs[mesh.morph_targets[0]];
        assert!(mesh.positions.len() > 4);
        assert_eq!(skin.influences.len(), mesh.positions.len());
        assert_eq!(morph.position_deltas.len(), mesh.positions.len());
        for (i, position) in mesh.positions.iter().enumerate() {
            let original = document.meshes[0]
                .positions
                .iter()
                .position(|p| p == position)
                .unwrap();
            assert_eq!(
                skin.influences[i].joints,
                document.skins[0].influences[original].joints
            );
            assert_eq!(
                skin.influences[i].weights,
                document.skins[0].influences[original].weights
            );
            assert_eq!(
                morph.position_deltas[i],
                document.morphs[0].position_deltas[original]
            );
            assert_eq!(
                morph.normal_deltas[i],
                document.morphs[0].normal_deltas[original]
            );
        }
    }
    assert_eq!(document.meshes[0].positions.len(), 4);
    assert_ne!(generated.meshes[0].skin, generated.meshes[1].skin);
}
