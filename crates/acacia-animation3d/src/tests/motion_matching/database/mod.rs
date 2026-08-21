use super::*;

#[test]
fn test_empty_database() {
    let db = MotionDatabase::new(AssetId::default(), 30.0);
    assert_eq!(db.frame_count, 0);
    assert!(db.clip_ids.is_empty());
    assert!(db.pose_features.is_empty());
    assert!(db.trajectory_features.is_empty());
    assert_eq!(db.sample_rate, 30.0);
}

#[test]
fn test_tag_bit_lookup() {
    let mut db = MotionDatabase::new(AssetId::default(), 30.0);
    db.tag_names.push("idle".to_string());
    db.tag_names.push("walk".to_string());
    db.tag_names.push("run".to_string());

    assert_eq!(db.tag_bit("idle"), Some(0));
    assert_eq!(db.tag_bit("walk"), Some(1));
    assert_eq!(db.tag_bit("run"), Some(2));
    assert_eq!(db.tag_bit("jump"), None);
}
