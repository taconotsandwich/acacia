use std::path::{Path, PathBuf};

use acacia_engine_packages::ResolvedEnginePackages;

use super::{xml_escape, ProjectError, PROJECT_AUDIO_MIXER_CONFIG, PROJECT_INPUT_SETTINGS};

pub(super) fn additional_files(
    project: &Path,
    packages: &ResolvedEnginePackages,
    references: &[PathBuf],
) -> Result<String, ProjectError> {
    let mut paths = vec![
        project.join("assets").join("**").join("*.acaciadata"),
        project
            .join(acacia_paths::PROJECT_MACHINE_LOCAL_DIR)
            .join("bindings")
            .join("morphs")
            .join("**")
            .join("*.acaciadata"),
    ];
    for (package, relative) in [
        ("acacia-audio", PROJECT_AUDIO_MIXER_CONFIG),
        ("acacia-input", PROJECT_INPUT_SETTINGS),
    ] {
        let path = project.join(relative);
        if packages.contains(package) && path.is_file() {
            paths.push(path);
        }
    }
    if packages.contains("acacia-input") {
        let directory =
            acacia_paths::project_cache_dir(&std::path::absolute(project)?).join("input/layouts");
        std::fs::create_dir_all(&directory)?;
        for (name, source) in [
            (
                "Keyboard",
                include_str!("../../../../acacia-input/layouts/Keyboard.acaciadata"),
            ),
            (
                "Mouse",
                include_str!("../../../../acacia-input/layouts/Mouse.acaciadata"),
            ),
            (
                "Gamepad",
                include_str!("../../../../acacia-input/layouts/Gamepad.acaciadata"),
            ),
            (
                "TouchScreen",
                include_str!("../../../../acacia-input/layouts/TouchScreen.acaciadata"),
            ),
        ] {
            let path = directory.join(format!("{name}.acaciadata"));
            if std::fs::read_to_string(&path).ok().as_deref() != Some(source) {
                std::fs::write(&path, source)?;
            }
            paths.push(path);
        }
        let mut provider_layouts = Vec::new();
        for reference in references {
            let reference = if reference.is_absolute() {
                reference.clone()
            } else {
                project.join(reference)
            };
            let Some(parent) = reference.parent() else {
                continue;
            };
            let directory = parent.join("layouts");
            if !directory.is_dir() {
                continue;
            }
            for entry in std::fs::read_dir(directory)? {
                let path = entry?.path();
                if path.is_file()
                    && path
                        .extension()
                        .is_some_and(|extension| extension == "acaciadata")
                {
                    provider_layouts.push(path.canonicalize()?);
                }
            }
        }
        provider_layouts.sort();
        provider_layouts.dedup();
        paths.extend(provider_layouts);
    }
    let own_layouts = if packages.contains("acacia-input") {
        "\n    <AdditionalFiles Include=\"$(MSBuildProjectDirectory)/layouts/**/*.toml\" Exclude=\"@(AdditionalFiles)\" />"
    } else {
        ""
    };
    Ok(paths
        .iter()
        .map(|path| {
            format!(
                "    <AdditionalFiles Include=\"{}\" />",
                xml_escape(&path.to_string_lossy())
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
        + own_layouts)
}

fn collect_layouts(directory: &Path, paths: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect_layouts(&path, paths)?;
        } else if path.is_file()
            && path
                .extension()
                .is_some_and(|extension| extension == "toml")
        {
            paths.push(path.canonicalize()?);
        }
    }
    Ok(())
}
