//! Checks a finished bundle copy: nothing a tool, the engine library built
//! for tests or a bundled library loads may come from outside the bundle
//! except the operating system's own libraries, and no run-path entry may
//! leave the bundle.

use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use acacia_paths::install::{Bundle, Tool};

use super::NativeLibsError;

/// The sonames the operating system provides on every Linux the bundle
/// targets: the C, C++ and zlib runtimes, the dynamic loader, ALSA and udev.
const LINUX_OS_LIBRARIES: &[&str] = &[
    "libc.so.6",
    "libm.so.6",
    "libz.so.1",
    "libgcc_s.so.1",
    "libstdc++.so.6",
    "ld-linux-x86-64.so.2",
    "ld-linux-aarch64.so.1",
    "libasound.so.2",
    "libudev.so.1",
];

/// What a judged file is, which says where `@executable_path` points from it
/// and which install name it must carry.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Judged {
    Tool(Tool),
    /// The engine library built for tests. A test host outside the bundle
    /// loads it by its path, so no run path of it may name the executable.
    TestRuntime,
    /// A library the bundle carries in its native libraries directory.
    Library,
}

/// The files whose loads are judged: every tool, the engine library built for
/// tests, and every library the bundle carries beside them.
fn judged_files(bundle: &Bundle) -> Result<Vec<(PathBuf, Judged)>, NativeLibsError> {
    let mut files: Vec<(PathBuf, Judged)> = Tool::ALL
        .into_iter()
        .map(|tool| (bundle.tool(tool), Judged::Tool(tool)))
        .chain([(bundle.test_runtime_library(), Judged::TestRuntime)])
        .filter(|(path, _)| path.is_file())
        .collect();
    let libs = bundle.native_libs_dir();
    if libs.is_dir() {
        let mut names: Vec<PathBuf> = fs::read_dir(&libs)
            .map_err(|source| NativeLibsError::IO {
                action: "read",
                path: libs.clone(),
                source,
            })?
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .map(|entry| entry.path())
            .collect();
        names.sort();
        files.extend(names.into_iter().map(|path| (path, Judged::Library)));
    }
    Ok(files)
}

/// `path` with `.` and `..` resolved by name, so a run-path entry is judged
/// without the bundle's files needing to exist.
fn normalized(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// Where a run-path `entry` points for the file in `dir`, or `None` when it
/// is not relative to the loading file or to `tool_dir`, the tool's directory
/// when the executable that loads the file is a tool of the bundle.
fn expand(entry: &str, dir: &Path, tool_dir: Option<&Path>) -> Option<PathBuf> {
    let (head, rest) = entry.split_once('/').unwrap_or((entry, ""));
    let base = match head {
        "$ORIGIN" | "@loader_path" => dir,
        "@executable_path" => tool_dir?,
        _ => return None,
    };
    Some(normalized(&base.join(rest)))
}

/// One loaded file's judged facts.
struct Loads {
    needed: Vec<String>,
    run_paths: Vec<String>,
    macho: bool,
    id: Option<String>,
}

fn read_loads(path: &Path) -> Result<Option<Loads>, NativeLibsError> {
    let bytes = fs::read(path).map_err(|source| NativeLibsError::IO {
        action: "read",
        path: path.to_path_buf(),
        source,
    })?;
    let head: Option<[u8; 16]> = bytes.get(..16).and_then(|head| head.try_into().ok());
    match head.and_then(|head| goblin::peek_bytes(&head).ok()) {
        Some(goblin::Hint::Elf(_)) => {
            let elf = goblin::elf::Elf::parse(&bytes).map_err(|source| NativeLibsError::ParseBinary {
                path: path.to_path_buf(),
                source,
            })?;
            Ok(Some(Loads {
                needed: elf.libraries.iter().map(|lib| (*lib).to_owned()).collect(),
                run_paths: elf
                    .rpaths
                    .iter()
                    .chain(&elf.runpaths)
                    .flat_map(|paths| paths.split(':'))
                    .map(str::to_owned)
                    .collect(),
                macho: false,
                id: None,
            }))
        }
        Some(goblin::Hint::Mach(_) | goblin::Hint::MachFat(_)) => {
            let info = super::macho::read_macho(path)?;
            Ok(Some(Loads {
                needed: info.deps,
                run_paths: info.rpaths,
                macho: true,
                id: info.id,
            }))
        }
        _ => Ok(None),
    }
}

/// Every way `bundle` still depends on something outside itself.
pub(super) fn native_lib_problems(bundle: &Bundle) -> Result<Vec<String>, NativeLibsError> {
    let libs_dir = bundle.native_libs_dir();
    let root = libs_dir.parent().unwrap_or(&libs_dir).to_path_buf();
    let root = root.as_path();
    let mut problems = Vec::new();
    let judged = judged_files(bundle)?;
    // A prefix keeps its managed assemblies in `lib/dotnet`, beside the
    // native libraries: only a library file asks for the license folder.
    let carries_libraries = judged.iter().any(|(_, role)| *role == Judged::Library);
    for (path, role) in judged {
        let Some(loads) = read_loads(&path)? else {
            continue;
        };
        let dir = path.parent().unwrap_or(&path);
        let tool_dir = match role {
            Judged::Tool(_) => Some(dir),
            Judged::Library => Some(libs_dir.as_path()),
            Judged::TestRuntime => None,
        };
        let name = path.strip_prefix(root).unwrap_or(&path).display().to_string();
        let mut searched = Vec::new();
        for entry in &loads.run_paths {
            match expand(entry, dir, tool_dir) {
                Some(place) if place.starts_with(root) => searched.push(place),
                Some(place) => problems.push(format!(
                    "{name} has run path {entry}, which leaves the bundle: {}",
                    place.display()
                )),
                None => problems.push(format!(
                    "{name} has run path {entry}, which is not relative to the bundle"
                )),
            }
        }
        if loads.macho {
            let own = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
            if role == Judged::Library && loads.id.as_deref() != Some(&format!("@rpath/{own}")) {
                problems.push(format!("{name} has install name {:?}, not @rpath/{own}", loads.id));
            }
        }
        for dep in &loads.needed {
            let (resolved, is_os) = if loads.macho {
                let os = dep.starts_with("/usr/lib/") || dep.starts_with("/System/");
                let rpath_name = dep.strip_prefix("@rpath/");
                (
                    rpath_name.and_then(|lib| searched.iter().map(|place| place.join(lib)).find(|file| file.is_file())),
                    os,
                )
            } else {
                (
                    searched.iter().map(|place| place.join(dep)).find(|file| file.is_file()),
                    LINUX_OS_LIBRARIES.contains(&dep.as_str()),
                )
            };
            match (resolved, is_os) {
                (Some(_), _) if role == Judged::Tool(Tool::PlayChild) => {
                    problems.push(format!(
                        "{name} loads {dep}, and the play child loads no bundled library"
                    ));
                }
                (Some(_), _) | (None, true) => {}
                (None, false) => problems.push(format!(
                    "{name} loads {dep}, which is neither in the bundle nor an operating system library"
                )),
            }
        }
    }
    if carries_libraries {
        problems.extend(license_problems(&bundle.resources_dir().join("licenses/native")));
    }
    Ok(problems)
}

/// The license folder must name its source archives, and hold each.
fn license_problems(folder: &Path) -> Vec<String> {
    let sources = folder.join("SOURCES.txt");
    let Ok(text) = fs::read_to_string(&sources) else {
        return vec![format!("{} is missing", sources.display())];
    };
    let archives: Vec<&str> = text
        .lines()
        .filter_map(|line| line.trim().strip_prefix("archive: "))
        .collect();
    if archives.is_empty() {
        return vec![format!("{} names no source archive", sources.display())];
    }
    archives
        .into_iter()
        .filter(|archive| !folder.join(archive).is_file())
        .map(|archive| format!("source archive {archive} is missing from {}", folder.display()))
        .collect()
}

#[cfg(test)]
#[path = "../../tests/dev_bundle/native_libs/check.rs"]
mod tests;
