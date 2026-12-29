use super::*;

#[test]
fn target_paths_read_and_replace_nested_members_and_list_elements_without_partial_edits() {
    let mut target = InspectorTarget::new(json!({"settings":{"points":[[1,2,3]]},"Count":1})).unwrap();
    assert_eq!(target.get::<[i32; 3]>("settings.points[0]").unwrap(), [1, 2, 3]);
    target.set("settings.points[0]", [4, 5, 6]).unwrap();
    assert_eq!(target.edits[0], json!({"path":"settings.points[0]","value":[4,5,6]}));
    assert!(target.set("settings.points[4]", [7, 8, 9]).is_err());
    assert!(target.set("Count", f32::NAN).is_err());
    assert_eq!(target.get::<[i32; 3]>("settings.points[0]").unwrap(), [4, 5, 6]);
    assert_eq!(target.get::<i32>("settings.points[0][2]").unwrap(), 6);
    assert!(matches!(
        target.path("settings..points"),
        Err(InspectorTargetError::InvalidPath { ref path }) if path == "settings..points"
    ));
    assert!(matches!(
        target.get::<i32>("settings.missing_field"),
        Err(InspectorTargetError::MissingField { ref field }) if field == "settings.missing_field"
    ));
    assert_eq!(target.edits.len(), 1);
}

#[test]
fn target_reads_and_writes_color_as_rgba_array_and_structured_lists() {
    let mut target = InspectorTarget::new(json!({
        "tint3": [0.25, 0.5, 0.75],
        "tint4": [0.25, 0.5, 0.75, 0.5],
        "points": [[0.0, 1.0, 2.0]],
        "cfg": {"enabled": false}
    }))
    .unwrap();
    assert_eq!(
        target.get::<acacia_core::Color>("tint3").unwrap(),
        acacia_core::Color::new(0.25, 0.5, 0.75, 1.0)
    );
    assert_eq!(
        target.get::<acacia_core::Color>("tint4").unwrap(),
        acacia_core::Color::new(0.25, 0.5, 0.75, 0.5)
    );
    target
        .set("tint3", acacia_core::Color::new(1.0, 0.0, 0.5, 0.25))
        .unwrap();
    assert_eq!(
        target.edits.last().unwrap(),
        &json!({"path": "tint3", "value": [1.0, 0.0, 0.5, 0.25]})
    );
    assert!(
        target
            .set("tint3", acacia_core::Color::new(f32::NAN, 0.0, 0.0, 1.0))
            .is_err()
    );

    let points = vec![glam::Vec3::new(1.0, 2.0, 3.0), glam::Vec3::new(4.0, 5.0, 6.0)];
    target.set("points", points.clone()).unwrap();
    assert_eq!(target.get::<Vec<glam::Vec3>>("points").unwrap(), points);
    assert_eq!(
        target.edits.last().unwrap(),
        &json!({"path": "points", "value": [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]})
    );
}

#[test]
fn target_sets_numeric_lists_of_one_to_five_elements_and_vec3_as_json_arrays() {
    let mut target = InspectorTarget::new(json!({
        "list1": [],
        "list2": [],
        "list3": [],
        "list4": [],
        "list5": [],
        "pos": [0.0, 0.0, 0.0],
    }))
    .unwrap();
    for (field, values) in [
        ("list1", vec![1.5_f32]),
        ("list2", vec![1.5_f32, 2.5]),
        ("list3", vec![1.5_f32, 2.5, 3.5]),
        ("list4", vec![1.5_f32, 2.5, 3.5, 4.5]),
        ("list5", vec![1.5_f32, 2.5, 3.5, 4.5, 5.5]),
    ] {
        target.set(field, values.clone()).unwrap();
        assert_eq!(target.get::<Vec<f32>>(field).unwrap(), values);
        assert_eq!(target.edits.last().unwrap(), &json!({"path": field, "value": values}));
    }
    let pos = glam::Vec3::new(1.0, -2.5, 3.25);
    target.set("pos", pos).unwrap();
    assert_eq!(target.get::<glam::Vec3>("pos").unwrap(), pos);
    assert_eq!(
        target.edits.last().unwrap(),
        &json!({"path": "pos", "value": [1.0, -2.5, 3.25]})
    );
}
