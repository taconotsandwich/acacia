#[cfg(feature = "editor-package-acacia-rendering")]
#[test]
fn set_asset_field_rewrites_material_file() {
    let (_temp, mut state, service, asset_id, source_file) = project_with_material();
    let before = std::fs::read_to_string(&source_file).unwrap();
    assert!(before.contains("type = \"acacia.material.unlitmaterial\""));

    let op = set_project_asset_field_journaled(
        &service,
        &mut state,
        &asset_id,
        "base_color",
        "1, 0, 0, 1",
    )
    .unwrap();
    assert!(op.has_effect());

    let after = std::fs::read_to_string(&source_file).unwrap();
    // The edited key is rewritten and the type header (and the rest) is kept.
    assert!(after.contains("base_color = [1.0, 0.0, 0.0, 1.0]"));
    assert!(after.contains("type = \"acacia.material.unlitmaterial\""));
    assert!(after.contains("alpha_mode = \"opaque\""));
}

#[cfg(feature = "editor-package-acacia-rendering")]
#[test]
fn set_asset_field_can_set_absent_key() {
    let (_temp, mut state, service, asset_id, source_file) = project_with_material();
    // `tiling` is absent from a freshly-created unlit material.
    assert!(
        !std::fs::read_to_string(&source_file)
            .unwrap()
            .contains("tiling")
    );

    set_project_asset_field_journaled(&service, &mut state, &asset_id, "tiling", "2, 3").unwrap();

    let after = std::fs::read_to_string(&source_file).unwrap();
    assert!(after.contains("tiling = [2.0, 3.0]"));
}

#[cfg(feature = "editor-package-acacia-rendering")]
#[test]
fn set_asset_field_undo_restores_exact_prior_bytes() {
    let (_temp, mut state, service, asset_id, source_file) = project_with_material();
    let before = std::fs::read(&source_file).unwrap();

    let op = set_project_asset_field_journaled(
        &service,
        &mut state,
        &asset_id,
        "base_color",
        "0.2, 0.4, 0.6, 1",
    )
    .unwrap();
    let after_edit = std::fs::read(&source_file).unwrap();
    assert_ne!(after_edit, before);

    op.undo(&service).unwrap();
    assert_eq!(std::fs::read(&source_file).unwrap(), before);

    op.redo(&service).unwrap();
    assert_eq!(std::fs::read(&source_file).unwrap(), after_edit);
}

#[cfg(feature = "editor-package-acacia-rendering")]
#[test]
fn set_asset_field_rejects_invalid_value() {
    let (_temp, mut state, service, asset_id, source_file) = project_with_material();
    let before = std::fs::read(&source_file).unwrap();

    // base_color is a color (3 or 4 numeric components); a single token is invalid.
    let err = set_project_asset_field_journaled(
        &service,
        &mut state,
        &asset_id,
        "base_color",
        "not-a-color",
    )
    .unwrap_err();
    assert!(matches!(
        err,
        EditorProjectError::InvalidMaterialFieldValue { .. }
    ));
    // The file is untouched on a rejected edit.
    assert_eq!(std::fs::read(&source_file).unwrap(), before);

    // An unknown field key is rejected too.
    let err =
        set_project_asset_field_journaled(&service, &mut state, &asset_id, "bogus_field", "1")
            .unwrap_err();
    assert!(matches!(
        err,
        EditorProjectError::UnknownMaterialField { .. }
    ));
}

#[cfg(feature = "editor-package-acacia-rendering")]
#[test]
fn set_asset_field_rejects_invalid_alpha_mode() {
    let (_temp, mut state, service, asset_id, _file) = project_with_material();
    let err =
        set_project_asset_field_journaled(&service, &mut state, &asset_id, "alpha_mode", "ghostly")
            .unwrap_err();
    assert!(matches!(
        err,
        EditorProjectError::InvalidMaterialFieldValue { .. }
    ));
    // A valid cutoff grammar is accepted.
    set_project_asset_field_journaled(&service, &mut state, &asset_id, "alpha_mode", "cutoff:0.5")
        .unwrap();
}
