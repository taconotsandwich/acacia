//! The emitted `Skin` has to carry the inverse of its mesh node's transform.

use acacia_animation3d::Skin;
use acacia_model_import::{ModelTransform, NodeAttachment};
use glam::{Mat4, Vec3};

use super::{emit, no_lod_settings, rigged_document, Emitted};

#[test]
fn the_emitted_skin_cancels_its_mesh_node_transform() {
    // Park the skinned mesh under a scaled, translated parent, the way an FBX
    // unit conversion or an authored group node leaves it.
    let mut doc = rigged_document();
    doc.nodes[0].parent = Some(2);
    doc.nodes.push(acacia_model_import::ModelNode {
        name: "Group".to_string(),
        stable_key: "node/group".to_string(),
        transform: ModelTransform {
            position: [0.0, 4.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [0.01, 0.01, 0.01],
        },
        parent: None,
        attachment: NodeAttachment::None,
    });
    doc.nodes[0].transform = ModelTransform {
        position: [1.0, 0.0, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [2.0, 2.0, 2.0],
    };

    let Emitted {
        _output, result, ..
    } = emit(&doc, &no_lod_settings());
    let skin_output = result
        .outputs
        .iter()
        .find(|output| output.subasset.as_deref() == Some("skin/0.acaciadata"))
        .expect("skin output");
    let bytes = std::fs::read(&skin_output.output_path).unwrap();
    let skin: Skin = acacia_animation3d::asset_codec::decode(&bytes).unwrap();

    let world = Mat4::from_translation(Vec3::new(0.0, 4.0, 0.0))
        * Mat4::from_scale(Vec3::splat(0.01))
        * Mat4::from_translation(Vec3::new(1.0, 0.0, 0.0))
        * Mat4::from_scale(Vec3::splat(2.0));
    assert!(
        (world * skin.node_bind_inverse).abs_diff_eq(Mat4::IDENTITY, 1.0e-5),
        "emitted skin kept its node transform: {:?}",
        skin.node_bind_inverse
    );
}
