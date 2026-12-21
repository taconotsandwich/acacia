use super::*;

fn type_header_of(contents: &str) -> Result<String, AssetRegistryError> {
    let document = DeTable::parse(contents).map_err(AssetRegistryError::from_toml_de)?;
    type_header(document.get_ref()).map(str::to_owned)
}

#[test]
fn parses_top_level_type() {
    let body = r#"type = "acacia.material.pbrmaterial"

base_color = [1.0, 1.0, 1.0, 1.0]
"#;
    assert_eq!(type_header_of(body).unwrap(), "acacia.material.pbrmaterial");
}

#[test]
fn rejects_missing_or_nested_type() {
    assert!(type_header_of("base_color = [1.0, 0.5, 0.25, 1.0]\n").is_err());
    assert!(type_header_of("[material]\ntype = \"nested\"\n").is_err());
}

#[test]
fn rejects_malformed_toml_and_missing_file() {
    assert!(type_header_of("type = unquoted\n").is_err());
    assert!(read_type_header(Path::new("/nonexistent/file.acaciadata")).is_err());
}
