
use super::*;

#[test]
fn parses_top_level_type() {
    let body = r#"type = "acacia.material.pbrmaterial"

base_color = [1.0, 1.0, 1.0, 1.0]
"#;
    assert_eq!(
        parse_type_header(body).unwrap(),
        "acacia.material.pbrmaterial"
    );
}

#[test]
fn rejects_missing_or_nested_type() {
    assert!(parse_type_header("base_color = [1.0, 0.5, 0.25, 1.0]\n").is_err());
    assert!(parse_type_header("[material]\ntype = \"nested\"\n").is_err());
}

#[test]
fn rejects_malformed_toml_and_missing_file() {
    assert!(parse_type_header("type = unquoted\n").is_err());
    assert!(read_type_header(Path::new("/nonexistent/file.acaciadata")).is_err());
}
