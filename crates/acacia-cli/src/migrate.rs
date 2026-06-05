use std::path::{Path, PathBuf};

use acacia_asset::parse_acaciadata_type_header;

use crate::error::CliError;

/// Maps legacy material extensions to their new `.acaciadata` type
/// header. The migration rewrites each old-extension file as
/// `<basename>.acaciadata` with `type = "<value>"` prepended to the body.
///
/// `.acmorph` is intentionally NOT included — it's a bincode-encoded
/// binary blob, not TOML, so it doesn't fit the `.acaciadata` envelope.
/// It stays as-is.
const LEGACY_DATA_EXTENSIONS: &[(&str, &str)] = &[
    ("acacia-material", "acacia.material.unlit"),
    ("acacia-pbr-material", "acacia.material.pbr"),
    ("acacia-stylized-material", "acacia.material.stylized"),
];

const KNOWN_SETTINGS_SECTIONS: &[(&str, &str)] = &[
    ("physics", "Physics3DSettings"),
    ("physics2d", "Physics2DSettings"),
    ("layers", "LayerSettings"),
    ("input", "InputSettings"),
    ("audio_mixer", "AudioMixerSettings"),
    ("terrain", "TerrainSettings"),
    ("player", "PlayerSettings"),
];

pub fn cmd_migrate_settings(project_dir: &Path) -> Result<(), CliError> {
    let manifest_path = project_dir.join("acacia.toml");
    if !manifest_path.exists() {
        return Err(CliError::Other(format!(
            "acacia.toml not found in {}",
            project_dir.display()
        )));
    }

    let content = std::fs::read_to_string(&manifest_path)?;
    let mut table: toml::Table = toml::from_str(&content)
        .map_err(|e| CliError::Other(format!("failed to parse acacia.toml: {e}")))?;

    let settings_dir = project_dir.join("ProjectSettings");
    std::fs::create_dir_all(&settings_dir)?;

    let mut migrated = Vec::new();

    for &(section_name, type_name) in KNOWN_SETTINGS_SECTIONS {
        if let Some(section_value) = table.remove(section_name) {
            let mut settings_table = match section_value {
                toml::Value::Table(t) => t,
                _ => continue,
            };

            settings_table.insert(
                "type".to_string(),
                toml::Value::String(type_name.to_string()),
            );

            let settings_str = toml::to_string_pretty(&settings_table)
                .map_err(|e| CliError::Other(format!("failed to serialize {section_name}: {e}")))?;

            let file_name = format!("{section_name}.acaciadata");
            std::fs::write(settings_dir.join(&file_name), settings_str)?;

            migrated.push(file_name);
        }
    }

    let trimmed = toml::to_string_pretty(&table)
        .map_err(|e| CliError::Other(format!("failed to serialize trimmed manifest: {e}")))?;
    std::fs::write(&manifest_path, trimmed)?;

    if migrated.is_empty() {
        eprintln!("no sections to migrate");
    } else {
        for file in &migrated {
            eprintln!("migrated: ProjectSettings/{file}");
        }
    }

    Ok(())
}

/// Walk `<project>/assets/` and rewrite every legacy material file
/// (`.acacia-material`, `.acacia-pbr-material`, `.acacia-stylized-material`)
/// as `.acaciadata` with the appropriate `type = "..."` header prepended.
/// `.acmorph` is intentionally left alone — it's a binary format and
/// doesn't fit the TOML envelope.
///
/// Idempotent: re-running on already-migrated files is a no-op (the
/// existing header is detected via [`parse_acaciadata_type_header`] and
/// the file is left alone).
///
/// Errors if a target `.acaciadata` filename collision would happen (e.g.
/// both `foo.acacia-material` and `foo.acmorph` mapped to `foo.acaciadata`);
/// the user must resolve manually.
pub fn cmd_migrate_rename_materials(project_dir: &Path) -> Result<(), CliError> {
    let assets_dir = project_dir.join("assets");
    if !assets_dir.exists() {
        return Err(CliError::Other(format!(
            "{} does not exist; nothing to migrate",
            assets_dir.display()
        )));
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    collect_legacy_files(&assets_dir, &mut candidates)?;

    if candidates.is_empty() {
        eprintln!("no legacy material/morph files found under assets/");
        return Ok(());
    }

    let mut renamed = 0usize;
    let mut skipped = 0usize;
    for source in &candidates {
        let outcome = migrate_single_file(source)?;
        match outcome {
            MigrateOutcome::Renamed(new_path) => {
                eprintln!(
                    "renamed: {} -> {}",
                    relative_display(project_dir, source),
                    relative_display(project_dir, &new_path)
                );
                renamed += 1;
            }
            MigrateOutcome::AlreadyMigrated => {
                skipped += 1;
            }
        }
    }

    eprintln!("renamed {renamed} file(s), skipped {skipped} already-migrated file(s)");
    Ok(())
}

enum MigrateOutcome {
    Renamed(PathBuf),
    AlreadyMigrated,
}

fn migrate_single_file(source: &Path) -> Result<MigrateOutcome, CliError> {
    let extension = source
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("");

    // A `.acaciadata` file with the right header is the migrated state;
    // skip without touching it.
    if extension == "acaciadata" {
        let body = std::fs::read_to_string(source)?;
        if parse_acaciadata_type_header(&body).is_some() {
            return Ok(MigrateOutcome::AlreadyMigrated);
        }
        // `.acaciadata` without a header is malformed but not our problem
        // to fix in this migration — leave it for a future repair pass.
        return Ok(MigrateOutcome::AlreadyMigrated);
    }

    let Some(type_name) = LEGACY_DATA_EXTENSIONS
        .iter()
        .find(|(ext, _)| *ext == extension)
        .map(|(_, ty)| *ty)
    else {
        // Caller (collect_legacy_files) should have filtered this out,
        // but be defensive.
        return Ok(MigrateOutcome::AlreadyMigrated);
    };

    let body = std::fs::read_to_string(source)?;

    // If the file already has a `type =` header that matches, just
    // rename the extension. If it has a *different* type, refuse —
    // mismatched type+extension is a real authoring error and we
    // shouldn't silently override it.
    if let Some(existing) = parse_acaciadata_type_header(&body) {
        if existing != type_name {
            return Err(CliError::Other(format!(
                "{} has type = {:?} in its body but its extension implies {:?}; \
                 resolve the mismatch manually before re-running migrate",
                source.display(),
                existing,
                type_name
            )));
        }
    }

    let new_path = source.with_extension("acaciadata");
    if new_path != *source && new_path.exists() {
        return Err(CliError::Other(format!(
            "cannot rename {} to {} — destination already exists",
            source.display(),
            new_path.display()
        )));
    }

    let new_body = if parse_acaciadata_type_header(&body).is_some() {
        // Already has the header (verified to match above); just rename.
        body
    } else {
        format!("type = \"{type_name}\"\n\n{body}")
    };

    std::fs::write(&new_path, new_body)?;
    if new_path != *source {
        std::fs::remove_file(source)?;
    }
    Ok(MigrateOutcome::Renamed(new_path))
}

fn collect_legacy_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), CliError> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_legacy_files(&path, out)?;
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if LEGACY_DATA_EXTENSIONS
            .iter()
            .any(|(legacy, _)| *legacy == ext)
        {
            out.push(path);
        }
    }
    Ok(())
}

fn relative_display(project_dir: &Path, path: &Path) -> String {
    path.strip_prefix(project_dir)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_extracts_sections() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"

[engine]
version = "0.1.0"

[physics]
gravity = [0.0, -9.81, 0.0]
fixed_timestep = 0.016666

[layers]
layer_names = "Default,Player"
"#,
        )
        .unwrap();

        cmd_migrate_settings(project_dir).unwrap();

        let physics =
            std::fs::read_to_string(project_dir.join("ProjectSettings/physics.acaciadata"))
                .unwrap();
        assert!(physics.contains("type = \"Physics3DSettings\""));
        assert!(physics.contains("gravity"));

        let layers =
            std::fs::read_to_string(project_dir.join("ProjectSettings/layers.acaciadata")).unwrap();
        assert!(layers.contains("type = \"LayerSettings\""));

        let manifest = std::fs::read_to_string(project_dir.join("acacia.toml")).unwrap();
        assert!(!manifest.contains("[physics]"));
        assert!(!manifest.contains("[layers]"));
        assert!(manifest.contains("[project]"));
        assert!(manifest.contains("[engine]"));
    }

    #[test]
    fn no_op_on_clean_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        let original = r#"[project]
name = "test"

[engine]
version = "0.1.0"
"#;
        std::fs::write(project_dir.join("acacia.toml"), original).unwrap();

        cmd_migrate_settings(project_dir).unwrap();

        assert!(!project_dir
            .join("ProjectSettings/physics.acaciadata")
            .exists());
    }

    #[test]
    fn creates_project_settings_dir() {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();

        std::fs::write(
            project_dir.join("acacia.toml"),
            r#"
[project]
name = "test"

[terrain]
grid_size_x = 8
"#,
        )
        .unwrap();

        cmd_migrate_settings(project_dir).unwrap();

        assert!(project_dir.join("ProjectSettings").is_dir());
        assert!(project_dir
            .join("ProjectSettings/terrain.acaciadata")
            .exists());
    }

    #[test]
    fn missing_manifest_errors() {
        let dir = tempfile::tempdir().unwrap();
        let result = cmd_migrate_settings(dir.path());
        assert!(result.is_err());
    }

    // ---------- rename-materials migration ----------

    fn make_project_with_assets(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();
        let assets_dir = project_dir.join("assets");
        std::fs::create_dir_all(&assets_dir).unwrap();
        for (rel_path, body) in files {
            let full = assets_dir.join(rel_path);
            if let Some(parent) = full.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(full, body).unwrap();
        }
        dir
    }

    #[test]
    fn rename_materials_rewrites_unlit_material() {
        let dir = make_project_with_assets(&[(
            "red.acacia-material",
            "base_color = [1.0, 0.0, 0.0, 1.0]\n",
        )]);
        cmd_migrate_rename_materials(dir.path()).unwrap();

        let new_path = dir.path().join("assets/red.acaciadata");
        let old_path = dir.path().join("assets/red.acacia-material");
        assert!(new_path.exists(), "renamed file should exist");
        assert!(!old_path.exists(), "old file should be removed");

        let body = std::fs::read_to_string(&new_path).unwrap();
        assert!(
            body.starts_with("type = \"acacia.material.unlit\""),
            "expected type header at top, got: {body:?}"
        );
        assert!(body.contains("base_color"), "original body preserved");
        assert_eq!(
            parse_acaciadata_type_header(&body).as_deref(),
            Some("acacia.material.unlit")
        );
    }

    #[test]
    fn rename_materials_maps_each_legacy_extension() {
        let dir = make_project_with_assets(&[
            ("a.acacia-pbr-material", "metallic = 1.0\n"),
            (
                "b.acacia-stylized-material",
                "shade_color = [0.5, 0.5, 0.5]\n",
            ),
        ]);
        cmd_migrate_rename_materials(dir.path()).unwrap();

        let cases = [
            ("a.acaciadata", "acacia.material.pbr"),
            ("b.acaciadata", "acacia.material.stylized"),
        ];
        for (filename, expected_type) in cases {
            let body = std::fs::read_to_string(dir.path().join("assets").join(filename)).unwrap();
            assert_eq!(
                parse_acaciadata_type_header(&body).as_deref(),
                Some(expected_type),
                "{filename} should have type {expected_type}"
            );
        }
    }

    #[test]
    fn rename_materials_leaves_acmorph_untouched() {
        // .acmorph is bincode-encoded binary, not TOML; the rename must skip it.
        let dir = make_project_with_assets(&[("anim.acmorph", "fake-binary-bytes")]);
        cmd_migrate_rename_materials(dir.path()).unwrap();
        assert!(dir.path().join("assets/anim.acmorph").exists());
        assert!(!dir.path().join("assets/anim.acaciadata").exists());
    }

    #[test]
    fn rename_materials_walks_subdirectories() {
        let dir = make_project_with_assets(&[(
            "nested/dir/m.acacia-material",
            "base_color = [0.0, 1.0, 0.0, 1.0]\n",
        )]);
        cmd_migrate_rename_materials(dir.path()).unwrap();

        assert!(dir.path().join("assets/nested/dir/m.acaciadata").exists());
    }

    #[test]
    fn rename_materials_is_idempotent() {
        let dir = make_project_with_assets(&[(
            "ready.acaciadata",
            "type = \"acacia.material.unlit\"\nbase_color = [1.0, 1.0, 1.0, 1.0]\n",
        )]);
        cmd_migrate_rename_materials(dir.path()).unwrap();
        // Second run: no error, file unchanged.
        cmd_migrate_rename_materials(dir.path()).unwrap();

        let body = std::fs::read_to_string(dir.path().join("assets/ready.acaciadata")).unwrap();
        // No duplicated headers, no rewrite.
        assert_eq!(body.matches("type =").count(), 1);
    }

    #[test]
    fn rename_materials_refuses_mismatched_type() {
        let dir = make_project_with_assets(&[(
            "weird.acacia-material",
            "type = \"acacia.material.pbr\"\nmetallic = 0.5\n",
        )]);
        let err = cmd_migrate_rename_materials(dir.path()).unwrap_err();
        assert!(
            err.to_string().contains("resolve the mismatch"),
            "expected mismatch error, got: {err}"
        );
        // File preserved as-is.
        assert!(dir.path().join("assets/weird.acacia-material").exists());
    }

    #[test]
    fn rename_materials_no_assets_dir_errors() {
        let dir = tempfile::tempdir().unwrap();
        let err = cmd_migrate_rename_materials(dir.path()).unwrap_err();
        assert!(err.to_string().contains("does not exist"));
    }

    #[test]
    fn rename_materials_no_legacy_files_is_noop() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("assets")).unwrap();
        cmd_migrate_rename_materials(dir.path()).unwrap();
    }
}
