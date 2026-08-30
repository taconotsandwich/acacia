use super::*;

fn node(name: &str, parent: Option<usize>, scale: f32, attachment: NodeAttachment) -> ModelNode {
    ModelNode {
        name: name.to_string(),
        stable_key: name.to_string(),
        transform: ModelTransform {
            scale: [scale; 3],
            ..ModelTransform::default()
        },
        parent,
        attachment,
    }
}

fn skinned_mesh(skin: usize) -> ModelMesh {
    ModelMesh {
        skin: Some(skin),
        ..ModelMesh::default()
    }
}

#[test]
fn a_default_skin_binds_against_an_identity_node() {
    // `Mat4::default()` is the zero matrix, so a derived `Default` here would
    // collapse every skinned mesh the frontends build with `ModelSkin::default`.
    assert_eq!(ModelSkin::default().node_bind_inverse, Mat4::IDENTITY);
}

#[test]
fn a_node_world_matrix_accumulates_the_whole_parent_chain() {
    // Child first: frontends order nodes by first encounter, not by depth.
    let doc = ModelDocument {
        nodes: vec![
            node("Child", Some(1), 2.0, NodeAttachment::None),
            node("Parent", None, 0.01, NodeAttachment::None),
        ],
        ..Default::default()
    };

    assert_eq!(
        doc.node_world_matrix(0),
        Mat4::from_scale(Vec3::splat(0.02))
    );
    assert_eq!(
        doc.node_world_matrix(1),
        Mat4::from_scale(Vec3::splat(0.01))
    );
}

#[test]
fn a_parent_cycle_stops_instead_of_spinning() {
    let doc = ModelDocument {
        nodes: vec![
            node("A", Some(1), 1.0, NodeAttachment::None),
            node("B", Some(0), 1.0, NodeAttachment::None),
        ],
        ..Default::default()
    };

    // Only the guard keeps this from running forever; the value is meaningless
    // because the document is.
    let _ = doc.node_world_matrix(0);
}

#[test]
fn skin_node_bind_inverses_undo_the_carrying_node() {
    let doc = ModelDocument {
        meshes: vec![skinned_mesh(0), skinned_mesh(1)],
        skins: vec![ModelSkin::default(), ModelSkin::default()],
        nodes: vec![
            node("Group", None, 0.01, NodeAttachment::None),
            node("Body", Some(0), 2.0, NodeAttachment::Mesh { mesh: 0 }),
            node("Cloth", None, 1.0, NodeAttachment::Mesh { mesh: 1 }),
        ],
        ..Default::default()
    };

    let inverses = doc.skin_node_bind_inverses();

    assert_eq!(inverses.len(), 2);
    assert!((doc.node_world_matrix(1) * inverses[0]).abs_diff_eq(Mat4::IDENTITY, 1.0e-5));
    assert_eq!(inverses[1], Mat4::IDENTITY);
}

#[test]
fn an_unattached_skin_keeps_the_frontend_value() {
    let doc = ModelDocument {
        meshes: vec![ModelMesh::default()],
        skins: vec![ModelSkin {
            node_bind_inverse: Mat4::from_scale(Vec3::splat(4.0)),
            ..ModelSkin::default()
        }],
        ..Default::default()
    };

    assert_eq!(
        doc.skin_node_bind_inverses(),
        vec![Mat4::from_scale(Vec3::splat(4.0))]
    );
}
