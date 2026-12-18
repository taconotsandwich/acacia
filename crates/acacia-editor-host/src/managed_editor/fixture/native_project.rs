use acacia_asset::RuntimeRole;
use acacia_project::native_plugins::play_image::{
    PlayImageBuildError, ProjectImageBuild, ProjectImageBuildOptions, ProjectTestImage, ScriptImageMode, image_root,
};
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum NativeFixtureBuildError {
    #[error(transparent)]
    Image(#[from] PlayImageBuildError),

    #[error("{0}")]
    CargoFailed(String),
}

/// Build the real project metadata in a child process with no play backend.
pub fn build_rust_project_metadata(project: &Path) -> Result<(), NativeFixtureBuildError> {
    let manifest = acacia_project::manifest::ProjectManifest::load(project).unwrap();
    let plugins = acacia_project::native_plugins::resolve_native_plugins(project, &manifest, None, &|| false).unwrap();
    let build = ProjectImageBuild::generate(
        project,
        &plugins,
        ProjectImageBuildOptions {
            target: None,
            release: false,
            role: RuntimeRole::Client,
            mode: ScriptImageMode::Play,
            tests: ProjectTestImage::None,
        },
        None,
        &|| false,
    )?;
    // Exercise the metadata half of the generated project image; no world or
    // render backend is needed to export declarations from a rebuilt plugin.
    let source = image_root(project).join("source");
    let cargo_file = source.join("Cargo.toml");
    let mut cargo: toml::Value = toml::from_str(&std::fs::read_to_string(&cargo_file).unwrap()).unwrap();
    let child = cargo["dependencies"]["acacia-play-child"].as_table_mut().unwrap();
    child.insert("default-features".to_owned(), false.into());
    child.remove("features");
    std::fs::write(cargo_file, toml::to_string(&cargo).unwrap()).unwrap();
    std::fs::write(
        source.join("src/main.rs"),
        r#"
extern crate project_script_0;
use acacia_play_child::{Command, emit_editor_declarations, emit_script_manifests};
fn main() {
    match Command::parse(std::env::args_os().skip(1)).unwrap() {
        Command::EmitScriptManifests(path) => emit_script_manifests(&path).unwrap(),
        Command::EmitEditorDeclarations(path) => emit_editor_declarations(&path).unwrap(),
        Command::Serve | Command::ProjectTests => panic!("the declaration fixture has no play backend"),
    }
}
"#,
    )
    .unwrap();
    let output = build.command()?.output().unwrap();
    if !output.status.success() {
        return Err(NativeFixtureBuildError::CargoFailed(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
    build.publish(None, &|| false)?;
    Ok(())
}
