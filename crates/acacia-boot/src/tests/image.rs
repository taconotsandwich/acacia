use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use acacia_app::{SettingsEntry, SettingsScope};
use acacia_binary::{Table, Value};

use crate::{BootError, ScopedSettingPathError, decode_boot_content, scoped_setting_identity};

use super::fixtures::{content_image, node_bytes, runtime_manifest};

#[test]
fn decode_boot_content_maps_settings_and_startup_node() {
    let mut layers = Table::new();
    layers.insert("layer_names".to_string(), Value::String("Gameplay".to_string()));
    let path = "settings/project/render_layers.acaciadata";
    let node = node_bytes(None);
    let image = content_image(
        runtime_manifest(vec![path.to_string()], Some("nodes/main.bin")),
        &[(path, layers.clone())],
        Some(("nodes/main.bin", node.clone())),
    );

    let content = decode_boot_content(&image).expect("boot content should decode");
    assert_eq!(
        content.settings,
        vec![SettingsEntry {
            scope: SettingsScope::Project,
            key: "render_layers".to_string(),
            source: path.to_string(),
            table: layers,
        }]
    );
    assert_eq!(
        content.startup_node,
        Some(("nodes/main.bin".to_string(), node.as_slice()))
    );
}

#[test]
fn decode_boot_content_rejects_missing_startup_node() {
    let image = content_image(runtime_manifest(Vec::new(), Some("nodes/missing.bin")), &[], None);
    assert!(matches!(
        decode_boot_content(&image),
        Err(BootError::StartupNodeMissing(path)) if path == "nodes/missing.bin"
    ));
}

#[test]
fn decode_boot_content_rejects_missing_setting_payload() {
    let path = "settings/project/render_layers.acaciadata";
    let image = content_image(runtime_manifest(vec![path.to_string()], None), &[], None);
    assert!(matches!(
        decode_boot_content(&image),
        Err(BootError::SettingMissing(missing)) if missing == path
    ));
}

#[test]
fn scoped_setting_identity_accepts_project_and_player() {
    assert_eq!(
        scoped_setting_identity("settings/project/render_layers.acaciadata"),
        Ok((SettingsScope::Project, "render_layers".to_string()))
    );
    assert_eq!(
        scoped_setting_identity("settings/player/player.acaciadata"),
        Ok((SettingsScope::Player, "player".to_string()))
    );
}

#[test]
fn scoped_setting_identity_rejects_user_scope_and_bad_paths() {
    assert_eq!(
        scoped_setting_identity("settings/user/editor.acaciadata"),
        Err(ScopedSettingPathError::InvalidScope(
            "settings/user/editor.acaciadata".to_string()
        ))
    );
    for path in [
        "",
        "/settings/project/render_layers.acaciadata",
        "settings/project/../render_layers.acaciadata",
        "project/render_layers.acaciadata",
    ] {
        assert_eq!(
            scoped_setting_identity(path),
            Err(ScopedSettingPathError::InvalidPath(path.to_string())),
            "path should fail: {path}"
        );
    }
    assert_eq!(
        scoped_setting_identity("settings/project/.acaciadata"),
        Err(ScopedSettingPathError::EmptyKey(
            "settings/project/.acaciadata".to_string()
        ))
    );
    assert_eq!(
        scoped_setting_identity("settings/project/layers.toml"),
        Err(ScopedSettingPathError::MissingExtension(
            "settings/project/layers.toml".to_string()
        ))
    );
}
