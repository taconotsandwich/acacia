use crate::{EditorGizmos, EditorPluginSession, GizmoMarkerShape, GizmoTarget, GizmoType, draw_gizmo, json};

struct Turret;

#[draw_gizmo(Turret, selected, component_id = "game::Turret")]
fn aim(target: GizmoTarget<Turret>, kind: GizmoType) {
    assert!(kind.contains(GizmoType::SELECTED));
    assert_eq!(target.node(), "selected");
    assert_eq!(target.rotation(), [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(target.scale(), [1.0; 3]);
    assert_eq!(target.get::<Vec<i32>>("counts").unwrap(), [2, 3]);
    assert!(target.get::<bool>("range").is_err());
    assert!(target.get::<f32>("missing").is_err());
    let position = target.position();
    let to = [
        position[0] + target.get::<f32>("range").unwrap(),
        position[1],
        position[2],
    ];
    EditorGizmos::draw_line(position, to, Some([1.0, 0.0, 0.0, 1.0])).unwrap();
}

#[draw_gizmo(Turret, selected, not_selected, component_id = "game::Turret")]
fn radius(target: GizmoTarget<Turret>, kind: GizmoType) {
    assert!(kind.contains(if target.node() == "selected" {
        GizmoType::SELECTED
    } else {
        GizmoType::NOT_SELECTED
    }));
    EditorGizmos::draw_wire_sphere(target.position(), target.get("range").unwrap(), None).unwrap();
}

#[draw_gizmo(Turret, selected, component_id = "game::Turret")]
fn broken(target: GizmoTarget<Turret>, _: GizmoType) {
    EditorGizmos::draw_wire_cube(target.position(), [1.0; 3], None).unwrap();
    panic!("drawer failed after drawing");
}

fn batch() -> crate::Value {
    json!({"component": "game::Turret", "targets": [
        {"node": "selected", "selected": true, "position": [10,2,0], "rotation": [0,0,0,1], "scale": [1,1,1], "fields": {"range": 4.0, "counts": [2,3]}},
        {"node": "other", "selected": false, "position": [10,0,0], "rotation": [0,0,0,1], "scale": [1,1,1], "fields": {"range": 1.5}}
    ], "runs": [
        {"typeName": module_path!(), "method": "aim", "targets": [0]},
        {"typeName": module_path!(), "method": "broken", "targets": [0]},
        {"typeName": module_path!(), "method": "radius", "targets": [0,1]}
    ]})
}

#[test]
fn drawers_read_authored_fields_and_discard_only_the_failed_invocation() {
    let session = EditorPluginSession::new(|_, _| panic!("gizmos do not need host services"));
    let result = session.call("gizmos", &batch()).unwrap();
    let shapes = result["shapes"].as_array().unwrap();
    assert_eq!(shapes.len(), 3);
    assert_eq!(
        shapes[0],
        json!({"kind": "line", "from": [10.0,2.0,0.0], "to": [14.0,2.0,0.0], "color": [1.0,0.0,0.0,1.0]})
    );
    assert_eq!(shapes[1]["kind"], "wireSphere");
    assert_eq!(shapes[1]["radius"], 4.0);
    assert_eq!(shapes[2]["radius"], 1.5);
    let default_color: [f32; 4] = serde_json::from_value(shapes[2]["color"].clone()).unwrap();
    assert_eq!(default_color, crate::gizmos::DEFAULT_COLOR);
    assert_eq!(result["errors"].as_array().unwrap().len(), 1);
    assert!(result["errors"][0].as_str().unwrap().contains("drawer failed"));
    assert!(EditorGizmos::draw_line([0.0; 3], [1.0; 3], None).is_err());
    assert!(
        std::thread::spawn(|| EditorGizmos::draw_wire_sphere([0.0; 3], 1.0, None).is_err())
            .join()
            .unwrap()
    );
    session.shutdown();
    assert!(session.call("gizmos", &batch()).is_err());
}

#[test]
fn malformed_batches_fail_without_leaking_the_drawing_scope() {
    let session = EditorPluginSession::new(|_, _| Ok(json!(null)));
    let mut request = batch();
    request["runs"][0]["targets"] = json!([99]);
    assert!(session.call("gizmos", &request).is_err());
    let mut request = batch();
    request["targets"][0]["fields"]["range"] = json!(null);
    let result = session.call("gizmos", &request).unwrap();
    assert_eq!(result["shapes"].as_array().unwrap().len(), 1);
    assert_eq!(result["errors"].as_array().unwrap().len(), 3);
    let mut request = batch();
    request["component"] = json!("other::Turret");
    let result = session.call("gizmos", &request).unwrap();
    assert!(result["shapes"].as_array().unwrap().is_empty());
    assert_eq!(result["errors"].as_array().unwrap().len(), 4);
    assert!(EditorGizmos::draw_wire_cube([0.0; 3], [1.0; 3], None).is_err());
}

struct Lamp;

#[draw_gizmo(Lamp, selected, component_id = "game::Lamp")]
fn outline(target: GizmoTarget<Lamp>, _: GizmoType) {
    let (center, rotation) = (target.position(), target.rotation());
    EditorGizmos::draw_wire_box(center, rotation, [1.0, 2.0, 3.0], None).unwrap();
    EditorGizmos::draw_wire_disc(center, [0.0, 0.0, 1.0], 0.5, None).unwrap();
    EditorGizmos::draw_wire_rect(center, rotation, [2.0, 1.0], None).unwrap();
    EditorGizmos::draw_point(center, Some([0.0, 0.0, 1.0, 1.0])).unwrap();
    assert!(EditorGizmos::draw_wire_disc(center, [0.0; 3], 0.5, None).is_err());
    assert!(EditorGizmos::draw_wire_rect(center, [0.0; 4], [1.0; 2], None).is_err());
    assert!(EditorGizmos::draw_wire_box(center, [f32::NAN, 0.0, 0.0, 1.0], [1.0; 3], None).is_err());
}

#[test]
fn drawers_send_boxes_discs_rects_and_points() {
    let session = EditorPluginSession::new(|_, _| panic!("gizmos do not need host services"));
    let request = json!({"component": "game::Lamp", "targets": [
        {"node": "lamp", "selected": true, "position": [1,2,3], "rotation": [0,0,0,1], "scale": [1,1,1], "fields": {}}
    ], "runs": [{"typeName": module_path!(), "method": "outline", "targets": [0]}]});
    let result = session.call("gizmos", &request).unwrap();
    assert_eq!(result["errors"], json!([]));
    let text = result["shapes"][0]["color"].clone();
    let default_color: [f32; 4] = serde_json::from_value(text.clone()).unwrap();
    assert_eq!(default_color, crate::gizmos::DEFAULT_COLOR);
    assert_eq!(
        result["shapes"],
        json!([
            {"kind": "wireBox", "center": [1.0,2.0,3.0], "rotation": [0.0,0.0,0.0,1.0], "size": [1.0,2.0,3.0], "color": text},
            {"kind": "wireDisc", "center": [1.0,2.0,3.0], "normal": [0.0,0.0,1.0], "radius": 0.5, "color": text},
            {"kind": "wireRect", "center": [1.0,2.0,3.0], "rotation": [0.0,0.0,0.0,1.0], "size": [2.0,1.0], "color": text},
            {"kind": "point", "position": [1.0,2.0,3.0], "color": [0.0,0.0,1.0,1.0]}
        ])
    );
    assert!(EditorGizmos::draw_point([0.0; 3], None).is_err());
    session.shutdown();
}

#[draw_gizmo(Lamp, selected, component_id = "game::RichLamp")]
fn extended_outline(target: GizmoTarget<Lamp>, _: GizmoType) {
    let (center, rotation) = (target.position(), target.rotation());
    EditorGizmos::draw_box(center, rotation, [1.0, 2.0, 3.0], None).unwrap();
    EditorGizmos::draw_sphere(center, 1.5, None).unwrap();
    EditorGizmos::draw_arrow(center, [center[0], center[1] + 2.0, center[2]], 0.3, None).unwrap();
    EditorGizmos::draw_arc(center, [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], 1.0, 1.57, None).unwrap();
    EditorGizmos::draw_capsule(center, rotation, 0.5, 2.0, None).unwrap();
    EditorGizmos::draw_cylinder(center, rotation, 0.5, 2.0, None).unwrap();
    EditorGizmos::draw_cone(center, [0.0, 1.0, 0.0], 0.5, 1.0, None).unwrap();
    EditorGizmos::draw_polyline(&[center, [2.0, 3.0, 4.0]], true, None).unwrap();
    EditorGizmos::draw_cross(center, 1.0, None).unwrap();
    EditorGizmos::draw_axes(center, rotation, 1.0).unwrap();
    EditorGizmos::draw_marker(center, 8.0, GizmoMarkerShape::Diamond, None).unwrap();
    EditorGizmos::draw_label(center, "Lamp", None).unwrap();
    assert!(EditorGizmos::draw_cone(center, [0.0; 3], 0.5, 1.0, None).is_err());
    assert!(EditorGizmos::draw_arc(center, [0.0, 1.0, 0.0], [0.0; 3], 1.0, 1.0, None).is_err());
}

#[test]
fn drawers_send_extended_gizmo_shapes() {
    let session = EditorPluginSession::new(|_, _| panic!("gizmos do not need host services"));
    let request = json!({"component": "game::RichLamp", "targets": [
        {"node": "lamp", "selected": true, "position": [1,2,3], "rotation": [0,0,0,1], "scale": [1,1,1], "fields": {}}
    ], "runs": [{"typeName": module_path!(), "method": "extended_outline", "targets": [0]}]});
    let result = session.call("gizmos", &request).unwrap();
    assert_eq!(result["errors"], json!([]));
    let kinds: Vec<_> = result["shapes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "box", "sphere", "arrow", "arc", "capsule", "cylinder", "cone", "polyline", "cross", "axes", "marker",
            "label"
        ]
    );
    assert_eq!(result["shapes"][10]["shape"], "diamond");
    session.shutdown();
}
