//! Plans how the Mach-O files of a bundle copy find the dylibs they load.
//!
//! The vendored dylibs keep install names under the local tool folder. In the
//! bundle every one of them is named `@rpath/<file name>`, and each loader
//! carries only run-path entries inside the bundle, so nothing absolute
//! remains.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use acacia_native_libs::NativeLibrary;

use super::NativeLibsError;

/// What the loader reads from one Mach-O file.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct MachoInfo {
    pub(super) id: Option<String>,
    pub(super) deps: Vec<String>,
    pub(super) rpaths: Vec<String>,
}

pub(super) fn read_macho(path: &Path) -> Result<MachoInfo, NativeLibsError> {
    let bytes = fs::read(path).map_err(|source| NativeLibsError::IO {
        action: "read",
        path: path.to_path_buf(),
        source,
    })?;
    match goblin::mach::Mach::parse(&bytes) {
        Ok(goblin::mach::Mach::Binary(macho)) => Ok(MachoInfo {
            id: macho.name.map(str::to_owned),
            // The first entry names the image itself.
            deps: macho.libs.iter().skip(1).map(|lib| (*lib).to_owned()).collect(),
            rpaths: macho.rpaths.iter().map(|rpath| (*rpath).to_owned()).collect(),
        }),
        Ok(goblin::mach::Mach::Fat(_)) => Err(NativeLibsError::UniversalBinary {
            path: path.to_path_buf(),
        }),
        Err(source) => Err(NativeLibsError::ParseBinary {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// The `install_name_tool` changes one file needs.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct MachoEdit {
    pub(super) file: PathBuf,
    id: Option<String>,
    changes: Vec<(String, String)>,
    delete_rpaths: Vec<String>,
    add_rpaths: Vec<String>,
}

impl MachoEdit {
    fn is_empty(&self) -> bool {
        self.id.is_none() && self.changes.is_empty() && self.delete_rpaths.is_empty() && self.add_rpaths.is_empty()
    }

    /// The arguments of one `install_name_tool` call, ending with the file.
    pub(super) fn tool_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        if let Some(id) = &self.id {
            args.extend(["-id".to_owned(), id.clone()]);
        }
        for (old, new) in &self.changes {
            args.extend(["-change".to_owned(), old.clone(), new.clone()]);
        }
        for rpath in &self.delete_rpaths {
            args.extend(["-delete_rpath".to_owned(), rpath.clone()]);
        }
        for rpath in &self.add_rpaths {
            args.extend(["-add_rpath".to_owned(), rpath.clone()]);
        }
        args.push(self.file.display().to_string());
        args
    }
}

#[derive(Debug, Default)]
pub(super) struct MachoPlan {
    pub(super) libs: Vec<NativeLibrary>,
    pub(super) edits: Vec<MachoEdit>,
}

enum Dependency {
    System,
    Bundled(PathBuf),
}

fn classify(loader: &Path, dep: &str) -> Result<Dependency, NativeLibsError> {
    if dep.starts_with("/usr/lib/") || dep.starts_with("/System/") {
        return Ok(Dependency::System);
    }
    if !dep.starts_with('/') {
        return Err(NativeLibsError::UnfixedMachoDependency {
            loader: loader.to_path_buf(),
            dependency: dep.to_owned(),
        });
    }
    let path = PathBuf::from(dep);
    if !path.is_file() {
        return Err(NativeLibsError::MissingMachoDependency {
            loader: loader.to_path_buf(),
            dependency: dep.to_owned(),
        });
    }
    Ok(Dependency::Bundled(path))
}

/// Plans the dylibs `tools` need and the edits that point every loader at
/// them. Each tool is a file of the bundle copy with the run-path entry that
/// reaches `libs_dir` from where it sits.
pub(super) fn plan_macho(tools: &[(PathBuf, String)], libs_dir: &Path) -> Result<MachoPlan, NativeLibsError> {
    let mut libs: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut plan = MachoPlan::default();
    let mut pending: Vec<(PathBuf, PathBuf, String, bool)> = tools
        .iter()
        .map(|(file, rpath)| (file.clone(), file.clone(), rpath.clone(), false))
        .collect();
    while let Some((read, target, rpath, is_lib)) = pending.pop() {
        let info = read_macho(&read)?;
        let mut changes = Vec::new();
        for dep in &info.deps {
            let Dependency::Bundled(source) = classify(&read, dep)? else {
                continue;
            };
            let name = source
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| NativeLibsError::DependencyMissingFileName {
                    dependency: dep.clone(),
                })?
                .to_owned();
            match libs.get(&name) {
                Some(known) if *known != source => {
                    return Err(NativeLibsError::DuplicateDylibName {
                        name,
                        first: known.clone(),
                        second: source,
                    });
                }
                Some(_) => {}
                None => {
                    libs.insert(name.clone(), source.clone());
                    pending.push((source, libs_dir.join(&name), "@loader_path".to_owned(), true));
                }
            }
            changes.push((dep.clone(), format!("@rpath/{name}")));
        }
        let wanted: Vec<String> = if changes.is_empty() { Vec::new() } else { vec![rpath] };
        let id = is_lib
            .then(|| {
                let name = target.file_name().and_then(|name| name.to_str()).unwrap_or_default();
                format!("@rpath/{name}")
            })
            .filter(|id| info.id.as_ref() != Some(id));
        let edit = MachoEdit {
            file: target,
            id,
            changes,
            delete_rpaths: info
                .rpaths
                .iter()
                .filter(|rpath| !wanted.contains(rpath))
                .cloned()
                .collect(),
            add_rpaths: wanted
                .iter()
                .filter(|rpath| !info.rpaths.contains(rpath))
                .cloned()
                .collect(),
        };
        if !edit.is_empty() {
            plan.edits.push(edit);
        }
    }
    plan.libs = libs
        .into_iter()
        .map(|(name, source)| NativeLibrary { source, name })
        .collect();
    Ok(plan)
}
