use std::path::Path;

use super::{
    ResolvedNativePlugin,
    play_image::{IMPORT_WORKER_NAME, ScriptImageMode},
};

pub(super) fn render(
    project_root: &Path,
    engine_root: &Path,
    plugins: &[ResolvedNativePlugin],
    server: bool,
    mode: ScriptImageMode,
    tests: bool,
    project: &crate::manifest::ProjectManifest,
) -> Result<(String, String), String> {
    let crates = engine_root.join("crates");
    // The child's default features are every engine package, so the image
    // turns them off and names the packages the project enables: those are
    // the ones its Play host refuses to run without.
    let mut child_features = Vec::new();
    if mode == ScriptImageMode::Play {
        let backend = if tests { "project-tests" } else { "play-backend" };
        child_features.push(backend.to_owned());
        // Play accepts both node dimensions even when no render package is on.
        child_features.extend(["dimension-2d", "dimension-3d"].map(str::to_owned));
        child_features.extend(acacia_engine_packages::cargo_features_for_packages(
            acacia_engine_packages::CargoFeatureContext::PlayChild,
            &project.resolve_engine_packages().map_err(|error| error.to_string())?,
        ));
    }
    let mut manifest = toml::Table::new();
    let mut package = toml::Table::from_iter([
        ("name".into(), mode.name().into()),
        ("version".into(), "0.0.0".into()),
        ("edition".into(), "2021".into()),
        ("publish".into(), false.into()),
    ]);
    package.insert(
        "build".into(),
        crates.join("acacia-play-child/build.rs").display().to_string().into(),
    );
    manifest.insert("package".into(), toml::Value::Table(package));
    manifest.insert("workspace".into(), toml::Value::Table(toml::Table::new()));
    manifest.insert("profile".into(), crate::cargo_workspace::profiles(project_root)?.into());
    let mut dependencies = toml::Table::new();
    dependencies.insert(
        "acacia-play-child".into(),
        toml::Value::Table(toml::Table::from_iter([
            (
                "path".into(),
                crates.join("acacia-play-child").display().to_string().into(),
            ),
            ("default-features".into(), false.into()),
            (
                "features".into(),
                toml::Value::Array(child_features.into_iter().map(Into::into).collect()),
            ),
        ])),
    );
    let mut main = String::new();
    if tests && mode == ScriptImageMode::Play {
        dependencies.insert(
            "acacia-import".into(),
            toml::Value::Table(toml::Table::from_iter([
                ("path".into(), crates.join("acacia-import").display().to_string().into()),
                ("features".into(), toml::Value::Array(vec!["import-worker".into()])),
            ])),
        );
        // The worker's main calls acacia-script-cs before any thread starts.
        dependencies.insert(
            "acacia-script-cs".into(),
            toml::Value::Table(toml::Table::from_iter([
                (
                    "path".into(),
                    crates.join("acacia-script-cs").display().to_string().into(),
                ),
                ("features".into(), toml::Value::Array(vec!["dotnet".into()])),
            ])),
        );
        // The worker's main starts process tracing before it serves imports.
        dependencies.insert(
            "acacia-process-supervisor".into(),
            toml::Value::Table(toml::Table::from_iter([
                (
                    "path".into(),
                    crates.join("acacia-process-supervisor").display().to_string().into(),
                ),
                ("features".into(), toml::Value::Array(vec!["trace".into()])),
            ])),
        );
        manifest.insert(
            "bin".into(),
            toml::Value::Array(vec![toml::Value::Table(toml::Table::from_iter([
                ("name".into(), IMPORT_WORKER_NAME.into()),
                (
                    "path".into(),
                    crates
                        .join("acacia-import/src/bin/acacia-import-worker.rs")
                        .display()
                        .to_string()
                        .into(),
                ),
            ]))]),
        );
    }
    let audio_backends = project.build.features.audio_backend_cargo_features();
    if mode == ScriptImageMode::Play && !server && !audio_backends.is_empty() {
        // Share the same optional backend features as packaged Players. Cargo
        // unifies this runtime dependency with the play child's runtime graph.
        dependencies.insert(
            "acacia-runtime".into(),
            toml::Value::Table(toml::Table::from_iter([
                (
                    "path".into(),
                    crates.join("acacia-runtime").display().to_string().into(),
                ),
                ("default-features".into(), false.into()),
                (
                    "features".into(),
                    toml::Value::Array(audio_backends.into_iter().map(Into::into).collect()),
                ),
            ])),
        );
    }
    dependencies.extend(script_dependencies(plugins, server, tests)?);
    for index in 0..plugins.len() {
        main.push_str(&format!("extern crate project_script_{index};\n"));
    }
    manifest.insert("dependencies".into(), toml::Value::Table(dependencies));
    main.push_str(concat!(
        "fn main() -> std::process::ExitCode {\n",
        "    // SAFETY: this is the process's `main`, and no thread has started.\n",
        "    unsafe { acacia_play_child::main() }\n",
        "}\n",
    ));
    Ok((toml::to_string(&manifest).map_err(|error| error.to_string())?, main))
}

pub(super) fn script_dependencies(
    plugins: &[ResolvedNativePlugin],
    server: bool,
    tests: bool,
) -> Result<toml::Table, String> {
    let mut dependencies = toml::Table::new();
    for (index, plugin) in plugins.iter().enumerate() {
        let linkable = plugin
            .cargo_manifest
            .get("lib")
            .and_then(|lib| lib.get("crate-type"))
            .is_none_or(|kinds| {
                kinds
                    .as_array()
                    .is_some_and(|kinds| kinds.iter().any(|kind| matches!(kind.as_str(), Some("lib" | "rlib"))))
            });
        if !linkable {
            return Err(format!(
                "native plugin '{}' must include 'rlib' in [lib].crate-type to link its scripts",
                plugin.key
            ));
        }
        let alias = format!("project_script_{index}");
        let mut dependency = toml::Table::from_iter([
            ("path".into(), plugin.crate_dir.display().to_string().into()),
            ("package".into(), plugin.package_name.clone().into()),
        ]);
        let server_feature = server
            && plugin
                .cargo_manifest
                .get("features")
                .and_then(|features| features.get("server"))
                .is_some();
        dependency.extend(
            plugin
                .features
                .selected(server_feature, tests && plugin.declares_test_feature())
                .dependency_fields(),
        );
        dependencies.insert(alias.clone(), toml::Value::Table(dependency));
    }
    Ok(dependencies)
}

#[cfg(test)]
#[path = "../tests/native_plugins/image_manifest.rs"]
mod tests;
