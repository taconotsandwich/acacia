#[cfg(feature = "editor-package-acacia-timeline")]
fn sprite_scene() -> NodeFile {
    let mut sprite = scene_node("Sprite", None);
    sprite.dimension = Some("2d".into());
    sprite.transform_2d = Some(acacia_node::TransformData2D {
        position: [0.0, 0.0],
        rotation: 0.0,
        scale: [1.0, 1.0],
    });
    NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x2),
            name: "Scene".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![sprite, scene_node("Lamp", None), scene_node("Door", None)],
    }
}

#[cfg(feature = "editor-package-acacia-timeline")]
const TWO_D_AND_ENABLED: &str = r#"
type = "TimelineAsset"
schema = "acacia.timeline.v1"
duration = 4.0

[[tracks]]
id = "position"
name = "Position"
type = "Transform2DPosition"
binding = "Sprite"
[[tracks.clips]]
id = "c0"
start = 0.0
duration = 4.0
interpolation = "Linear"
keyframes = [{ time = 0.0, value = [0.0, 0.0] }, { time = 4.0, value = [8.0, 4.0] }]

[[tracks]]
id = "rotation"
name = "Rotation"
type = "Transform2DRotation"
binding = "Sprite"
[[tracks.clips]]
id = "c1"
start = 0.0
duration = 4.0
interpolation = "Linear"
keyframes = [{ time = 0.0, value = 0.0 }, { time = 4.0, value = 2.0 }]

[[tracks]]
id = "scale"
name = "Scale"
type = "Transform2DScale"
binding = "Sprite"
[[tracks.clips]]
id = "c2"
start = 0.0
duration = 4.0
interpolation = "Linear"
keyframes = [{ time = 0.0, value = [1.0, 1.0] }, { time = 4.0, value = [3.0, 5.0] }]

[[tracks]]
id = "activation"
name = "Activation"
type = "Activation"
binding = "Lamp"
[[tracks.clips]]
id = "c3"
start = 1.0
duration = 2.0
active_when_in_clip = false

[[tracks]]
id = "control"
name = "Control"
type = "Control"
binding = "Sprite"
[[tracks.clips]]
id = "c4"
start = 1.0
duration = 2.0
binding = "Door"
mode = "EnableEntity"
"#;

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn a_scrub_shows_two_d_transforms_and_enabled_state_on_the_scene() {
    let table = toml::from_str::<acacia_binary::Table>(TWO_D_AND_ENABLED).unwrap();

    let mut scene = sprite_scene();
    crate::state::normalize_active_components(&mut scene.nodes[2].components, false);
    let authored_door = scene.nodes[2].components.clone();
    apply_timeline_sample(&mut scene, &sample_timeline_table(&table, 2.0));
    let sprite = scene.nodes[0].transform_2d.as_ref().unwrap();
    assert_eq!(sprite.position, [4.0, 2.0]);
    assert!((sprite.rotation - 1.0).abs() < 1e-5);
    assert_eq!(sprite.scale, [2.0, 3.0]);
    assert!(
        scene.nodes[1]
            .components
            .contains_key(crate::state::DISABLED_COMPONENT_KEY),
        "an activation clip can hold its node off"
    );
    assert!(
        !scene.nodes[2]
            .components
            .contains_key(crate::state::DISABLED_COMPONENT_KEY),
        "a control clip turns its target on"
    );

    // Outside their clips neither says anything, so the scene holds what it was
    // authored with.
    let mut scene = sprite_scene();
    crate::state::normalize_active_components(&mut scene.nodes[2].components, false);
    apply_timeline_sample(&mut scene, &sample_timeline_table(&table, 3.5));
    assert!(
        !scene.nodes[1]
            .components
            .contains_key(crate::state::DISABLED_COMPONENT_KEY)
    );
    assert_eq!(scene.nodes[2].components, authored_door);
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn a_two_d_value_never_lands_on_a_node_of_another_dimension() {
    let table = toml::from_str::<acacia_binary::Table>(TWO_D_AND_ENABLED).unwrap();
    let mut scene = sprite_scene();
    scene.nodes[0].transform_2d = None;
    scene.nodes[0].transform_3d = Some(acacia_node::TransformData3D {
        position: [9.0, 9.0, 9.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0, 1.0, 1.0],
    });
    apply_timeline_sample(&mut scene, &sample_timeline_table(&table, 2.0));
    assert!(scene.nodes[0].transform_2d.is_none());
    assert_eq!(
        scene.nodes[0].transform_3d.as_ref().unwrap().position,
        [9.0, 9.0, 9.0]
    );
}
