use std::{
    io::Write,
    path::{Path, PathBuf},
};

use super::ProjectError;
use super::csharp_project_namespace;
use super::templates::*;

/// Project-relative path of the typed mixer settings. The runtime mixer reads
/// them, the editor edits them, and their bus list is the audio-bus generator's
/// only input.
pub const PROJECT_AUDIO_MIXER_CONFIG: &str = "settings/project/audio_mixer.acaciadata";

/// Project-relative path of the input settings. The engine reads its
/// `[input.schemes]`, and so does the `ControlSchemes` generator.
pub const PROJECT_INPUT_SETTINGS: &str = "settings/project/input.acaciadata";

/// Failure resolving which `.csproj` under a project is the *entry* game
/// assembly (the one the engine loads and that emits the runtime bootstrap).
///
/// A game project may be a single entry `.csproj` or an entry plus one or more
/// library `.csproj` files wired via `ProjectReference`. When more than one is
/// present the entry must be named explicitly via `[scripting].entry_assembly`
/// in `acacia.toml`; there is no silent first-match guess.
#[derive(Debug, thiserror::Error)]
pub enum EntryProjectError {
    /// No `.csproj` was found under the scripts directory at all.
    #[error("no C# script project (.csproj) found under {0}")]
    NoCsproj(String),

    /// Multiple `.csproj` files exist but `[scripting].entry_assembly` is unset,
    /// so the entry assembly is ambiguous.
    #[error(
        "multiple C# script projects were found under {dir}, so the entry game \
         assembly is ambiguous. Set `entry_assembly` under [scripting] in acacia.toml \
         to the assembly name of the entry project (the one the engine loads at \
         startup).\ncandidates:\n{list}"
    )]
    Ambiguous { dir: String, list: String },

    /// `[scripting].entry_assembly` is set but no `.csproj` produces that
    /// assembly name.
    #[error(
        "[scripting].entry_assembly = \"{name}\" in acacia.toml does not match the \
         assembly name of any C# script project under {dir}.\ncandidates (assembly \
         name = project):\n{list}"
    )]
    EntryNotFound { name: String, dir: String, list: String },
}

/// Derive the produced assembly name of a `.csproj`: the `<AssemblyName>` value
/// when present, otherwise the file stem. Mirrors the derivation used by the
/// metadata extractor and the runtime host so the same name resolves the entry
/// everywhere.
pub fn csproj_assembly_name(csproj: &Path) -> String {
    let stem = csproj
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("GameAssembly");
    let Ok(text) = std::fs::read_to_string(csproj) else {
        return stem.to_string();
    };
    let Some(start) = text.find("<AssemblyName>") else {
        return stem.to_string();
    };
    let value_start = start + "<AssemblyName>".len();
    let Some(relative_end) = text[value_start..].find("</AssemblyName>") else {
        return stem.to_string();
    };
    let value = text[value_start..value_start + relative_end].trim();
    if value.is_empty() {
        stem.to_string()
    } else {
        value.to_string()
    }
}

/// Recursively collect every `.csproj` under `dir`, skipping build-output and
/// hidden directories (`bin`, `obj`, `target`, `caches`, and any starting with `.`).
/// Deterministic: the result is sorted by path.
pub fn collect_csprojs(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect_csprojs_inner(dir, &mut out);
    out.sort();
    out
}

fn collect_csprojs_inner(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let skip = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| {
                    matches!(n, "bin" | "obj" | "target" | acacia_paths::PROJECT_MACHINE_LOCAL_DIR)
                        || n.starts_with('.')
                })
                .unwrap_or(false);
            if !skip {
                collect_csprojs_inner(&path, out);
            }
        } else if path.extension().and_then(|e| e.to_str()) == Some("csproj") {
            out.push(path);
        }
    }
}

/// Resolve the single *entry* game `.csproj` under `scripts_dir`.
///
/// Resolution rules (no silent guessing):
/// - exactly one `.csproj` -> that is the entry, regardless of `entry_assembly`;
/// - multiple `.csproj` + `entry_assembly` set -> the one whose assembly name
///   matches (`EntryNotFound` if none match);
/// - multiple `.csproj` + `entry_assembly` unset -> `Ambiguous` (loud error);
/// - zero `.csproj` -> `NoCsproj` (callers treat this as "no scripts to build").
pub fn resolve_entry_csproj(scripts_dir: &Path, entry_assembly: Option<&str>) -> Result<PathBuf, EntryProjectError> {
    let candidates = collect_csprojs(scripts_dir);
    match candidates.len() {
        0 => Err(EntryProjectError::NoCsproj(scripts_dir.display().to_string())),
        1 => Ok(candidates.into_iter().next().expect("len checked")),
        _ => {
            let format_list = || {
                candidates
                    .iter()
                    .map(|c| format!("  - {} = {}", csproj_assembly_name(c), c.display()))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            match entry_assembly {
                Some(name) => candidates
                    .iter()
                    .find(|c| csproj_assembly_name(c) == name)
                    .cloned()
                    .ok_or_else(|| EntryProjectError::EntryNotFound {
                        name: name.to_string(),
                        dir: scripts_dir.display().to_string(),
                        list: format_list(),
                    }),
                None => Err(EntryProjectError::Ambiguous {
                    dir: scripts_dir.display().to_string(),
                    list: format_list(),
                }),
            }
        }
    }
}

/// Ensure a project-named `.csproj` exists in `assets/scripts/csharp/`. Creates it from
/// the default template if missing. Returns the path to the `.csproj`.
pub fn ensure_csproj(project_dir: &Path, name: &str) -> Result<PathBuf, ProjectError> {
    let scripts_dir = project_dir.join("assets/scripts/csharp");
    let namespace = csharp_project_namespace(name);
    let csproj_path = scripts_dir.join(format!("{}.csproj", namespace));
    write_dotnet_global_json(project_dir)?;

    if csproj_path.exists() {
        return Ok(csproj_path);
    }

    std::fs::create_dir_all(&scripts_dir)?;

    std::fs::write(&csproj_path, DEFAULT_CSPROJ.replace("{namespace}", &namespace))?;

    // Create SampleBehaviour.cs if no .cs files exist yet.
    let has_cs = std::fs::read_dir(&scripts_dir)?
        .flatten()
        .any(|e| e.path().extension().is_some_and(|ext| ext == "cs"));

    if !has_cs {
        std::fs::write(
            scripts_dir.join("SampleBehaviour.cs"),
            DEFAULT_SAMPLE_BEHAVIOUR.replace("{namespace}", &namespace),
        )?;
    }

    Ok(csproj_path)
}

/// Pin the project's .NET SDK and `Acacia.Sdk` MSBuild SDK in its `global.json`.
///
/// A missing file is created. Any other pin is refused and left as it is: a
/// newer engine's pin, and any other content, which belongs to the user.
pub fn write_dotnet_global_json(project_dir: &Path) -> Result<(), ProjectError> {
    let path = project_dir.join("global.json");
    let expected = pinned_project_global_json();
    match std::fs::read(&path) {
        Ok(contents) => match classify_project_dotnet_sdk_pin(&contents) {
            ProjectDotnetSdkPin::Current => return Ok(()),
            ProjectDotnetSdkPin::Newer { project, pinned } => {
                return Err(ProjectError::Other(format!(
                    "{} pins .NET SDK {project}, newer than this engine's {pinned}: \
                     the project was pinned by a newer engine",
                    path.display()
                )));
            }
            ProjectDotnetSdkPin::Foreign => {
                return Err(ProjectError::Other(format!(
                    "existing {} does not match Acacia's pinned .NET SDK \
                     configuration; expected:\n{}",
                    path.display(),
                    expected.trim_end()
                )));
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }

    replace_file_atomically(&path, expected.as_bytes())?;
    Ok(())
}

/// Write `bytes` to `path` through a temporary file in the same directory and
/// a rename, so a reader sees the old file or the new one, never a partial one.
fn replace_file_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let file_name = path.file_name().map(|name| name.to_string_lossy()).unwrap_or_default();
    let temporary = path.with_file_name(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4()));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let replaced = written.and_then(|()| std::fs::rename(&temporary, path));
    if replaced.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    replaced
}

/// Ensure a `.sln` file exists in the project root. If one already exists it is
/// returned as-is; otherwise a new one is created. Returns the path to the `.sln`.
pub fn ensure_sln(project_dir: &Path, name: &str) -> Result<PathBuf, ProjectError> {
    // Check for any existing .sln file.
    for entry in std::fs::read_dir(project_dir)?.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "sln") {
            return Ok(path);
        }
    }

    let namespace = csharp_project_namespace(name);
    let project_guid = format!("{{{}}}", uuid::Uuid::new_v4().to_string().to_uppercase());
    let sln_content = DEFAULT_SLN
        .replace("{project_guid}", &project_guid)
        .replace("{project_name}", &namespace);
    let sln_name = format!("{}.sln", namespace);
    let sln_path = project_dir.join(&sln_name);
    std::fs::write(&sln_path, sln_content)?;

    Ok(sln_path)
}

#[cfg(test)]
#[path = "../tests/scaffold/dotnet_project/entry_resolution_tests/mod.rs"]
mod entry_resolution_tests;
