use std::fs;
use std::path::Path;

use acacia_asset::{hash_file, AssetRegistryError, ImportContext, ImportResult, Importer};

pub struct CopyImporter;

impl Importer for CopyImporter {
    fn extensions(&self) -> &[&str] {
        &[
            "txt",
            "json",
            "toml",
            "yaml",
            "acacia-material",
            "acacia-pbr-material",
            "acacia-stylized-material",
            "acaciadata",
            "acmorph",
            "morph",
        ]
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);
        // `ctx.cache_path` carries the per-profile subdirectory.
        let output_path_str = ctx.cache_path(ctx.asset_id);
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, &output_path)?;

        let output_hash = hash_file(&output_path)?;

        let extension = source
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("");
        let type_name = match extension {
            "acacia-material" => "Material".to_string(),
            "acacia-pbr-material" => "PbrMaterial".to_string(),
            "acacia-stylized-material" => "StylizedMaterial".to_string(),
            "acmorph" | "morph" => "MorphTargetData".to_string(),
            "acaciadata" => acaciadata_type_name(source).unwrap_or_else(|| "TextAsset".to_string()),
            "txt" | "json" | "toml" | "yaml" => "TextAsset".to_string(),
            _ => "BinaryAsset".to_string(),
        };
        Ok(ImportResult::single(
            ctx.asset_id,
            type_name,
            output_path.to_string_lossy().to_string(),
            output_hash,
            std::mem::take(&mut ctx.dependencies),
        ))
    }
}

/// Read the `type = "..."` header from an `.acaciadata` file. Mirrors
/// the FFI loader (`acacia_data_load`) — both pieces of code agree that
/// a data-asset's runtime type is encoded as its top-level `type` key.
/// Returns `None` if the file is missing the header, has invalid UTF-8,
/// or cannot be read; callers fall back to `TextAsset` in that case so
/// data files still ship even if their header is malformed.
fn acaciadata_type_name(path: &Path) -> Option<String> {
    let contents = fs::read_to_string(path).ok()?;
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') || trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('[') {
            // First non-comment line is a section header — no top-level
            // `type` key. Bail out so we don't misread a key from a
            // nested table.
            return None;
        }
        if let Some(rest) = trimmed.strip_prefix("type") {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('=') {
                let rest = rest.trim();
                if rest.len() >= 2 && rest.starts_with('"') && rest.ends_with('"') {
                    return Some(rest[1..rest.len() - 1].to_owned());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn type_name_from_top_level_type_key() {
        let tmp =
            std::env::temp_dir().join(format!("acaciadata-{}.acaciadata", uuid::Uuid::new_v4()));
        let mut f = fs::File::create(&tmp).unwrap();
        writeln!(f, "type = \"FlareItem\"").unwrap();
        writeln!(f, "\n[fields]").unwrap();
        writeln!(f, "id = 7").unwrap();
        drop(f);
        let got = acaciadata_type_name(&tmp).unwrap();
        assert_eq!(got, "FlareItem");
        fs::remove_file(&tmp).ok();
    }

    #[test]
    fn type_name_skips_comments_and_blanks() {
        let tmp =
            std::env::temp_dir().join(format!("acaciadata-{}.acaciadata", uuid::Uuid::new_v4()));
        let mut f = fs::File::create(&tmp).unwrap();
        writeln!(f, "# header comment").unwrap();
        writeln!(f).unwrap();
        writeln!(f, "type = \"FlarePower\"").unwrap();
        drop(f);
        assert_eq!(acaciadata_type_name(&tmp).as_deref(), Some("FlarePower"));
        fs::remove_file(&tmp).ok();
    }

    #[test]
    fn type_name_none_when_header_missing() {
        let tmp =
            std::env::temp_dir().join(format!("acaciadata-{}.acaciadata", uuid::Uuid::new_v4()));
        let mut f = fs::File::create(&tmp).unwrap();
        writeln!(f, "id = 1").unwrap();
        writeln!(f, "name = \"foo\"").unwrap();
        drop(f);
        assert!(acaciadata_type_name(&tmp).is_none());
        fs::remove_file(&tmp).ok();
    }

    #[test]
    fn type_name_none_when_first_thing_is_a_table() {
        let tmp =
            std::env::temp_dir().join(format!("acaciadata-{}.acaciadata", uuid::Uuid::new_v4()));
        let mut f = fs::File::create(&tmp).unwrap();
        writeln!(f, "[fields]").unwrap();
        writeln!(f, "type = \"inner-only\"").unwrap();
        drop(f);
        assert!(acaciadata_type_name(&tmp).is_none());
        fs::remove_file(&tmp).ok();
    }
}
