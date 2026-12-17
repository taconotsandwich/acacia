use std::path::Path;

use super::{
    ResolvedNativePlugin,
    play_image::{ProjectTestImage, ScriptImageMode},
};

const CHILD_SWITCH_FEATURES: [&str; 3] = ["gamepad", "input-maps", "node-references"];

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub(super) struct ImageFeatures {
    pub(super) packages: Vec<String>,
    pub(super) child: Vec<String>,
    pub(super) runtime: Vec<&'static str>,
}

impl ImageFeatures {
    pub(super) fn resolve(
        project: &crate::manifest::ProjectManifest,
        mode: ScriptImageMode,
        tests: ProjectTestImage,
        mut runtime: Vec<&'static str>,
        server: bool,
    ) -> Result<Self, crate::manifest::ManifestError> {
        if mode == ScriptImageMode::Inspection {
            return Ok(Self {
                packages: Vec::new(),
                child: Vec::new(),
                runtime: Vec::new(),
            });
        }
        let backend = tests.child_backend_feature();
        // Play accepts both node dimensions even when no render package is on.
        let mut child = [backend, "dimension-2d", "dimension-3d"].map(str::to_owned).to_vec();
        child.extend(
            CHILD_SWITCH_FEATURES
                .into_iter()
                .filter(|feature| runtime.contains(feature))
                .map(str::to_owned),
        );
        let packages = project.resolve_engine_packages()?;
        let mut package_features = acacia_engine_packages::cargo_features_for_packages(
            acacia_engine_packages::CargoFeatureContext::PlayChild,
            &packages,
        );
        package_features.sort_unstable();
        child.extend(package_features);
        let mut packages = packages.enabled().to_vec();
        packages.sort_unstable();
        if server {
            let backends = project.build.features.audio_backend_cargo_features();
            runtime.retain(|feature| !backends.contains(feature));
        }
        Ok(Self {
            packages,
            child,
            runtime,
        })
    }
}

pub(super) fn render_selected(
    project_root: &Path,
    engine_root: &Path,
    plugins: &[ResolvedNativePlugin],
    server: bool,
    mode: ScriptImageMode,
    tests: ProjectTestImage,
    features: &ImageFeatures,
) -> Result<(String, String), super::play_image::PlayImageBuildError> {
    let crates = engine_root.join("crates");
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
    let project_cargo = crate::cargo_workspace::root(project_root).join("Cargo.toml");
    let profiles = if plugins.is_empty() && !project_cargo.try_exists()? {
        toml::Table::new()
    } else {
        crate::cargo_workspace::profiles(project_root)?
    };
    manifest.insert("profile".into(), profiles.into());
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
                toml::Value::Array(features.child.iter().cloned().map(Into::into).collect()),
            ),
        ])),
    );
    let mut main = String::new();
    if mode == ScriptImageMode::Play {
        // Cargo unifies this edge with the Play child's runtime graph.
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
                    toml::Value::Array(features.runtime.iter().copied().map(Into::into).collect()),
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
    Ok((toml::to_string(&manifest)?, main))
}

pub(super) fn script_dependencies(
    plugins: &[ResolvedNativePlugin],
    server: bool,
    tests: ProjectTestImage,
) -> Result<toml::Table, super::play_image::PlayImageBuildError> {
    let mut dependencies = toml::Table::new();
    for (index, plugin) in plugins.iter().enumerate() {
        let linkable = plugin
            .declared
            .cargo_manifest
            .get("lib")
            .and_then(|lib| lib.get("crate-type"))
            .is_none_or(|kinds| {
                kinds
                    .as_array()
                    .is_some_and(|kinds| kinds.iter().any(|kind| matches!(kind.as_str(), Some("lib" | "rlib"))))
            });
        if !linkable {
            return Err(super::play_image::PlayImageBuildError::PluginNotLinkable {
                plugin: plugin.declared.key.clone(),
            });
        }
        let alias = format!("project_script_{index}");
        let mut dependency = toml::Table::from_iter([
            ("path".into(), plugin.declared.crate_dir.display().to_string().into()),
            ("package".into(), plugin.declared.package_name.clone().into()),
        ]);
        let server_feature = server
            && plugin
                .declared
                .cargo_manifest
                .get("features")
                .and_then(|features| features.get("server"))
                .is_some();
        dependency.extend(
            plugin
                .declared
                .features
                .selected(
                    server_feature,
                    tests.is_enabled() && plugin.declared.declares_test_feature(),
                )
                .dependency_fields(),
        );
        dependencies.insert(alias.clone(), toml::Value::Table(dependency));
    }
    Ok(dependencies)
}

#[cfg(test)]
pub(super) fn render(
    project_root: &Path,
    engine_root: &Path,
    plugins: &[ResolvedNativePlugin],
    server: bool,
    mode: ScriptImageMode,
    tests: ProjectTestImage,
    project: &crate::manifest::ProjectManifest,
) -> Result<(String, String), super::play_image::PlayImageBuildError> {
    render_selected(
        project_root,
        engine_root,
        plugins,
        server,
        mode,
        tests,
        &ImageFeatures::resolve(
            project,
            mode,
            tests,
            project.build.features.play_cargo_features(),
            server,
        )?,
    )
}

#[cfg(test)]
#[path = "../tests/native_plugins/image_manifest.rs"]
mod tests;
