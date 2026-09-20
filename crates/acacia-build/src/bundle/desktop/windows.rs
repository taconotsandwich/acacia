use std::collections::{HashSet, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::build::runtime_toolchain::resolve_mingw_tool;

pub(super) fn stage_mingw_runtime(bundle: &Path) -> io::Result<()> {
    let mut pending = VecDeque::new();
    collect_binaries(bundle, &mut pending)?;
    if pending.is_empty() {
        return Ok(());
    }
    let objdump = resolve_mingw_tool("x86_64-w64-mingw32-objdump").map_err(io::Error::other)?;
    let mut compiler = None;
    let mut staged = HashSet::new();
    while let Some(binary) = pending.pop_front() {
        for name in imported_runtime_dlls(&objdump, &binary)? {
            if !staged.insert(name.to_ascii_lowercase()) {
                continue;
            }
            let destination = bundle.join(&name);
            if !destination.is_file() {
                let gcc = match &compiler {
                    Some(gcc) => gcc,
                    None => compiler.insert(
                        resolve_mingw_tool("x86_64-w64-mingw32-gcc").map_err(io::Error::other)?,
                    ),
                };
                let source = runtime_dll_path(gcc, &name)?;
                std::fs::copy(source, &destination)?;
            }
            pending.push_back(destination);
        }
    }
    Ok(())
}

fn collect_binaries(directory: &Path, binaries: &mut VecDeque<PathBuf>) -> io::Result<()> {
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect_binaries(&path, binaries)?;
        } else if path.extension().is_some_and(|extension| {
            extension.eq_ignore_ascii_case("exe") || extension.eq_ignore_ascii_case("dll")
        }) {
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

fn tool_output(tool: &Path, arguments: &[&std::ffi::OsStr]) -> io::Result<String> {
    let output = Command::new(tool)
        .args(arguments)
        .env("LC_ALL", "C")
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "{} failed while resolving Windows runtime dependencies: {}",
            tool.display(),
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    String::from_utf8(output.stdout).map_err(io::Error::other)
}

fn imported_runtime_dlls(objdump: &Path, binary: &Path) -> io::Result<Vec<String>> {
    let output = tool_output(objdump, &["-p".as_ref(), binary.as_os_str()])?;
    let mut imports = Vec::new();
    for line in output.lines() {
        let Some(name) = line.trim().strip_prefix("DLL Name: ") else {
            continue;
        };
        let name = name.trim();
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".dll")
            && ["libstdc++-", "libgcc_s_", "libwinpthread-"]
                .iter()
                .any(|prefix| lower.starts_with(prefix))
        {
            if name.contains(['/', '\\']) || name.contains(':') {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid runtime DLL name",
                ));
            }
            imports.push(name.to_owned());
        }
    }
    Ok(imports)
}

fn runtime_dll_path(gcc: &Path, name: &str) -> io::Result<PathBuf> {
    let argument = format!("-print-file-name={name}");
    let direct = PathBuf::from(tool_output(gcc, &[argument.as_ref()])?.trim());
    if direct.is_absolute() && direct.is_file() {
        return Ok(direct);
    }
    // MinGW distributions place pthread's DLL in bin while its import library
    // and the GCC runtime DLLs live in lib. Ask the same compiler that links the
    // game for its target library root instead of using a host installation path.
    let archive =
        PathBuf::from(tool_output(gcc, &["-print-file-name=libmingw32.a".as_ref()])?.trim())
            .canonicalize()?;
    if let Some(lib) = archive.parent() {
        for path in [lib.join(name), lib.join("../bin").join(name)] {
            if path.is_file() {
                return Ok(path);
            }
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        format!(
            "Windows bundle requires {name}, but {} could not locate it",
            gcc.display()
        ),
    ))
}

#[cfg(test)]
#[path = "../../tests/bundle/windows/mod.rs"]
mod tests;
