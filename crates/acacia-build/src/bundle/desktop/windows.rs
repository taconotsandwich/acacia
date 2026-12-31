use std::collections::{HashSet, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use acacia_process_supervisor::{check_cancellation, run_captured};
use acacia_project::toolchain::resolve_mingw_tool;
use object::{FileKind, Object};

use crate::BuildError;

pub(super) fn stage_mingw_runtime(
    bundle: &Path,
    deadline: Option<Instant>,
    canceled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(), BuildError> {
    let mut pending = VecDeque::new();
    collect_binaries(bundle, &mut pending, deadline, canceled)?;
    let mut compiler = None;
    let mut staged = HashSet::new();
    while let Some(binary) = pending.pop_front() {
        check_cancellation("inspect Windows runtime dependencies", deadline, canceled)?;
        for name in imported_runtime_dlls(&binary)? {
            if !staged.insert(name.to_ascii_lowercase()) {
                continue;
            }
            let destination = bundle.join(&name);
            if !destination.is_file() {
                let gcc = match &compiler {
                    Some(gcc) => gcc,
                    None => compiler.insert(resolve_mingw_tool("x86_64-w64-mingw32-gcc")?),
                };
                let source = runtime_dll_path(gcc, &name, deadline, canceled)?;
                std::fs::copy(source, &destination)?;
            }
            pending.push_back(destination);
        }
    }
    Ok(())
}

fn collect_binaries(
    directory: &Path,
    binaries: &mut VecDeque<PathBuf>,
    deadline: Option<Instant>,
    canceled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(), BuildError> {
    check_cancellation("scan Windows bundle", deadline, canceled)?;
    for entry in std::fs::read_dir(directory)? {
        check_cancellation("scan Windows bundle", deadline, canceled)?;
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect_binaries(&path, binaries, deadline, canceled)?;
        } else if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("exe") || extension.eq_ignore_ascii_case("dll"))
        {
            // Only PE binaries have a Windows import table to inspect.
            use std::io::Read;
            let mut signature = [0; 2];
            if std::fs::File::open(&path)?.read(&mut signature)? == 2 && signature == *b"MZ" {
                binaries.push_back(path);
            }
        }
    }
    Ok(())
}

fn tool_output(
    tool: &Path,
    arguments: &[&std::ffi::OsStr],
    deadline: Option<Instant>,
    canceled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<String, BuildError> {
    let output = run_captured(
        Command::new(tool).args(arguments).env("LC_ALL", "C"),
        "resolve Windows runtime dependency",
        deadline,
        canceled,
        &[],
    )?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "{} failed while resolving Windows runtime dependencies: {}",
            tool.display(),
            String::from_utf8_lossy(&output.stderr)
        ))
        .into());
    }
    String::from_utf8(output.stdout).map_err(|error| io::Error::other(error).into())
}

fn imported_runtime_dlls(binary: &Path) -> io::Result<Vec<String>> {
    let data = std::fs::read(binary)?;
    let imports = || match FileKind::parse(data.as_slice()).map_err(io::Error::other)? {
        FileKind::Pe32 => {
            runtime_imports(&object::read::pe::PeFile32::parse(data.as_slice()).map_err(io::Error::other)?)
        }
        FileKind::Pe64 => {
            runtime_imports(&object::read::pe::PeFile64::parse(data.as_slice()).map_err(io::Error::other)?)
        }
        _ => Err(io::Error::new(io::ErrorKind::InvalidData, "expected a PE binary")),
    };
    imports().map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", binary.display())))
}

fn runtime_imports<'data>(file: &impl Object<'data>) -> io::Result<Vec<String>> {
    let mut imports = Vec::new();
    // Includes ordinary and delay-load dependencies, including PE32 managed DLLs.
    for library in file.import_libraries().map_err(io::Error::other)? {
        let library = library.map_err(io::Error::other)?;
        let name = std::str::from_utf8(library.name()).map_err(io::Error::other)?;
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".dll")
            && ["libstdc++-", "libgcc_s_", "libwinpthread-"]
                .iter()
                .any(|prefix| lower.starts_with(prefix))
        {
            if name.contains(['/', '\\']) || name.contains(':') {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid runtime DLL name"));
            }
            imports.push(name.to_owned());
        }
    }
    Ok(imports)
}

fn runtime_dll_path(
    gcc: &Path,
    name: &str,
    deadline: Option<Instant>,
    canceled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<PathBuf, BuildError> {
    let argument = format!("-print-file-name={name}");
    let direct = PathBuf::from(tool_output(gcc, &[argument.as_ref()], deadline, canceled)?.trim());
    if direct.is_absolute() && direct.is_file() {
        return Ok(direct);
    }
    // Ask the same compiler that links the game for its target library root
    // instead of using a host installation path.
    let archive =
        PathBuf::from(tool_output(gcc, &["-print-file-name=libmingw32.a".as_ref()], deadline, canceled)?.trim())
            .canonicalize()?;
    if let Some(path) = installed_runtime_dll(gcc, &archive, name) {
        return Ok(path);
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        format!(
            "Windows bundle requires {name}, but {} could not locate it",
            gcc.display()
        ),
    )
    .into())
}

/// Cross toolchains place pthread's DLL in the `bin` beside the target's `lib`,
/// while its import library and the GCC runtime DLLs live in `lib`. A toolchain
/// for Windows itself places every runtime DLL beside its compiler.
fn installed_runtime_dll(gcc: &Path, target_archive: &Path, name: &str) -> Option<PathBuf> {
    let lib = target_archive.parent()?;
    [lib.join(name), lib.join("../bin").join(name), gcc.with_file_name(name)]
        .into_iter()
        .find(|path| path.is_file())
}

#[cfg(test)]
#[path = "../../tests/bundle/windows/mod.rs"]
mod tests;
