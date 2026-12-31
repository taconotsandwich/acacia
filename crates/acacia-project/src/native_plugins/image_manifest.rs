use std::path::Path;

use acacia_asset::RuntimeRole;
use acacia_engine_packages::{
    CargoFeatureContext, cargo_features_for_packages, engine_packages_for_role,
    server_runtime_cargo_features_for_package,
};

use super::{
    ResolvedNativePlugin,
    play_image::{ProjectTestImage, ScriptImageMode},
};

const CHILD_SWITCH_FEATURES: [&str; 3] = ["gamepad", "input-maps", "node-references"];

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub(super) struct ImageFeatures {
    /// The engine packages the image plays with, by the rule that says which
    /// package runs in which role.
    pub(super) packages: Vec<String>,
    /// The features of `acacia-play-child`.
    pub(super) child: Vec<String>,
    /// The features of `acacia-runtime`.
    pub(super) runtime: Vec<&'static str>,
}

impl ImageFeatures {
    /// A client links its packages through the child's `presentation` and
    /// `editor-package-*` features, with their inspection. Those features reach
    /// the client's side of the runtime, so a server turns on none of them: its
    /// packages go to `acacia-runtime` as the features a built server has.
    pub(super) fn resolve(
        project: &crate::manifest::ProjectManifest,
        mode: ScriptImageMode,
        tests: ProjectTestImage,
        mut runtime: Vec<&'static str>,
        role: RuntimeRole,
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
        let enabled = project.resolve_engine_packages()?;
        let packages = engine_packages_for_role(&enabled, role.is_server());
        if role.is_server() {
            let backends = project.build.features.audio_backend_cargo_features();
            runtime.retain(|feature| !backends.contains(feature));
            for package in &packages {
                for feature in server_runtime_cargo_features_for_package(package) {
                    if !runtime.contains(feature) {
                        runtime.push(feature);
                    }
                }
            }
            runtime.push("server");
        } else {
            child.push("presentation".to_owned());
            let mut package_features = cargo_features_for_packages(CargoFeatureContext::PlayChild, &enabled);
            package_features.sort_unstable();
            child.extend(package_features);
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
    role: RuntimeRole,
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
        if tests.is_enabled() {
            dependencies.insert(
                "acacia-test".into(),
                toml::Value::Table(toml::Table::from_iter([
                    ("path".into(), crates.join("acacia-test").display().to_string().into()),
                    ("default-features".into(), false.into()),
                ])),
            );
        }
    }
    dependencies.extend(script_dependencies(plugins, role, tests)?);
    for index in 0..plugins.len() {
        main.push_str(&format!("extern crate project_script_{index};\n"));
    }
    if tests.is_enabled() {
        main.push_str(
            "#[global_allocator]\n\
             static TEST_ALLOCATOR: acacia_test::engine::ProcessCountingAllocator = \
             acacia_test::engine::ProcessCountingAllocator;\n\n",
        );
    }
    manifest.insert("dependencies".into(), toml::Value::Table(dependencies));
    let image = match role {
        RuntimeRole::Client => "Client",
        RuntimeRole::Server => "Server",
    };
    main.push_str(&format!(
        "fn main() -> std::process::ExitCode {{\n    \
             let image = acacia_play_child::PlayImage::{image}(&{packages:?});\n    \
             // SAFETY: this is the process's `main`, and no thread has started.\n    \
             unsafe {{ acacia_play_child::main(image) }}\n\
         }}\n",
        packages = features.packages,
    ));
    Ok((toml::to_string(&manifest)?, main))
}

pub(super) fn script_dependencies(
    plugins: &[ResolvedNativePlugin],
    role: RuntimeRole,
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
        let server_feature = role.is_server()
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
    role: RuntimeRole,
    mode: ScriptImageMode,
    tests: ProjectTestImage,
    project: &crate::manifest::ProjectManifest,
) -> Result<(String, String), super::play_image::PlayImageBuildError> {
    render_selected(
        project_root,
        engine_root,
        plugins,
        role,
        mode,
        tests,
        &ImageFeatures::resolve(project, mode, tests, project.build.features.play_cargo_features(), role)?,
    )
}

#[cfg(test)]
#[path = "../tests/native_plugins/image_manifest.rs"]
mod tests;
