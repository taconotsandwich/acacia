use super::*;

#[path = "test_fixture.rs"]
mod test_fixture;

#[test]
fn accepts_managed_pe_with_exact_editor_engine_identity() {
    let fixture = test_fixture::managed_pe_fixture("Acacia.Engine", Some(("Acacia.Engine", "ReloadBridge")));
    assert!(is_editor_managed_engine_bytes(&fixture));
}

#[test]
fn accepts_managed_pe_with_populated_field_marshal_and_large_member_ref_tables() {
    let fixture = test_fixture::managed_pe_fixture_with_populated_tables(
        "Acacia.Engine",
        Some(("Acacia.Engine", "ReloadBridge")),
    );
    assert!(is_editor_managed_engine_bytes(&fixture));
}

#[test]
fn rejects_marker_text_disguised_as_a_dll() {
    let fixture = b"MZ PE BSJB Acacia.Engine ReloadBridge";
    assert!(!is_editor_managed_engine_bytes(fixture));
}

#[test]
fn rejects_managed_engine_without_reload_bridge() {
    let fixture = test_fixture::managed_pe_fixture("Acacia.Engine", Some(("Acacia.Engine", "RuntimeBridge")));
    assert!(!is_editor_managed_engine_bytes(&fixture));
}

#[test]
fn rejects_reload_bridge_from_another_assembly() {
    let fixture = test_fixture::managed_pe_fixture("Other.Engine", Some(("Acacia.Engine", "ReloadBridge")));
    assert!(!is_editor_managed_engine_bytes(&fixture));
}

#[test]
fn path_validator_fails_closed_for_missing_and_truncated_files() {
    let path = std::env::temp_dir().join(format!("acacia-managed-engine-fixture-{}.dll", std::process::id()));
    let _ = std::fs::remove_file(&path);
    assert!(!is_editor_managed_engine_assembly(&path));

    std::fs::write(&path, b"MZ").expect("write truncated managed fixture");
    assert!(!is_editor_managed_engine_assembly(&path));

    let fixture = test_fixture::editor_managed_engine_fixture();
    std::fs::write(&path, fixture).expect("write valid managed fixture");
    assert!(is_editor_managed_engine_assembly(&path));
    std::fs::remove_file(path).expect("remove managed fixture");
}
