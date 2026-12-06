//! Finds the shared objects the ELF files of a bundle copy load from the
//! pinned native prefix. Each carries a run path relative to where it sits, so
//! the copies need no editing.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use super::NativeLib;

pub(super) fn read_needed(path: &Path) -> Result<Vec<String>, String> {
    let bytes = fs::read(path).map_err(|error| format!("read {}: {error}", path.display()))?;
    let elf = goblin::elf::Elf::parse(&bytes).map_err(|error| format!("parse {}: {error}", path.display()))?;
    Ok(elf.libraries.iter().map(|lib| (*lib).to_owned()).collect())
}

/// Every shared object `tools` load, directly or through each other, that one
/// of `search` holds; the rest belong to the operating system.
pub(super) fn plan_elf(tools: &[PathBuf], search: &[PathBuf]) -> Result<Vec<NativeLib>, String> {
    let mut libs: Vec<NativeLib> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut pending: Vec<PathBuf> = tools.to_vec();
    while let Some(file) = pending.pop() {
        for name in read_needed(&file)? {
            if !seen.insert(name.clone()) {
                continue;
            }
            let Some(source) = search.iter().map(|dir| dir.join(&name)).find(|path| path.is_file()) else {
                continue;
            };
            pending.push(source.clone());
            libs.push(NativeLib { source, name });
        }
    }
    libs.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(libs)
}
