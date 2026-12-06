//! Copies the shared libraries the engine's executables load into a real-file
//! copy of a bundle, with the licenses and sources that must travel with them.
//!
//! A staged bundle links its tools into `target/`, where they find the pinned
//! libraries through the development environment. A bundle copy, which a
//! package, an install or a slot makes, holds real files and runs on its own:
//! the libraries sit in [`Bundle::native_libs_dir`] and every tool finds them
//! by a run path inside the bundle. On macOS the copy's install names and run
//! paths are rewritten and signed again; on Linux the tools already carry a
//! relative run path, so the libraries are only copied.

#[path = "native_libs/check.rs"]
mod check;
#[path = "native_libs/elf.rs"]
mod elf;
#[path = "native_libs/macho.rs"]
mod macho;

use std::{
    env,
    ffi::OsStr,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use acacia_paths::install::{Bundle, Tool};

use super::{
    file_ops::copy_dir_contents,
    process::{require_tool_in_path, run_status},
};
use check::native_lib_problems;
use elf::plan_elf;
use macho::{MachoEdit, plan_macho};

/// A library to copy into the bundle under `name`.
#[derive(Debug, PartialEq, Eq)]
struct NativeLib {
    source: PathBuf,
    name: String,
}

enum Format {
    Elf,
    Macho,
    Other,
}

fn format_of(path: &Path) -> Result<Format, String> {
    let mut head = [0u8; 16];
    let mut file = fs::File::open(path).map_err(|error| format!("open {}: {error}", path.display()))?;
    if file.read_exact(&mut head).is_err() {
        return Ok(Format::Other);
    }
    Ok(match goblin::peek_bytes(&head) {
        Ok(goblin::Hint::Elf(_)) => Format::Elf,
        Ok(goblin::Hint::Mach(_) | goblin::Hint::MachFat(_)) => Format::Macho,
        _ => Format::Other,
    })
}

/// The folders of `LD_LIBRARY_PATH` that are a native prefix: their sibling
/// `share/licenses` holds what ships with the libraries. A system folder that
/// happens to be listed never qualifies, so the operating system's own
/// libraries stay out of a bundle.
fn native_search_dirs(library_path: Option<&OsStr>) -> Vec<PathBuf> {
    let Some(library_path) = library_path else {
        return Vec::new();
    };
    env::split_paths(library_path)
        .filter(|dir| {
            dir.is_absolute()
                && dir
                    .parent()
                    .is_some_and(|prefix| prefix.join("share/licenses").is_dir())
        })
        .collect()
}

/// Copies what the tools of `bundle` load from the pinned native prefix into
/// it. `bundle` must be a copy: its tools are real files, never links into the
/// build output. Afterwards nothing the bundle loads may come from outside it
/// but the operating system's libraries. A bundle whose tools load nothing
/// from the prefix is left as it is.
pub(crate) fn finish_native_libs(root: &Path, bundle: &Bundle) -> Result<(), String> {
    let search = native_search_dirs(env::var_os("LD_LIBRARY_PATH").as_deref());
    finish_native_libs_with(bundle, &search, |edit| rewrite_macho(root, edit))?;
    let problems = native_lib_problems(bundle)?;
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "the bundle still depends on its build machine:\n{}",
            problems.join("\n")
        ))
    }
}

fn finish_native_libs_with(
    bundle: &Bundle,
    search: &[PathBuf],
    mut rewrite: impl FnMut(&MachoEdit) -> Result<(), String>,
) -> Result<(), String> {
    let mut macho_tools = Vec::new();
    let mut elf_tools = Vec::new();
    for tool in Tool::ALL {
        let path = bundle.tool(tool);
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if metadata.file_type().is_symlink() {
            return Err(format!(
                "{} is a link; native libraries are bundled into real-file copies only",
                path.display()
            ));
        }
        match format_of(&path)? {
            Format::Macho => macho_tools.push((path, bundle.native_rpath(tool))),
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
        libs.extend(plan_elf(&elf_tools, search)?);
    }
    if libs.is_empty() {
        return Ok(());
    }
    let licenses = native_licenses(&libs)?;
    fs::create_dir_all(&libs_dir).map_err(|error| format!("create {}: {error}", libs_dir.display()))?;
    for lib in &libs {
        let dest = libs_dir.join(&lib.name);
        fs::copy(&lib.source, &dest)
            .map_err(|error| format!("copy {} to {}: {error}", lib.source.display(), dest.display()))?;
    }
    copy_dir_contents(&licenses, &bundle.resources_dir().join("licenses/native"))?;
    edits.iter().try_for_each(&mut rewrite)
}

/// The one licenses folder the libraries came with. A library shipped without
/// its license files, or from several prefixes, is not bundled.
fn native_licenses(libs: &[NativeLib]) -> Result<PathBuf, String> {
    let mut licenses: Vec<PathBuf> = Vec::new();
    for lib in libs {
        let folder = lib
            .source
            .parent()
            .and_then(Path::parent)
            .map(|prefix| prefix.join("share/licenses"))
            .filter(|folder| folder.is_dir())
            .ok_or_else(|| {
                format!(
                    "{} has no share/licenses beside its lib/ folder, so it cannot be bundled",
                    lib.source.display()
                )
            })?;
        if !licenses.contains(&folder) {
            licenses.push(folder);
        }
    }
    match licenses.as_slice() {
        [only] => Ok(only.clone()),
        many => Err(format!(
            "native libraries come from {} prefixes; a bundle takes one",
            many.len()
        )),
    }
}

/// Applies one edit to a dylib or tool of the copy and signs it ad hoc, so the
/// file is valid until the bundle is signed with its own identity.
fn rewrite_macho(root: &Path, edit: &MachoEdit) -> Result<(), String> {
    require_tool_in_path("install_name_tool")?;
    require_tool_in_path("codesign")?;
    run_status(root, "install_name_tool", &edit.tool_args())?;
    run_status(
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

#[cfg(test)]
#[path = "../tests/dev_bundle/native_libs/mod.rs"]
mod tests;
