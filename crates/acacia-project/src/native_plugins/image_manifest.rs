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
    let mut omission_record = String::new();
    if mode == ScriptImageMode::Play && tests.is_enabled() {
        if let Some((package_name, file)) = plugins.iter().find_map(|plugin| {
            find_global_allocator_file(&plugin.declared.crate_dir).map(|file| (&plugin.declared.package_name, file))
        }) {
            let reason = allocator_omission_reason(package_name, &file);
            omission_record =
                format!("    acacia_test::engine::ProcessCountingAllocator::record_omission_reason({reason:?});\n");
        } else {
            main.push_str(
                "#[global_allocator]\n\
                 static TEST_ALLOCATOR: acacia_test::engine::ProcessCountingAllocator = \
                 acacia_test::engine::ProcessCountingAllocator::new();\n\n",
            );
        }
    }
    manifest.insert("dependencies".into(), toml::Value::Table(dependencies));
    let image = match role {
        RuntimeRole::Client => "Client",
        RuntimeRole::Server => "Server",
    };
    main.push_str(&format!(
        "fn main() -> std::process::ExitCode {{\n\
             {omission_record}    \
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

/// Returns the first relative Rust source path under `crate_dir/src` that
/// contains a `#[global_allocator]` attribute (ignoring comments, character
/// literals, and normal or raw string literals, without evaluating `#[cfg]`).
pub fn find_global_allocator_file(crate_dir: &Path) -> Option<std::path::PathBuf> {
    let src_dir = crate_dir.join("src");
    if !src_dir.is_dir() {
        return None;
    }
    let found = dir_find_global_allocator(&src_dir)?;
    Some(found.strip_prefix(crate_dir).unwrap_or(&found).to_path_buf())
}

/// Human-readable reason recorded in test workers when `ProcessCountingAllocator`
/// is omitted because a plugin crate's source matched `#[global_allocator]`.
pub fn allocator_omission_reason(crate_name: &str, relative_file: &Path) -> String {
    let file = relative_file.to_string_lossy().replace('\\', "/");
    format!(
        "plugin crate '{crate_name}' matched #[global_allocator] in {file} \
         (the build scans plugin sources without evaluating #[cfg] attributes)"
    )
}

/// Diagnostic hint appended when compiling a test image fails with a duplicate
/// `#[global_allocator]` error (for example from a transitive dependency).
pub fn duplicate_global_allocator_note(stderr: &str) -> Option<&'static str> {
    let duplicate =
        stderr.contains("E0152") || stderr.contains("duplicate lang item") || stderr.contains("found duplicate");
    if stderr.contains("global_allocator") && duplicate {
        Some(
            "A dependency in this test image defines a #[global_allocator] that conflicts with \
             the test worker's ProcessCountingAllocator. Keep #[global_allocator] only in binary \
             crates (never in library or plugin crates), or disable the dependency feature that \
             installs it under the plugin's `acacia-tests` feature so project tests can measure \
             native allocations (note: the build scans each plugin crate's own src/ without \
             evaluating #[cfg], so removing #[global_allocator] from plugin library sources is \
             required for allocation budgets).",
        )
    } else {
        None
    }
}

fn dir_find_global_allocator(dir: &Path) -> Option<std::path::PathBuf> {
    let mut entries: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        if file_type.is_dir()
            && let Some(found) = dir_find_global_allocator(&path)
        {
            return Some(found);
        }
        if file_type.is_file()
            && path.extension().and_then(|ext| ext.to_str()) == Some("rs")
            && std::fs::read_to_string(&path).is_ok_and(|src| source_defines_global_allocator(&src))
        {
            return Some(path);
        }
    }
    None
}

fn source_defines_global_allocator(source: &str) -> bool {
    let stripped = strip_comments_and_strings(source);
    let mut rest = stripped.as_str();
    while let Some(start) = rest.find("#[") {
        rest = &rest[start + 2..];
        let Some(end) = rest.find(']') else {
            break;
        };
        let attr = &rest[..end];
        if contains_ident(attr, "global_allocator") {
            return true;
        }
        rest = &rest[end + 1..];
    }
    false
}

fn contains_ident(text: &str, needle: &str) -> bool {
    text.split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
        .any(|token| token == needle)
}

fn strip_comments_and_strings(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
            i = skip_until_newline(bytes, i + 2);
        } else if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i = skip_block_comment(bytes, i + 2);
        } else if let Some(next) = try_skip_raw_string(bytes, i) {
            out.push(' ');
            i = next;
        } else if bytes[i] == b'"' {
            i = skip_quoted_string(bytes, i + 1);
            out.push(' ');
        } else if bytes[i] == b'\''
            && let Some(next) = try_skip_char_literal(source, i)
        {
            out.push(' ');
            i = next;
        } else {
            let ch = source[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn is_ident_continue(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn try_skip_raw_string(bytes: &[u8], i: usize) -> Option<usize> {
    if bytes[i] != b'r' {
        return None;
    }
    let prefix_ok = match i {
        0 => true,
        1 => !is_ident_continue(bytes[0]) || matches!(bytes[0], b'b' | b'c'),
        _ => {
            !is_ident_continue(bytes[i - 1])
                || (matches!(bytes[i - 1], b'b' | b'c') && !is_ident_continue(bytes[i - 2]))
        }
    };
    if !prefix_ok {
        return None;
    }
    let mut j = i + 1;
    let mut hashes = 0usize;
    while bytes.get(j) == Some(&b'#') {
        hashes += 1;
        j += 1;
    }
    if bytes.get(j) != Some(&b'"') {
        return None;
    }
    j += 1;
    while j < bytes.len() {
        if bytes[j] == b'"' {
            let mut matched = 0usize;
            while matched < hashes && bytes.get(j + 1 + matched) == Some(&b'#') {
                matched += 1;
            }
            if matched == hashes {
                return Some(j + 1 + hashes);
            }
        }
        j += 1;
    }
    Some(bytes.len())
}

fn try_skip_char_literal(source: &str, i: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let after = i + 1;
    if after >= bytes.len() {
        return None;
    }
    if bytes[after] == b'\\' {
        let mut j = after + 2;
        while j < bytes.len() && bytes[j] != b'\n' {
            if bytes[j] == b'\'' {
                return Some(j + 1);
            }
            j += 1;
        }
        return None;
    }
    let ch = source[after..].chars().next()?;
    if ch == '\'' || ch == '\n' {
        return None;
    }
    let close = after + ch.len_utf8();
    (bytes.get(close) == Some(&b'\'')).then_some(close + 1)
}

fn skip_until_newline(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
    }
    i
}

fn skip_block_comment(bytes: &[u8], mut i: usize) -> usize {
    let mut depth = 1usize;
    while i < bytes.len() && depth > 0 {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            depth += 1;
            i += 2;
        } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
            depth -= 1;
            i += 2;
        } else {
            i += 1;
        }
    }
    i
}

fn skip_quoted_string(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
        } else if bytes[i] == b'"' {
            return i + 1;
        } else {
            i += 1;
        }
    }
    i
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
