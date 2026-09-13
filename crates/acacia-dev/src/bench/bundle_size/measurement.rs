use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use super::{
    crate_contributions::{self, CrateContributionMeasurement},
    fixture::PROJECT_NAME,
};

pub(super) struct BundleMeasurement {
    pub(super) app: PathBuf,
    pub(super) total_bytes: u64,
    pub(super) executable_bytes: u64,
    pub(super) files: Vec<BundleFile>,
    pub(super) summary_path: PathBuf,
    pub(super) bundle_files_path: PathBuf,
    pub(super) shader: ShaderLibraryMeasurement,
    pub(super) runtime_graph: RuntimeGraphProof,
    pub(super) crate_contributions: CrateContributionMeasurement,
}

pub(super) struct BundleFile {
    pub(super) relative_path: PathBuf,
    pub(super) bytes: u64,
}

pub(super) struct ShaderLibraryMeasurement {
    pub(super) path: PathBuf,
    pub(super) bytes: u64,
    pub(super) variants: u32,
}

pub(super) struct RuntimeGraphProof {
    pub(super) host_dir: PathBuf,
    pub(super) manifest_path: PathBuf,
    pub(super) feature_tree_path: PathBuf,
    pub(super) target: String,
}

pub(super) fn measure(project_dir: &Path) -> Result<BundleMeasurement, String> {
    let app = find_app_bundle(&project_dir.join("builds"), PROJECT_NAME)?;
    let files = regular_files(&app)?;
    validate_rust_only_bundle(&files)?;
    let total_bytes = files.iter().map(|file| file.bytes).sum();
    let executable = Path::new("Contents").join("MacOS").join(PROJECT_NAME);
    let executable_bytes = files
        .iter()
        .find(|file| file.relative_path == executable)
        .map(|file| file.bytes)
        .ok_or_else(|| {
            format!(
                "bundle has no regular executable {}",
                app.join(&executable).display()
            )
        })?;
    let target = host_target()?;
    let release_dir = project_dir.join("builds").join(&target).join("release");
    let shader = measure_shader_library(&release_dir.join("shaders.acsl"))?;
    let runtime_graph = verify_runtime_graph(project_dir, target, &release_dir)?;
    let report_dir = project_dir.join("measurements");
    let crate_contributions = crate_contributions::measure(
        &runtime_graph.host_dir,
        &runtime_graph.target,
        &shader.path,
        &report_dir,
    )?;
    let (summary_path, bundle_files_path) =
        write_measurement_reports(project_dir, total_bytes, executable_bytes, &files, &shader)?;
    Ok(BundleMeasurement {
        app,
        total_bytes,
        executable_bytes,
        files,
        summary_path,
        bundle_files_path,
        shader,
        runtime_graph,
        crate_contributions,
    })
}

fn write_measurement_reports(
    project_dir: &Path,
    total_bytes: u64,
    executable_bytes: u64,
    files: &[BundleFile],
    shader: &ShaderLibraryMeasurement,
) -> Result<(PathBuf, PathBuf), String> {
    let report_dir = project_dir.join("measurements");
    fs::create_dir_all(&report_dir).map_err(|error| {
        format!(
            "create bundle measurement directory {}: {error}",
            report_dir.display()
        )
    })?;
    let summary_path = report_dir.join("summary.tsv");
    let summary = format!(
        "metric\tvalue\n\
         total-bytes\t{total_bytes}\n\
         exe-bytes\t{executable_bytes}\n\
         shader-library-bytes\t{}\n\
         shader-variants\t{}\n",
        shader.bytes, shader.variants
    );
    fs::write(&summary_path, summary).map_err(|error| {
        format!(
            "write bundle measurement summary {}: {error}",
            summary_path.display()
        )
    })?;
    let bundle_files_path = report_dir.join("bundle-files.tsv");
    let mut inventory = String::from("path\tbytes\n");
    for file in files {
        let path = file.relative_path.to_str().ok_or_else(|| {
            format!(
                "bundle file path is not UTF-8: {}",
                file.relative_path.display()
            )
        })?;
        inventory.push_str(path);
        inventory.push('\t');
        inventory.push_str(&file.bytes.to_string());
        inventory.push('\n');
    }
    fs::write(&bundle_files_path, inventory).map_err(|error| {
        format!(
            "write bundle file inventory {}: {error}",
            bundle_files_path.display()
        )
    })?;
    Ok((summary_path, bundle_files_path))
}

fn find_app_bundle(build_dir: &Path, name: &str) -> Result<PathBuf, String> {
    let bundle_name = format!("{name}.app");
    let mut found = Vec::new();
    let mut pending = vec![build_dir.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory)
            .map_err(|error| format!("read build directory {}: {error}", directory.display()))?
        {
            let entry = entry
                .map_err(|error| format!("read build entry in {}: {error}", directory.display()))?;
            let path = entry.path();
            if !entry
                .file_type()
                .map_err(|error| format!("read build entry in {}: {error}", directory.display()))?
                .is_dir()
            {
                continue;
            }
            if path.file_name().and_then(|value| value.to_str()) == Some(&bundle_name) {
                found.push(path);
            } else {
                pending.push(path);
            }
        }
    }
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(format!(
            "build produced no {bundle_name} under {}",
            build_dir.display()
        )),
        _ => Err(format!(
            "build produced more than one {bundle_name} under {}: {found:?}",
            build_dir.display()
        )),
    }
}

fn regular_files(root: &Path) -> Result<Vec<BundleFile>, String> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory)
            .map_err(|error| format!("read bundle directory {}: {error}", directory.display()))?
        {
            let path = entry
                .map_err(|error| format!("read bundle entry in {}: {error}", directory.display()))?
                .path();
            let metadata = fs::symlink_metadata(&path)
                .map_err(|error| format!("stat bundle entry {}: {error}", path.display()))?;
            if metadata.is_dir() {
                pending.push(path);
            } else if metadata.is_file() {
                files.push(BundleFile {
                    relative_path: path
                        .strip_prefix(root)
                        .map_err(|error| {
                            format!(
                                "bundle entry {} is outside {}: {error}",
                                path.display(),
                                root.display()
                            )
                        })?
                        .to_path_buf(),
                    bytes: metadata.len(),
                });
            }
        }
    }
    files.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(files)
}

fn validate_rust_only_bundle(files: &[BundleFile]) -> Result<(), String> {
    for file in files {
        let extension = file
            .relative_path
            .extension()
            .and_then(|extension| extension.to_str());
        let is_dynamic_library = matches!(extension, Some("dylib" | "so" | "dll"));
        let is_script_payload = file
            .relative_path
            .starts_with(Path::new("Contents/Resources/scripts"));
        if is_dynamic_library || is_script_payload {
            return Err(format!(
                "minimal Rust-only bundle contains an external runtime payload: {}",
                file.relative_path.display()
            ));
        }
    }
    Ok(())
}

fn measure_shader_library(path: &Path) -> Result<ShaderLibraryMeasurement, String> {
    let encoded = fs::read(path)
        .map_err(|error| format!("read baked shader library {}: {error}", path.display()))?;
    let library = acacia_shader::ShaderLibrary::decode(&encoded)
        .map_err(|error| format!("decode baked shader library {}: {error}", path.display()))?;
    if library.is_empty() {
        return Err("baked shader library contains no variants".to_string());
    }
    for (key, package) in library.iter() {
        let [descriptor] = package.artifacts() else {
            return Err(format!(
                "baked shader variant '{}' must contain exactly one backend artifact",
                key.shader
            ));
        };
        if descriptor.artifact.backend != acacia_rhi::BackendId::METAL
            || descriptor.artifact.format != acacia_rhi::ArtifactFormatId::METAL_LIBRARY
        {
            return Err(format!(
                "baked shader variant '{}' is not a Metal library artifact",
                key.shader
            ));
        }
        if !descriptor.artifact.payload.starts_with(b"MTLB") {
            return Err(format!(
                "baked shader variant '{}' payload is not a compiled Metal library",
                key.shader
            ));
        }
    }
    let variants = u32::try_from(library.len())
        .map_err(|_| "baked shader library variant count exceeds u32".to_string())?;
    Ok(ShaderLibraryMeasurement {
        path: path.to_path_buf(),
        bytes: encoded.len() as u64,
        variants,
    })
}

fn verify_runtime_graph(
    project_dir: &Path,
    target: String,
    release_dir: &Path,
) -> Result<RuntimeGraphProof, String> {
    let host_dir = release_dir.join("runtime-host");
    let manifest_path = host_dir.join("Cargo.toml");
    let manifest = fs::read_to_string(&manifest_path).map_err(|error| {
        format!(
            "read generated runtime host manifest {}: {error}",
            manifest_path.display()
        )
    })?;
    validate_runtime_host_manifest(&manifest)?;
    let output = Command::new("cargo")
        .current_dir(&host_dir)
        .args([
            "tree",
            "--locked",
            "--target",
            &target,
            "-e",
            "normal,features",
        ])
        .output()
        .map_err(|error| format!("start cargo tree for generated runtime host: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo tree for generated runtime host failed with {}:\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let tree = String::from_utf8(output.stdout)
        .map_err(|error| format!("generated runtime cargo tree is not UTF-8: {error}"))?;
    validate_feature_tree(&tree)?;
    let report_dir = project_dir.join("measurements");
    fs::create_dir_all(&report_dir).map_err(|error| {
        format!(
            "create bundle measurement directory {}: {error}",
            report_dir.display()
        )
    })?;
    let feature_tree_path = report_dir.join("runtime-feature-tree.txt");
    fs::write(&feature_tree_path, tree).map_err(|error| {
        format!(
            "write runtime feature proof {}: {error}",
            feature_tree_path.display()
        )
    })?;
    Ok(RuntimeGraphProof {
        host_dir,
        manifest_path,
        feature_tree_path,
        target,
    })
}

fn host_target() -> Result<String, String> {
    let output = Command::new("rustc")
        .args(["--print", "host-tuple"])
        .output()
        .map_err(|error| format!("start rustc --print host-tuple: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "rustc --print host-tuple failed with {}",
            output.status
        ));
    }
    let target = String::from_utf8(output.stdout)
        .map_err(|error| format!("rustc host tuple is not UTF-8: {error}"))?;
    let target = target.trim();
    if target.is_empty() {
        return Err("rustc returned an empty host tuple".to_string());
    }
    Ok(target.to_string())
}

fn validate_runtime_host_manifest(text: &str) -> Result<(), String> {
    let manifest = text
        .parse::<toml::Table>()
        .map_err(|error| format!("parse generated runtime host manifest: {error}"))?;
    let release = manifest
        .get("profile")
        .and_then(|value| value.get("release"))
        .and_then(toml::Value::as_table)
        .ok_or_else(|| "generated runtime host has no [profile.release]".to_string())?;
    if release.get("opt-level").and_then(toml::Value::as_str) != Some("z") {
        return Err("generated runtime host does not use release opt-level = \"z\"".to_string());
    }
    if release.get("panic").and_then(toml::Value::as_str) != Some("unwind") {
        return Err("generated runtime host does not use release panic = \"unwind\"".to_string());
    }
    if release.contains_key("package") {
        return Err(
            "generated runtime host contains per-package release profile overrides".to_string(),
        );
    }
    Ok(())
}

fn validate_feature_tree(tree: &str) -> Result<(), String> {
    const REQUIRED: &[&str] = &[
        "acacia-rhi-metal v",
        "acacia-render2d v",
        "acacia-script-rs v",
        "acacia-runtime feature \"native-plugin-embedded\"",
        "acacia-dylib feature \"host-symbol\"",
        "feature \"dimension-2d\"",
        "feature \"tracing-max-off\"",
    ];
    const FORBIDDEN: &[&str] = &[
        "acacia-rhi-wgpu v",
        "wgpu v",
        "ash v",
        "acacia-script-cs v",
        "acacia-editor v",
        "acacia-editor-runtime v",
        "acacia-editor-shell v",
        "slint v",
        "toml v",
        "toml_edit v",
        "serde_json v",
        "notify v",
        "png v",
        "libloading v",
        "lz4_flex v",
        "zstd v",
        "tokio v",
        "gilrs v",
        "naga v",
        "feature \"dimension-3d\"",
        "feature \"runtime-codecs\"",
        "feature \"submit-validation\"",
        "acacia-runtime feature \"async-loading\"",
        "acacia-loader feature \"async-loading\"",
        "feature \"gamepad\"",
        "acacia-runtime feature \"native-plugin-dylib\"",
        "acacia-runtime feature \"hot-reload\"",
        "acacia-app feature \"native-plugin-dylib\"",
        "acacia-app feature \"hot-reload\"",
        "acacia-winit feature \"frame-capture\"",
        "acacia-dylib feature \"loader\"",
        "acacia-dylib feature \"hot-reload\"",
        "feature \"content-lz4\"",
        "feature \"content-zstd\"",
        "acacia-api-desc feature \"authoring\"",
        "acacia-app feature \"authoring\"",
        "acacia-asset feature \"authoring\"",
        "acacia-binary feature \"authoring\"",
        "acacia-gpu feature \"editor-backend\"",
        "acacia-loader feature \"authoring\"",
        "acacia-node feature \"authoring\"",
        "acacia-rhi-metal feature \"authoring\"",
        "acacia-runtime feature \"editor-host\"",
        "acacia-script-rs feature \"authoring\"",
        "acacia-shader feature \"authoring\"",
    ];
    for &required in REQUIRED {
        if !tree_mentions(tree, required) {
            return Err(format!(
                "minimal runtime feature graph is missing '{required}'"
            ));
        }
    }
    for &forbidden in FORBIDDEN {
        if tree_mentions(tree, forbidden) {
            return Err(format!(
                "minimal runtime feature graph unexpectedly contains '{forbidden}'"
            ));
        }
    }
    Ok(())
}

/// True when `needle` occurs at a crate-name boundary, so `ash v` matches the
/// `ash` crate but not `foldhash v` or `rustc-hash v`.
fn tree_mentions(tree: &str, needle: &str) -> bool {
    let mut start = 0;
    while let Some(offset) = tree[start..].find(needle) {
        let index = start + offset;
        let preceding = tree[..index].chars().next_back();
        if !preceding.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            return true;
        }
        start = index + needle.len();
    }
    false
}

#[cfg(test)]
#[path = "../../tests/bench/bundle_size/measurement/mod.rs"]
mod tests;
