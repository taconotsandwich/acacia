use super::*;

#[test]
fn tag_rename_updates_descendants_and_refuses_deleting_references() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("assets")).unwrap();
    let asset = dir.path().join("assets/tags.acacia");
    std::fs::write(
        &asset,
        "[node.components.\"acacia.core.Tags\"]\nnames = [\"Enemy.Boss\", \"Enemyish\"]\n",
    )
    .unwrap();
    assert!(tag_reference_changes(dir.path(), "Enemy", None).is_err());
    let changes = tag_reference_changes(dir.path(), "Enemy", Some("Opponent")).unwrap();
    apply_changes(&changes, false).unwrap();
    let text = std::fs::read_to_string(&asset).unwrap();
    assert!(text.contains("Opponent.Boss"));
    assert!(text.contains("Enemyish"));
    apply_changes(&changes, true).unwrap();
    assert!(
        std::fs::read_to_string(asset)
            .unwrap()
            .contains("Enemy.Boss")
    );
}

#[test]
fn transaction_rejects_stale_input_before_writing_other_files() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    std::fs::write(&a, "before").unwrap();
    std::fs::write(&b, "external edit").unwrap();
    let changes = vec![
        FileChange {
            path: a.clone(),
            before: Some(b"before".to_vec()),
            after: Some(b"after".to_vec()),
        },
        FileChange {
            path: b,
            before: Some(b"before".to_vec()),
            after: Some(b"after".to_vec()),
        },
    ];
    assert!(apply_changes(&changes, false).is_err());
    assert_eq!(std::fs::read_to_string(a).unwrap(), "before");
}

#[test]
fn rename_canonical_instance_override_uses_stable_field_id() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("assets")).unwrap();
    let key = acacia_api_desc::DescriptorKey::new("acacia.core.Tags").unwrap();
    let id = key.descriptor_id().to_string();
    let field = acacia_api_desc::FieldId::from_component_field(&key, "names").to_string();
    let mut doc = DocumentMut::new();
    doc["node"]["overrides"]["components"][&id]["fields"][&field] =
        toml_edit::value(["Enemy.Boss"].into_iter().collect::<toml_edit::Array>());
    let path = dir.path().join("assets/instance.acacia");
    std::fs::write(&path, doc.to_string()).unwrap();
    let changes = tag_reference_changes(dir.path(), "Enemy", Some("Opponent")).unwrap();
    apply_changes(&changes, false).unwrap();
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("Opponent.Boss")
    );
}
