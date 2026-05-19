use std::path::Path;

use crate::error::CliError;

const KNOWN_SETTINGS_SECTIONS: &[(&str, &str)] = &[
    ("physics", "PhysicsSettings"),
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
        assert!(physics.contains("type = \"PhysicsSettings\""));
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
}
