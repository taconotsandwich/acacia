use super::*;
use crate::session::overlay_live_transforms;

#[test]
fn overlay_live_transforms_matches_by_id_for_2d_even_with_duplicate_names() {
    let id = uuid::Uuid::from_u128(0x101);
    let other = uuid::Uuid::from_u128(0x202);
    let mut authored = test_node_file(vec![
        test_node_2d(id, "Player", [0.0, 0.0]),
        test_node_2d(other, "Player", [9.0, 9.0]),
    ]);
    let live = test_node_file(vec![
        test_node_2d(other, "Player", [8.0, 8.0]),
        test_node_2d(id, "Player", [4.0, 5.0]),
    ]);

    overlay_live_transforms(&mut authored, &live);

    assert_eq!(
        authored.nodes[0].transform_2d.as_ref().unwrap().position,
        [4.0, 5.0]
    );
    assert_eq!(
        authored.nodes[1].transform_2d.as_ref().unwrap().position,
        [8.0, 8.0]
    );
}

#[test]
fn overlay_live_transforms_matches_by_id_for_3d() {
    let id = uuid::Uuid::from_u128(0x303);
    let mut authored = test_node_file(vec![test_node_3d(id, "Camera", [0.0, 0.0, 0.0])]);
    let live = test_node_file(vec![test_node_3d(id, "Camera", [1.0, 2.0, 3.0])]);

    overlay_live_transforms(&mut authored, &live);

    assert_eq!(
        authored.nodes[0].transform_3d.as_ref().unwrap().position,
        [1.0, 2.0, 3.0]
    );
}
