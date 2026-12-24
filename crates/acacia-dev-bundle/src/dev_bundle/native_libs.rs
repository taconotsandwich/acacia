//! Copies the shared libraries the engine's executables load into a real-file
//! copy of a bundle, with the licenses and sources that must travel with them.
//!
//! A staged bundle links its tools into the cargo output, where they find the
//! pinned libraries through the development environment. A bundle copy, which a
//! package, an install or a slot makes, holds real files and runs on its own:
//! the libraries sit in [`Bundle::native_libs_dir`] and every tool, and the
//! engine library built for tests ([`Bundle::test_runtime_library`]), finds
//! them by a run path inside the bundle. On macOS the copy's install names and run
//! paths are rewritten and signed again; on Linux these files already carry a
//! relative run path, so the libraries are only copied.

#[path = "native_libs/check.rs"]
mod check;
#[path = "native_libs/error.rs"]
mod error;
#[path = "native_libs/macho.rs"]
mod macho;

use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};

use acacia_dev_support::require_tool_in_path;
use acacia_native_libs::{NativeLibrary, needed_libraries, pinned_library_dirs, stage_libraries};
use acacia_paths::install::{Bundle, Tool};

use check::native_lib_problems;
pub use error::NativeLibsError;
use macho::{MachoEdit, plan_macho};

enum Format {
    Elf,
    Macho,
    Other,
}

fn format_of(path: &Path) -> Result<Format, NativeLibsError> {
    let mut head = [0u8; 16];
    let mut file = fs::File::open(path).map_err(|source| NativeLibsError::IO {
        action: "open",
        path: path.to_path_buf(),
        source,
    })?;
    if file.read_exact(&mut head).is_err() {
        return Ok(Format::Other);
    }
    Ok(match goblin::peek_bytes(&head) {
        Ok(goblin::Hint::Elf(_)) => Format::Elf,
        Ok(goblin::Hint::Mach(_) | goblin::Hint::MachFat(_)) => Format::Macho,
        _ => Format::Other,
    })
}

/// Copies what the tools of `bundle`, and the engine library built for tests,
/// load from the pinned native prefix into it. `bundle` must be a copy: its
/// tools are real files, never links into the build output. Afterwards nothing
/// the bundle loads may come from outside it but the operating system's
/// libraries. A bundle whose files load nothing from the prefix is left as it
/// is.
pub(crate) fn finish_native_libs(root: &Path, bundle: &Bundle) -> Result<(), NativeLibsError> {
    let search = pinned_library_dirs(env::var_os("LD_LIBRARY_PATH").as_deref());
    finish_native_libs_with(bundle, &search, |edit| rewrite_macho(root, edit))?;
    let problems = native_lib_problems(bundle)?;
    if problems.is_empty() {
        Ok(())
    } else {
        Err(NativeLibsError::BuildMachineDependencies { problems })
    }
}

fn finish_native_libs_with(
    bundle: &Bundle,
    search: &[PathBuf],
    mut rewrite: impl FnMut(&MachoEdit) -> Result<(), NativeLibsError>,
) -> Result<(), NativeLibsError> {
    let mut macho_tools = Vec::new();
    let mut elf_tools = Vec::new();
    let loaders = Tool::ALL
        .into_iter()
        .map(|tool| (bundle.tool(tool), bundle.native_rpath(tool)))
        .chain([(bundle.test_runtime_library(), bundle.test_runtime_rpath().to_owned())]);
    for (path, rpath) in loaders {
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if metadata.file_type().is_symlink() {
            return Err(NativeLibsError::ToolIsSymlink { path });
        }
        match format_of(&path)? {
            Format::Macho => macho_tools.push((path, rpath)),
            Format::Elf => elf_tools.push(path),
            Format::Other => {}
        }
    }
    let libs_dir = bundle.native_libs_dir();
    let mut libs = Vec::new();
    let mut edits = Vec::new();
    if !macho_tools.is_empty() {
        let plan = plan_macho(&macho_tools, &libs_dir)?;
        libs.extend(plan.libs);
        edits = plan.edits;
    }
    if !elf_tools.is_empty() {
        libs.extend(needed_libraries(&elf_tools, search)?);
    }
    if libs.is_empty() {
        return Ok(());
    }
    let licenses = native_licenses(&libs)?;
    stage_libraries(&libs, &libs_dir)?;
    let dest = bundle.resources_dir().join("licenses/native");
    acacia_fs::copy_dir_recursive(&licenses, &dest).map_err(|source| NativeLibsError::CopyPath {
        source_path: licenses,
        destination: dest,
        source,
    })?;
    edits.iter().try_for_each(&mut rewrite)
}

/// The one licenses folder the libraries came with. A library shipped without
/// its license files, or from several prefixes, is not bundled.
fn native_licenses(libs: &[NativeLibrary]) -> Result<PathBuf, NativeLibsError> {
    let mut licenses: Vec<PathBuf> = Vec::new();
    for lib in libs {
        let folder = lib
            .source
            .parent()
            .and_then(Path::parent)
            .map(|prefix| prefix.join("share/licenses"))
            .filter(|folder| folder.is_dir())
            .ok_or_else(|| NativeLibsError::MissingLicensesDir {
                library: lib.source.clone(),
            })?;
        if !licenses.contains(&folder) {
            licenses.push(folder);
        }
    }
    match licenses.as_slice() {
        [only] => Ok(only.clone()),
        many => Err(NativeLibsError::MultiplePrefixes { count: many.len() }),
    }
}

/// Applies one edit to a dylib or tool of the copy and signs it ad hoc, so the
/// file is valid until the bundle is signed with its own identity.
fn rewrite_macho(root: &Path, edit: &MachoEdit) -> Result<(), NativeLibsError> {
    require_tool_in_path("install_name_tool")?;
    require_tool_in_path("codesign")?;
    run_native_tool(root, "install_name_tool", &edit.tool_args())?;
    run_native_tool(
        root,
        "codesign",
        &[
            "--force".to_owned(),
            "--sign".to_owned(),
            "-".to_owned(),
            "--timestamp=none".to_owned(),
            "--preserve-metadata=entitlements".to_owned(),
            edit.file.display().to_string(),
        ],
    )
}

fn run_native_tool(root: &Path, program: &str, args: &[String]) -> Result<(), NativeLibsError> {
    let status = Command::new(program)
        .current_dir(root)
        .args(args)
        .status()
        .map_err(|source| NativeLibsError::Spawn {
            program: program.to_owned(),
            source,
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(NativeLibsError::NonZeroExit {
            program: program.to_owned(),
            args: args.to_vec(),
            status,
        })
    }
}

#[cfg(test)]
#[path = "../tests/dev_bundle/native_libs/mod.rs"]
mod tests;
