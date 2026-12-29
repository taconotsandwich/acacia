use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use acacia_bindgen::ApiModel;
use acacia_bindgen::timeline_loader::TimelineApi;

/// Where `--check` finds each committed output, relative to the API root.
const RUST_OUTPUT_DIR: &str = "bindings/output";
const HEADER_NAME: &str = "acacia.h";
const ENGINE_CSHARP_DIR: &str = "dotnet/Acacia/Engine";
const SHARED_CSHARP_DIR: &str = "dotnet/Acacia/Shared";
const EDITOR_CSHARP_DIR: &str = "dotnet/Acacia/Editor";
const TIMELINE_INPUT: &str = "crates/acacia-bindgen/api/timeline/timeline.toml";
const TIMELINE_CSHARP_DIR: &str = "Timeline/Generated";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if has_flag(&args, "--check") {
        check(&args[1..]);
    }
    if let Some(api_file) = get_arg(&args, "--plugin-api") {
        return write_plugin_bindings(
            Path::new(&api_file),
            get_arg(&args, "--plugin-key").as_deref(),
            &get_arg(&args, "--plugin-out").map_or_else(|| PathBuf::from("."), PathBuf::from),
        );
    }

    // Descriptors come from every source in `api_sources::API_SOURCE_DIRS`,
    // resolved against this root: no caller picks the set of locations.
    let api_root = get_arg(&args, "--api-root")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));

    let rust_out = get_arg(&args, "--rust-out").map(PathBuf::from);
    let csharp_out = get_arg(&args, "--csharp-out").map(PathBuf::from);
    let header_out = get_arg(&args, "--header-out").map(PathBuf::from);

    let timeline_input = get_arg(&args, "--timeline-input").map(PathBuf::from);
    let timeline_out = get_arg(&args, "--timeline-out").map(PathBuf::from);

    let requires_api_model = rust_out.is_some() || csharp_out.is_some() || header_out.is_some();
    let model = requires_api_model.then(|| load_model(&api_root));

    if let Some(dir) = &rust_out {
        let model = model.as_ref().expect("API model should be loaded");
        std::fs::create_dir_all(dir)?;
        let outputs = rust_outputs(model);
        for (name, content) in &outputs {
            let path = rust_output_path(&api_root, dir, name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, content)?;
            eprintln!("Wrote {}", path.display());
        }
    }

    if let Some(dir) = &csharp_out {
        let model = model.as_ref().expect("API model should be loaded");
        std::fs::create_dir_all(dir)?;
        clean_generated_csharp(dir);
        for (path, content) in csharp_outputs(model, csharp_project_subfolder(dir)) {
            write_csharp_file(dir, &path, &content)?;
        }
        let shared_dir = match csharp_project_subfolder(dir) {
            Some(_) => dir.parent().unwrap().join("Shared"),
            None => dir.join("Shared"),
        };
        write_csharp_file(
            &shared_dir,
            "ComponentDescriptorKeys.g.cs",
            &acacia_bindgen::emit_csharp::emit_csharp_component_descriptor_keys(),
        )?;
        let editor_dir = match csharp_project_subfolder(dir) {
            Some(_) => dir.parent().unwrap().join("Editor"),
            None => dir.join("Editor"),
        };
        write_csharp_file(
            &editor_dir,
            "Inspection/ComponentTypes.g.cs",
            &acacia_bindgen::emit_csharp::emit_csharp_editor_component_types(),
        )?;
        eprintln!("Wrote C# files to {}", dir.display());
    }

    if let Some(path) = &header_out {
        let model = model.as_ref().expect("API model should be loaded");
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let content = acacia_bindgen::emit_c_header::emit_c_header(model);
        std::fs::write(path, content)?;
        eprintln!("Wrote {}", path.display());
    }

    if let Some(input_path) = &timeline_input {
        let out_dir = timeline_out.as_ref().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "--timeline-input requires --timeline-out",
            )
        })?;

        let api = load_timeline(input_path);
        std::fs::create_dir_all(out_dir)?;
        for (rel_path, content) in acacia_bindgen::emit_timeline::emit(&api) {
            let path = out_dir.join(&rel_path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, content)?;
            eprintln!("Wrote {}", path.display());
        }
    }

    if let Some(model) = &model {
        eprintln!("Done. {} types, {} functions", model.types.len(), model.functions.len());
    } else {
        eprintln!("Done.");
    }

    Ok(())
}

/// `--check`: emits every output in process, compares each with the file
/// committed for it under the API root, and exits nonzero naming each file that
/// drifted. It takes no output flag, so it never writes.
fn check(args: &[String]) -> ! {
    let mut api_root = PathBuf::from(".");
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--check" => {}
            "--api-root" => match rest.next() {
                Some(dir) => api_root = PathBuf::from(dir),
                None => fail("--api-root requires a directory"),
            },
            _ => fail(&format!("--check takes only --api-root; received {arg}")),
        }
    }

    let model = load_model(&api_root);
    let timeline = load_timeline(&api_root.join(TIMELINE_INPUT));
    let expected = expected_outputs(&model, &timeline);
    match binding_drift_in_dirs(
        &api_root,
        &expected,
        &[Path::new(ENGINE_CSHARP_DIR), Path::new(SHARED_CSHARP_DIR)],
    ) {
        Ok(drift) if drift.is_empty() => {
            println!("generated bindings are current");
            std::process::exit(0)
        }
        Ok(drift) => fail(&format!("generated binding drift detected: {}", drift.join(", "))),
        Err(error) => fail(&error.to_string()),
    }
}

fn fail(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(1)
}

fn load_model(api_root: &Path) -> ApiModel {
    let model = match ApiModel::load_workspace(api_root) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("Failed to load API descriptors: {}", e);
            std::process::exit(1);
        }
    };
    for w in &acacia_bindgen::validate::validate(&model) {
        eprintln!("Warning: {}", w.message);
    }
    model
}

/// Write one native plugin's bindings, generated from its API file.
fn write_plugin_bindings(
    api_file: &Path,
    import_key: Option<&str>,
    out_dir: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let source = std::fs::read_to_string(api_file)?;
    let bindings = acacia_bindgen::emit_plugin::emit(&source, import_key)?;
    std::fs::create_dir_all(out_dir)?;
    for (name, content) in [
        &bindings.c_header,
        &bindings.csharp,
        &bindings.rust,
        &bindings.rust_exports,
    ] {
        let path = out_dir.join(name);
        std::fs::write(&path, content)?;
        eprintln!("Wrote {}", path.display());
    }
    Ok(())
}

fn load_timeline(input_path: &Path) -> TimelineApi {
    let api = match acacia_bindgen::timeline_loader::load(input_path) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("Timeline load error: {}", e);
            std::process::exit(1);
        }
    };

    // Build-time validation. Warnings are surfaced to stderr; errors abort the run
    // before any C# is emitted so the existing TrackBinders.g.cs and friends never
    // diverge from a known-bad schema.
    let diagnostics = acacia_bindgen::timeline_validate::validate(&api);
    let (errors, warnings) = acacia_bindgen::timeline_validate::partition(&diagnostics);
    for w in &warnings {
        eprintln!(
            "Timeline schema warning{}: {}",
            w.track_index.map(|i| format!(" [track #{i}]")).unwrap_or_default(),
            w.message
        );
    }
    if !errors.is_empty() {
        for e in &errors {
            eprintln!(
                "Timeline schema error{}: {}",
                e.track_index.map(|i| format!(" [track #{i}]")).unwrap_or_default(),
                e.message
            );
        }
        std::process::exit(1);
    }
    api
}

fn rust_output_path(api_root: &Path, rust_out: &Path, name: &str) -> PathBuf {
    let module = name.split('/').next().unwrap_or(name);
    let module = module.strip_suffix(".rs").unwrap_or(module);
    if let Some(package) = module.strip_prefix("ffi_types_") {
        return api_root
            .join("crates")
            .join(format!("acacia-{package}-ffi"))
            .join("src")
            .join(name);
    }
    rust_out.join(name)
}

/// The Rust outputs, by file name, in write order.
fn rust_outputs(model: &ApiModel) -> Vec<(String, String)> {
    use acacia_bindgen::emit_rust;
    [
        ("ffi_types.rs", emit_rust::emit_rust_ffi_types(model)),
        (
            "managed_component_enablement.rs",
            emit_rust::emit_rust_managed_component_enablement(model),
        ),
        ("ffi_retain.rs", emit_rust::emit_rust_ffi_retain(model)),
        (
            "pbr_parameters.rs",
            acacia_bindgen::emit_material::rust_parameters(model),
        ),
        (
            "builtin_material_fields.rs",
            acacia_bindgen::emit_material::rust_builtin_fields(model),
        ),
        (
            "material_property_keys.rs",
            acacia_bindgen::emit_material::rust_material_keys(model),
        ),
    ]
    .into_iter()
    .map(|(name, content)| (name.to_owned(), content))
    .chain(emit_rust::emit_rust_ffi_modules(model))
    .collect()
}

/// The C# outputs for a `--csharp-out` folder, relative to it, in write order:
/// a later entry for the same path replaces an earlier one.
fn csharp_outputs(model: &ApiModel, project_subfolder: Option<&str>) -> Vec<(String, String)> {
    use acacia_bindgen::emit_csharp;
    let mut outputs = emit_csharp::emit_csharp_ffi_types(model);
    let project_files = [
        emit_csharp::emit_csharp_native_methods(model),
        emit_csharp::emit_csharp_managed_component_kinds(model),
        acacia_bindgen::emit_ui_properties::emit_csharp_property_surfaces(),
        acacia_bindgen::emit_material::csharp_keys(model),
    ];
    for (path, content) in project_files.into_iter().flatten() {
        if csharp_path_matches_project(project_subfolder, &path) {
            outputs.push((csharp_project_relative_path(project_subfolder, &path), content));
        }
    }
    outputs
}

/// Every committed output, relative to the API root, with the text emitted for it.
fn expected_outputs(model: &ApiModel, timeline: &TimelineApi) -> Vec<(PathBuf, String)> {
    let rust_dir = Path::new(RUST_OUTPUT_DIR);
    let mut expected: Vec<(PathBuf, String)> = rust_outputs(model)
        .into_iter()
        .map(|(name, content)| (rust_output_path(Path::new(""), rust_dir, &name), content))
        .collect();
    expected.push((
        rust_dir.join(HEADER_NAME),
        acacia_bindgen::emit_c_header::emit_c_header(model),
    ));

    let mut csharp = BTreeMap::new();
    for (path, content) in csharp_outputs(model, Some("Engine")) {
        csharp.insert(PathBuf::from(path), content);
    }
    for (path, content) in acacia_bindgen::emit_timeline::emit(timeline) {
        csharp.insert(Path::new(TIMELINE_CSHARP_DIR).join(path), content);
    }
    let engine_dir = Path::new(ENGINE_CSHARP_DIR);
    expected.extend(
        csharp
            .into_iter()
            .map(|(path, content)| (engine_dir.join(path), content)),
    );
    expected.push((
        Path::new(SHARED_CSHARP_DIR).join("ComponentDescriptorKeys.g.cs"),
        acacia_bindgen::emit_csharp::emit_csharp_component_descriptor_keys(),
    ));
    expected.push((
        Path::new(EDITOR_CSHARP_DIR).join("Inspection/ComponentTypes.g.cs"),
        acacia_bindgen::emit_csharp::emit_csharp_editor_component_types(),
    ));

    expected
}

/// Each expected output against the file committed at its path under `root`,
/// then every committed `.g.cs` under `generated_dirs` that no output names.
fn binding_drift_in_dirs(
    root: &Path,
    expected: &[(PathBuf, String)],
    generated_dirs: &[&Path],
) -> io::Result<Vec<String>> {
    let mut drift = Vec::new();
    for (path, content) in expected {
        let label = binding_path_label(path);
        let committed_path = root.join(path);
        match std::fs::read(&committed_path) {
            Ok(committed) if committed == content.as_bytes() => {}
            Ok(_) => drift.push(format!("{label} (content differs)")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                drift.push(format!("{label} (missing)"));
            }
            Err(error) => {
                return Err(io::Error::new(
                    error.kind(),
                    format!("read {}: {error}", committed_path.display()),
                ));
            }
        }
    }

    let mut committed = Vec::new();
    for dir in generated_dirs {
        collect_generated_csharp(root, dir, &mut committed)?;
    }
    committed.sort();
    for path in committed {
        if !expected.iter().any(|(expected, _)| *expected == path) {
            drift.push(format!("{} (not emitted by acacia-bindgen)", binding_path_label(&path)));
        }
    }
    Ok(drift)
}

fn binding_path_label(path: &Path) -> String {
    path.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/")
}

/// The `.g.cs` files under `root/dir`, as paths relative to `root`, skipping
/// .NET build output.
fn collect_generated_csharp(root: &Path, dir: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    let read_error =
        |error: io::Error| io::Error::new(error.kind(), format!("read dir {}: {error}", root.join(dir).display()));
    for entry in std::fs::read_dir(root.join(dir)).map_err(read_error)? {
        let entry = entry.map_err(read_error)?;
        let name = entry.file_name();
        let path = dir.join(&name);
        if entry.file_type().map_err(read_error)?.is_dir() {
            if name != "bin" && name != "obj" {
                collect_generated_csharp(root, &path, files)?;
            }
        } else if name.to_str().is_some_and(|name| name.ends_with(".g.cs")) {
            files.push(path);
        }
    }
    Ok(())
}

fn get_arg(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|arg| arg == flag)
}

fn write_csharp_file(dir: &std::path::Path, rel_path: &str, content: &str) -> std::io::Result<()> {
    let full_path = dir.join(rel_path);
    if let Some(parent) = full_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&full_path, content)
}

fn csharp_project_subfolder(dir: &std::path::Path) -> Option<&'static str> {
    match dir.file_name().and_then(|name| name.to_str()) {
        Some("Engine") => Some("Engine"),
        _ => None,
    }
}

fn csharp_path_matches_project(project_subfolder: Option<&str>, rel_path: &str) -> bool {
    let Some(project_subfolder) = project_subfolder else {
        return true;
    };
    rel_path
        .split_once('/')
        .is_some_and(|(folder, _)| folder == project_subfolder)
}

fn csharp_project_relative_path(project_subfolder: Option<&str>, rel_path: &str) -> String {
    let Some(project_subfolder) = project_subfolder else {
        return rel_path.to_string();
    };
    rel_path
        .strip_prefix(project_subfolder)
        .and_then(|path| path.strip_prefix('/'))
        .unwrap_or(rel_path)
        .to_string()
}

fn clean_generated_csharp(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if is_timeline_generated_dir(&path) {
                continue;
            }
            clean_generated_csharp(&path);
            let _ = std::fs::remove_dir(&path);
        } else if path.extension().is_some_and(|e| e == "cs")
            && let Ok(content) = std::fs::read_to_string(&path)
            && content.starts_with("// Auto-generated by acacia-bindgen")
        {
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn is_timeline_generated_dir(path: &std::path::Path) -> bool {
    path.file_name().and_then(|name| name.to_str()) == Some("Generated")
        && path
            .parent()
            .and_then(|parent| parent.file_name())
            .and_then(|name| name.to_str())
            == Some("Timeline")
}

#[cfg(test)]
#[path = "tests/main/mod.rs"]
mod tests;
