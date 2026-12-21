use super::*;
#[cfg(feature = "animation")]
use acacia_animation3d::{AnimationClip, Skeleton, Skin};
use acacia_loader::{AssetLoader as _, LoadContext};
use acacia_mesh::{Mesh, MeshLoader};

fn mesh_outputs(result: &ImportResult) -> Vec<&ImportOutput> {
    result
        .outputs
        .iter()
        .filter(|output| {
            output.type_name == "acacia.mesh.mesh"
                && output
                    .subasset
                    .as_deref()
                    .map(|label| label.starts_with("mesh/"))
                    .unwrap_or(true)
        })
        .collect()
}

fn decode_mesh(output: &ImportOutput) -> Mesh {
    let bytes = fs::read(&output.output_path).unwrap();
    let mut ctx = LoadContext::new(AssetId::new());
    MeshLoader.load(&bytes, &mut ctx).unwrap()
}

#[test]
fn cube_primary_mesh_geometry() {
    let Imported { result, _cache, .. } = import_fixture("cube.fbx");

    // Mesh 0 is primary; the material is now a sub-asset.
    let primary = &result.outputs[0];
    assert_eq!(primary.subasset, None);
    assert_eq!(primary.type_name, "acacia.mesh.mesh");
    assert_eq!(
        by_subasset(&result, "material/0.acaciadata").type_name,
        "acacia.material.pbrmaterial"
    );

    // One mesh asset (excluding any LOD sub-assets).
    assert_eq!(mesh_outputs(&result).len(), 1);

    let mesh = decode_mesh(primary);
    // Six quads triangulate to 12 triangles = 36 corner indices; each face
    // has its own generated normal, so the eight cube corners split into 24
    // deduplicated vertices.
    assert_eq!(mesh.indices().len(), 36);
    assert_eq!(mesh.positions().len(), 24);
}

#[test]
fn multi_material_splits_into_two_mesh_assets() {
    let Imported { result, _cache, .. } = import_fixture("multi_material.fbx");

    let meshes = mesh_outputs(&result);
    assert_eq!(meshes.len(), 2, "expected one mesh asset per material slot");
    // Three faces each -> 6 triangles -> 18 indices per split.
    for output in meshes {
        assert_eq!(decode_mesh(output).indices().len(), 18);
    }
}

#[test]
#[cfg(feature = "animation")]
fn skinned_skeleton_skin_and_clips() {
    let Imported {
        asset_id,
        result,
        _cache,
    } = import_fixture("skinned.fbx");

    // Mesh is primary under the mesh feature.
    assert_eq!(result.outputs[0].type_name, "acacia.mesh.mesh");

    let skeleton: Skeleton = acacia_animation3d::asset_codec::decode(
        &fs::read(&by_subasset(&result, "skeleton.acaciadata").output_path).unwrap(),
    )
    .unwrap();
    assert_eq!(acacia_animation3d::engine::skeleton_bone_count(&skeleton), 2);
    assert_eq!(
        acacia_animation3d::engine::skeleton_bone_names(&skeleton),
        &["Root".to_string(), "Child".to_string()]
    );
    assert_eq!(acacia_animation3d::engine::skeleton_parent_indices(&skeleton), &[-1, 0]);

    // Two clips with the two takes' durations.
    let clip0: AnimationClip = acacia_animation3d::asset_codec::decode(
        &fs::read(&by_subasset(&result, "animation/0.acaciadata").output_path).unwrap(),
    )
    .unwrap();
    let clip1: AnimationClip = acacia_animation3d::asset_codec::decode(
        &fs::read(&by_subasset(&result, "animation/1.acaciadata").output_path).unwrap(),
    )
    .unwrap();
    assert!((clip0.duration() - 1.0).abs() < 1e-3, "clip0 dur {}", clip0.duration());
    assert!((clip1.duration() - 0.5).abs() < 1e-3, "clip1 dur {}", clip1.duration());
    assert!(
        !acacia_animation3d::engine::clip_tracks(&clip0)
            .resident()
            .unwrap()
            .bones
            .is_empty()
    );

    // The graph wires the skeleton and clip 0.
    let graph = by_subasset(&result, "animation/graph.acaciadata");
    let skeleton_id = AssetId::subasset(asset_id, "skeleton.acaciadata");
    let clip0_id = AssetId::subasset(asset_id, "animation/0.acaciadata");
    assert_eq!(graph.dependencies, vec![skeleton_id, clip0_id]);

    // The skin's shared vertex (control point 2) is influenced by both bones
    // with weights that renormalize to 0.5 / 0.5, while a corner welded to a
    // single bone stays fully weighted.
    let skin: Skin = acacia_animation3d::asset_codec::decode(
        &fs::read(&by_subasset(&result, "skin/0.acaciadata").output_path).unwrap(),
    )
    .unwrap();
    let influences = acacia_animation3d::engine::skin_influences(&skin);
    assert_eq!(influences.len(), 4);
    let solo = &influences[0];
    assert!((acacia_core::engine::skin_influence_weights(&solo)[0] - 1.0).abs() < EPS);
    let shared = &influences[2];
    assert_eq!(
        [
            acacia_core::engine::skin_influence_joints(&shared)[0],
            acacia_core::engine::skin_influence_joints(&shared)[1]
        ],
        [0, 1]
    );
    assert!((acacia_core::engine::skin_influence_weights(&shared)[0] - 0.5).abs() < EPS);
    assert!((acacia_core::engine::skin_influence_weights(&shared)[1] - 0.5).abs() < EPS);
}
