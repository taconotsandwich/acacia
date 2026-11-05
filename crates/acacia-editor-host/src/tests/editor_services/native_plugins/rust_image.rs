use acacia_project::{manifest::ProjectManifest, native_plugins::editor_image};

use super::*;

/// A project's Rust editor code is a library of its own, with its own empty table
/// of plugin exports, so this reaches the plugin through the editor.
const EDITOR_CODE: &str = r#"
use acacia_script_rs::editor::menu_item;

#[menu_item("Fixture/Native Value")]
fn native_value() {
    let function =
        acacia_dylib::plugin_function("native_editor_plugin", "native_editor_plugin_value")
            .unwrap();
    // SAFETY: the plugin exports this with exactly this signature.
    let function: extern "C" fn() -> i32 = unsafe { std::mem::transmute(function) };
    std::fs::write(__LOG_PATH__, function().to_string()).unwrap();
}

#[menu_item("Fixture/Missing Plugin")]
fn missing_plugin() {
    let missing = acacia_dylib::plugin_function("no_such_plugin", "anything").is_err();
    std::fs::write(__LOG_PATH__, missing.to_string()).unwrap();
}
"#;

#[test]
fn rust_editor_code_calls_the_plugins_running_for_it() {
    let fixture = Fixture::new();
    let (project, services) = fixture.project();
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let editor = project.join("editor");
    let log = project.join("value.txt");
    std::fs::create_dir_all(editor.join("src")).unwrap();
    std::fs::write(
        editor.join("Cargo.toml"),
        format!(
            "[package]\nname = \"rust-editor-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n[dependencies]\nacacia-script-rs = {{ path = {:?} }}\nacacia-editor-rs = {{ path = {:?} }}\nacacia-dylib = {{ path = {:?} }}\n",
            crates.join("acacia-script-rs"),
            crates.join("acacia-editor-rs"),
            crates.join("acacia-dylib"),
        ),
    )
    .unwrap();
    std::fs::write(
        editor.join("src/lib.rs"),
        EDITOR_CODE.replace("__LOG_PATH__", &format!("{log:?}")),
    )
    .unwrap();
    let declaration = project.join("acacia.toml");
    let manifest = std::fs::read_to_string(&declaration).unwrap();
    std::fs::write(
        &declaration,
        format!("{manifest}[editor_plugins]\nfixture = {{ path = \"editor\" }}\n"),
    )
    .unwrap();
    let manifest = ProjectManifest::load(&project).unwrap();
    editor_image::build(&project, &manifest, &|| false)
        .unwrap()
        .unwrap();
    publish(&project, &fixture.generation("only"));

    {
        let _host = services.extension_scope();
        let loaded = crate::managed_editor::load_project_startup_declarations(
            &project,
            None,
            None,
            None,
            &Default::default(),
            &|| services.retire_rust_editor_for_reload(),
            &|| services.replace_native_plugins(),
        )
        .unwrap();
        services.install_extensions(loaded).unwrap();
    }

    services
        .execute_extension_command("menu:Fixture/Native Value")
        .unwrap();
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "7");
    services
        .execute_extension_command("menu:Fixture/Missing Plugin")
        .unwrap();
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "true");

    services.shutdown_with_host();
    fixture.reports();
}
