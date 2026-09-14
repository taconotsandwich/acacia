use std::path::Path;

use super::{
    play_image::{ScriptImageMode, IMPORT_WORKER_NAME},
    ResolvedNativePlugin,
};

pub(super) fn render(
    engine_root: &Path,
    plugins: &[ResolvedNativePlugin],
    server: bool,
    mode: ScriptImageMode,
    tests: bool,
) -> Result<(String, String), String> {
    let crates = engine_root.join("crates");
    let mut manifest = toml::Table::new();
    let mut package = toml::Table::from_iter([
        ("name".into(), mode.name().into()),
        ("version".into(), "0.0.0".into()),
        ("edition".into(), "2021".into()),
        ("publish".into(), false.into()),
    ]);
    if mode == ScriptImageMode::Play {
        package.insert(
            "build".into(),
            crates
                .join("acacia-play-child/build.rs")
                .display()
                .to_string()
                .into(),
        );
    }
    manifest.insert("package".into(), toml::Value::Table(package));
    manifest.insert("workspace".into(), toml::Value::Table(toml::Table::new()));
    let workspace = crates
        .parent()
        .ok_or("engine workspace directory is missing")?;
    let workspace_manifest =
        std::fs::read_to_string(workspace.join("Cargo.toml")).map_err(|error| error.to_string())?;
    let workspace_manifest: toml::Table =
        toml::from_str(&workspace_manifest).map_err(|error| error.to_string())?;
    inherit_profiles(&mut manifest, &workspace_manifest, mode);
    let mut dependencies = toml::Table::new();
    dependencies.insert(
        "acacia-play-child".into(),
        toml::Value::Table(toml::Table::from_iter([
            (
                "path".into(),
                crates
                    .join("acacia-play-child")
                    .display()
                    .to_string()
                    .into(),
            ),
            ("default-features".into(), false.into()),
            (
                "features".into(),
                toml::Value::Array(if mode == ScriptImageMode::Play {
                    vec!["play-backend".into()]
                } else {
                    vec![]
                }),
            ),
        ])),
    );
    let mut main = String::new();
    if tests && mode == ScriptImageMode::Play {
        dependencies
            .get_mut("acacia-play-child")
            .and_then(toml::Value::as_table_mut)
            .expect("play child dependency is a table")
            .insert(
                "features".into(),
                toml::Value::Array(vec!["project-tests".into()]),
            );
        dependencies.insert(
            "acacia-import".into(),
            toml::Value::Table(toml::Table::from_iter([
                (
                    "path".into(),
                    crates.join("acacia-import").display().to_string().into(),
                ),
                (
                    "features".into(),
                    toml::Value::Array(vec!["import-worker".into()]),
                ),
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
    dependencies.extend(script_dependencies(plugins, server, tests)?);
    for index in 0..plugins.len() {
        main.push_str(&format!("extern crate project_script_{index};\n"));
    }
    manifest.insert("dependencies".into(), toml::Value::Table(dependencies));
    main.push_str("fn main() -> std::process::ExitCode { acacia_play_child::main() }\n");
    Ok((
        toml::to_string(&manifest).map_err(|error| error.to_string())?,
        main,
    ))
}

pub(super) fn inherit_profiles(
    manifest: &mut toml::Table,
    workspace_manifest: &toml::Table,
    mode: ScriptImageMode,
) {
    if let Some(profiles) = workspace_manifest.get("profile") {
        let mut profiles = profiles.clone();
        if mode == ScriptImageMode::Inspection {
            for (_, profile) in profiles
                .as_table_mut()
                .into_iter()
                .flat_map(|table| table.iter_mut())
            {
                if let Some(packages) = profile
                    .get_mut("package")
                    .and_then(toml::Value::as_table_mut)
                {
                    packages.retain(|name, _| name == "*");
                }
            }
        }
        manifest.insert("profile".into(), profiles);
    }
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
                kinds.as_array().is_some_and(|kinds| {
                    kinds
                        .iter()
                        .any(|kind| matches!(kind.as_str(), Some("lib" | "rlib")))
                })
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
        if server
            && plugin
                .cargo_manifest
                .get("features")
                .and_then(|features| features.get("server"))
                .is_some()
        {
            dependency.insert("default-features".into(), false.into());
            dependency.insert("features".into(), toml::Value::Array(vec!["server".into()]));
        }
        if tests && plugin.declares_test_feature() {
            let features = dependency
                .entry("features")
                .or_insert_with(|| toml::Value::Array(Vec::new()));
            features
                .as_array_mut()
                .expect("dependency features are an array")
                .push("acacia-tests".into());
        }
        dependencies.insert(alias.clone(), toml::Value::Table(dependency));
    }
    Ok(dependencies)
}
