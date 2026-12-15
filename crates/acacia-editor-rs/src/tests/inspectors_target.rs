use super::*;

#[test]
fn target_paths_read_and_replace_nested_members_and_list_elements_without_partial_edits() {
    let mut target = InspectorTarget::new(json!({"settings":{"points":[[1,2,3]]},"Count":1})).unwrap();
    assert_eq!(target.get::<[i32; 3]>("settings.points[0]").unwrap(), [1, 2, 3]);
    target.set("settings.points[0]", [4, 5, 6]).unwrap();
    assert_eq!(target.edits[0], json!({"path":"settings.points[0]","value":"4,5,6"}));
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
