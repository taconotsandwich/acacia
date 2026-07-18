use std::fs;
use std::path::Path;

use crate::AssetRegistryError;

pub fn read_type_header_v1(path: &Path) -> Result<String, AssetRegistryError> {
    let contents = fs::read_to_string(path)?;
    parse_type_header_v1(&contents)
}

pub fn parse_type_header_v1(contents: &str) -> Result<String, AssetRegistryError> {
    let document: toml::Table = toml::from_str(contents)?;
    document
        .get("type")
        .and_then(toml::Value::as_str)
        .filter(|type_name| !type_name.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| {
            AssetRegistryError::Import(
                "V1 .acaciadata envelope requires a nonempty top-level string `type`".to_string(),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_v1_top_level_type() {
        let body = r#"type = "acacia.material.pbr"

base_color = [1.0, 1.0, 1.0, 1.0]
"#;
        assert_eq!(parse_type_header_v1(body).unwrap(), "acacia.material.pbr");
    }

    #[test]
    fn rejects_missing_or_nested_type() {
        assert!(parse_type_header_v1("base_color = [1.0, 0.5, 0.25, 1.0]\n").is_err());
        assert!(parse_type_header_v1("[material]\ntype = \"nested\"\n").is_err());
    }

    #[test]
    fn rejects_malformed_toml_and_missing_file() {
        assert!(parse_type_header_v1("type = unquoted\n").is_err());
        assert!(read_type_header_v1(Path::new("/nonexistent/file.acaciadata")).is_err());
    }
}
