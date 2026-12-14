use super::*;

#[test]
fn load_scene_passes_nonempty_obj_mtl_data_to_ufbx() {
    let obj = b"mtllib brick.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nusemtl Brick\nf 1 2 3\n";
    let mtl = b"newmtl Brick\nKd 1 0.25 0.5\n".to_vec();

    let scene =
        load_scene(obj, 1.0, Some(Path::new("brick.obj")), Some(mtl), "obj-test").expect("load OBJ with inline MTL");

    assert_eq!(scene.materials.len(), 1);
    let mat = &scene.materials[0];
    assert_eq!(mat.element.name.as_ref(), "Brick");
    assert!(mat.pbr.base_color.has_value);
    assert!((mat.pbr.base_color.value_vec4.x - 1.0).abs() < 1e-6);
    assert!((mat.pbr.base_color.value_vec4.y - 0.25).abs() < 1e-6);
    assert!((mat.pbr.base_color.value_vec4.z - 0.5).abs() < 1e-6);

    let empty_mtl_scene = load_scene(
        b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n",
        1.0,
        Some(Path::new("plain.obj")),
        Some(Vec::new()),
        "obj-test",
    )
    .expect("load plain OBJ with empty MTL buffer");
    assert!(empty_mtl_scene.materials.is_empty());
}
