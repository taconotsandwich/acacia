use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use acacia_bindgen::timeline_loader::TimelineApi;
use acacia_bindgen::ApiModel;

/// Where `--check` finds each committed output, relative to the API root.
const RUST_OUTPUT_DIR: &str = "bindings/output";
const HEADER_NAME: &str = "acacia.h";
const ENGINE_CSHARP_DIR: &str = "dotnet/Acacia/Engine";
const TIMELINE_INPUT: &str = "crates/acacia-bindgen/api/timeline/timeline.toml";
const TIMELINE_CSHARP_DIR: &str = "Timeline/Generated";
const EDITOR_ROUTES: &str = "dotnet/Acacia/Editor/EditorRoutes.g.cs";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if has_flag(&args, "--check") {
        check(&args[1..]);
    }

    // Descriptors come from every source in `api_sources::API_SOURCE_DIRS`,
    // resolved against this root: no caller picks the set of locations.
    let api_root = get_arg(&args, "--api-root")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));

    let rust_out = get_arg(&args, "--rust-out").map(PathBuf::from);
    let csharp_out = get_arg(&args, "--csharp-out").map(PathBuf::from);
    let editor_routes_out = get_arg(&args, "--editor-routes-out").map(PathBuf::from);
    let header_out = get_arg(&args, "--header-out").map(PathBuf::from);
    let audio_bus_config = get_arg(&args, "--audio-bus-config").map(PathBuf::from);
    let audio_bus_csharp_out = get_arg(&args, "--audio-bus-csharp-out").map(PathBuf::from);
    let audio_bus_next_id = has_flag(&args, "--audio-bus-next-id");
    let audio_bus_namespace =
        get_arg(&args, "--audio-bus-namespace").unwrap_or_else(|| "Acacia.Engine".to_string());
    let audio_bus_class =
        get_arg(&args, "--audio-bus-class").unwrap_or_else(|| "ProjectAudioBuses".to_string());

    let timeline_input = get_arg(&args, "--timeline-input").map(PathBuf::from);
    let timeline_out = get_arg(&args, "--timeline-out").map(PathBuf::from);

    let requires_api_model = rust_out.is_some() || csharp_out.is_some() || header_out.is_some();
    let model = requires_api_model.then(|| load_model(&api_root));

    if let Some(dir) = &rust_out {
        let model = model.as_ref().expect("API model should be loaded");
        std::fs::create_dir_all(dir)?;
        let outputs = rust_outputs(model);
        for (name, content) in &outputs {
            std::fs::write(dir.join(name), content)?;
        }
        for (name, _) in &outputs {
            eprintln!("Wrote {}", dir.join(name).display());
        }
    }

    if let Some(dir) = &csharp_out {
        let model = model.as_ref().expect("API model should be loaded");
        std::fs::create_dir_all(dir)?;
        clean_generated_csharp(dir);
        for (path, content) in csharp_outputs(model, csharp_project_subfolder(dir)) {
            write_csharp_file(dir, &path, &content)?;
        }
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

    if let Some(path) = &editor_routes_out {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, acacia_bindgen::emit_editor_routes::emit())?;
        eprintln!("Wrote {}", path.display());
    }

    if let Some(config_path) = &audio_bus_config {
        if audio_bus_next_id {
            let source = std::fs::read_to_string(config_path)?;
            let next_id = acacia_bindgen::audio_bus_gen::next_available_project_bus_id(
                &source,
                config_path.display().to_string(),
            )?;
            println!("{next_id}");
        }

        if audio_bus_csharp_out.is_some() || csharp_out.is_some() {
            let output_path = match &audio_bus_csharp_out {
                Some(path) => path.clone(),
                None => csharp_out
                    .as_ref()
                    .map(|dir| dir.join("ProjectAudioBuses.g.cs"))
                    .ok_or_else(|| {
                        std::io::Error::new(
                            std::io::ErrorKind::InvalidInput,
                            "--audio-bus-config requires --audio-bus-csharp-out or --csharp-out",
                        )
                    })?,
            };
            let buses = acacia_bindgen::audio_bus_gen::load_audio_bus_config(config_path)?;
            let content = acacia_bindgen::audio_bus_gen::emit_csharp_audio_buses(
                &buses,
                &audio_bus_namespace,
                &audio_bus_class,
            )?;
            if let Some(parent) = output_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&output_path, content)?;
            eprintln!("Wrote {}", output_path.display());
        } else if !audio_bus_next_id {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "--audio-bus-config requires --audio-bus-csharp-out, --csharp-out, or --audio-bus-next-id",
            )
            .into());
        }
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
        eprintln!(
            "Done. {} types, {} functions",
            model.types.len(),
            model.functions.len()
        );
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
    match binding_drift(&api_root, &expected, Path::new(ENGINE_CSHARP_DIR)) {
        Ok(drift) if drift.is_empty() => {
            println!("generated bindings are current");
            std::process::exit(0)
        }
        Ok(drift) => fail(&format!(
            "generated binding drift detected: {}",
            drift.join(", ")
        )),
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
            w.track_index
                .map(|i| format!(" [track #{i}]"))
                .unwrap_or_default(),
            w.message
        );
    }
    if !errors.is_empty() {
        for e in &errors {
            eprintln!(
                "Timeline schema error{}: {}",
                e.track_index
                    .map(|i| format!(" [track #{i}]"))
                    .unwrap_or_default(),
                e.message
            );
        }
        std::process::exit(1);
    }
    api
}

/// The Rust outputs, by file name, in the order `--rust-out` writes them.
fn rust_outputs(model: &ApiModel) -> [(&'static str, String); 8] {
    use acacia_bindgen::emit_rust;
    [
        (
            "layout_assertions.rs",
            emit_rust::emit_rust_assertions(model),
        ),
        ("ffi_types.rs", emit_rust::emit_rust_ffi_types(model)),
        (
            "layout_hashes.rs",
            acacia_bindgen::emit_layout_hashes::emit_layout_hashes(model),
        ),
        (
            "managed_component_kinds.rs",
            emit_rust::emit_rust_managed_component_kinds(model),
        ),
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
            "pbr_slots.rs",
            acacia_bindgen::emit_material::rust_slots(model),
        ),
    ]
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
        acacia_bindgen::emit_material::csharp(model),
    ];
    for (path, content) in project_files.into_iter().flatten() {
        if csharp_path_matches_project(project_subfolder, &path) {
            outputs.push((
                csharp_project_relative_path(project_subfolder, &path),
                content,
            ));
        }
    }
    let contract = if project_subfolder == Some("Engine") {
        "UI/UiAbi.g.cs"
    } else {
        "Engine/UI/UiAbi.g.cs"
    };
    outputs.push((
        contract.to_string(),
        acacia_bindgen::emit_ui_contract::emit(),
    ));
    outputs
}

/// Every committed output, relative to the API root, with the text emitted for it.
fn expected_outputs(model: &ApiModel, timeline: &TimelineApi) -> Vec<(PathBuf, String)> {
    let rust_dir = Path::new(RUST_OUTPUT_DIR);
    let mut expected: Vec<(PathBuf, String)> = rust_outputs(model)
        .into_iter()
        .map(|(name, content)| (rust_dir.join(name), content))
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
        PathBuf::from(EDITOR_ROUTES),
        acacia_bindgen::emit_editor_routes::emit(),
    ));
    expected
}

/// Each expected output against the file committed at its path under `root`,
/// then every committed `.g.cs` under `generated_dir` that no output names.
fn binding_drift(
    root: &Path,
    expected: &[(PathBuf, String)],
    generated_dir: &Path,
) -> io::Result<Vec<String>> {
    let mut drift = Vec::new();
    for (path, content) in expected {
        let committed_path = root.join(path);
        match std::fs::read(&committed_path) {
            Ok(committed) if committed == content.as_bytes() => {}
            Ok(_) => drift.push(format!("{} (content differs)", path.display())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                drift.push(format!("{} (missing)", path.display()));
            }
            Err(error) => {
                return Err(io::Error::new(
                    error.kind(),
                    format!("read {}: {error}", committed_path.display()),
                ))
            }
        }
    }

    let mut committed = Vec::new();
    collect_generated_csharp(root, generated_dir, &mut committed)?;
    committed.sort();
    for path in committed {
        if !expected.iter().any(|(expected, _)| *expected == path) {
            drift.push(format!(
                "{} (not emitted by acacia-bindgen)",
                path.display()
            ));
        }
    }
    Ok(drift)
}

/// The `.g.cs` files under `root/dir`, as paths relative to `root`, skipping
/// .NET build output.
fn collect_generated_csharp(root: &Path, dir: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    let read_error = |error: io::Error| {
        io::Error::new(
            error.kind(),
            format!("read dir {}: {error}", root.join(dir).display()),
        )
    };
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
        } else if path.extension().is_some_and(|e| e == "cs") {
            if let Ok(content) = std::fs::read_to_string(&path) {
                if content.starts_with("// Auto-generated by acacia-bindgen") {
                    let _ = std::fs::remove_file(&path);
                }
            }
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
