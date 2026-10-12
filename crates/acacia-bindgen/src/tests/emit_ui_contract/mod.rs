use super::emit;

#[test]
fn committed_ui_contract_matches_canonical_manifest() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../dotnet/Acacia/Engine/UI/UiAbi.g.cs");
    let expected = emit();
    if std::env::var_os("UPDATE_UI_ABI_MANIFEST").is_some() {
        std::fs::write(path, expected).unwrap();
    } else {
        assert_eq!(std::fs::read_to_string(path).unwrap(), expected);
    }
}
