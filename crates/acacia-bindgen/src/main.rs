use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();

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
    let model = if requires_api_model {
        match acacia_bindgen::loader::ApiModel::load_workspace(&api_root) {
            Ok(m) => Some(m),
            Err(e) => {
                eprintln!("Failed to load API descriptors: {}", e);
                std::process::exit(1);
            }
        }
    } else {
        None
    };

    if let Some(model) = &model {
        for w in &acacia_bindgen::validate::validate(model) {
            eprintln!("Warning: {}", w.message);
        }
    }

    if let Some(dir) = &rust_out {
        let model = model.as_ref().expect("API model should be loaded");
        std::fs::create_dir_all(dir)?;
        let content = acacia_bindgen::emit_rust::emit_rust_assertions(model);
        std::fs::write(dir.join("layout_assertions.rs"), content)?;
        let ffi_types = acacia_bindgen::emit_rust::emit_rust_ffi_types(model);
        std::fs::write(dir.join("ffi_types.rs"), ffi_types)?;
        let layout_hashes = acacia_bindgen::emit_layout_hashes::emit_layout_hashes(model);
        std::fs::write(dir.join("layout_hashes.rs"), layout_hashes)?;
        let managed_components =
            acacia_bindgen::emit_rust::emit_rust_managed_component_kinds(model);
        std::fs::write(dir.join("managed_component_kinds.rs"), managed_components)?;
        let ffi_retain = acacia_bindgen::emit_rust::emit_rust_ffi_retain(model);
        std::fs::write(dir.join("ffi_retain.rs"), ffi_retain)?;
        eprintln!("Wrote {}", dir.join("layout_assertions.rs").display());
        eprintln!("Wrote {}", dir.join("ffi_types.rs").display());
        eprintln!("Wrote {}", dir.join("layout_hashes.rs").display());
        eprintln!("Wrote {}", dir.join("managed_component_kinds.rs").display());
        eprintln!("Wrote {}", dir.join("ffi_retain.rs").display());
    }

    if let Some(dir) = &csharp_out {
        let model = model.as_ref().expect("API model should be loaded");
        std::fs::create_dir_all(dir)?;
        clean_generated_csharp(dir);
        let project_subfolder = csharp_project_subfolder(dir);

        let ffi_types = acacia_bindgen::emit_csharp::emit_csharp_ffi_types(model);
        for (path, content) in ffi_types.iter() {
            write_csharp_file(dir, path, content)?;
        }

        let methods = acacia_bindgen::emit_csharp::emit_csharp_native_methods(model);
        for (path, content) in methods.iter() {
            if csharp_path_matches_project(project_subfolder, path) {
                let path = csharp_project_relative_path(project_subfolder, path);
                write_csharp_file(dir, &path, content)?;
            }
        }

        let managed_components =
            acacia_bindgen::emit_csharp::emit_csharp_managed_component_kinds(model);
        for (path, content) in managed_components.iter() {
            if csharp_path_matches_project(project_subfolder, path) {
                let path = csharp_project_relative_path(project_subfolder, path);
                write_csharp_file(dir, &path, content)?;
            }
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
mod tests {
    use super::*;

    #[test]
    fn csharp_cleaner_preserves_timeline_generated_files() {
        let root =
            std::env::temp_dir().join(format!("acacia-bindgen-cleaner-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let timeline = root.join("Timeline").join("Generated");
        std::fs::create_dir_all(&timeline).unwrap();

        let generated_header = "// Auto-generated by acacia-bindgen. Do not edit.\n";
        std::fs::write(root.join("NativeMethods.g.cs"), generated_header).unwrap();
        std::fs::write(timeline.join("TrackTypeIds.g.cs"), generated_header).unwrap();

        clean_generated_csharp(&root);

        assert!(!root.join("NativeMethods.g.cs").exists());
        assert!(timeline.join("TrackTypeIds.g.cs").exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}
