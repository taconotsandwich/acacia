//! Publishing morph binding descriptors where the managed build can read them.
//!
//! A morph binding descriptor is emitted by the model importer and lives, like
//! every other import output, as a content-addressed object under the project
//! import store. The Roslyn source generator that turns one into a typed class
//! cannot read that store: it sees only the files MSBuild hands it as
//! `AdditionalFiles`. So after every committed import the descriptors are
//! republished, verbatim, into a stable directory the project file can glob.
//!
//! # Why here and not somewhere simpler
//!
//! Two obvious directories are wrong. Under `assets/` the asset watcher would
//! see each descriptor as a new source file and import it straight back, and
//! under `.acacia/cache/` a `dotnet clean` would delete the generator's own
//! input and leave the managed build broken until the next import. The
//! `.acacia/bindings` root exists for exactly this: machine-local, never
//! tracked, and nothing else's to wipe.
//!
//! # Reconciliation, not accumulation
//!
//! The published tree is derived state, so it is rebuilt from the committed
//! manifest every time rather than patched from whatever the last batch
//! happened to change. A project whose `.acacia/` was deleted heals on its next
//! import, and a model that stopped having morphs -- or was deleted outright --
//! loses its descriptor even though no import ever reported a change for it.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use acacia_asset::{AssetRegistryError, ImportManifest, ImportTarget, ProjectImportStore};
use acacia_core::AssetId;

/// Catalog type name the model importer stamps on a morph binding descriptor.
///
/// Spelled out rather than imported from `acacia-model-import`: that crate is an
/// optional dependency, and a build without it still has to republish the
/// descriptors an earlier import left in the store.
const MORPH_BINDING_TYPE_NAME: &str = "acacia.animation3d.morphbinding";

/// Subdirectory of the bindings root holding morph descriptors. Each generator
/// gets its own so one glob per generator stays unambiguous.
const MORPH_BINDINGS_DIR: &str = "morphs";

/// Extension a published descriptor carries, matching the store object it is a
/// copy of.
const DESCRIPTOR_EXTENSION: &str = "acaciadata";

/// Where morph binding descriptors are published:
/// `<project_root>/.acacia/bindings/morphs`.
pub(crate) fn morph_bindings_dir(project_root: &Path) -> PathBuf {
    acacia_paths::project_bindings_dir(project_root).join(MORPH_BINDINGS_DIR)
}

/// Make the published morph binding tree match `manifest`.
///
/// `manifest` is the committed manifest of one target; descriptor bytes are
/// copied out of `store` unchanged, so what the generator parses is byte for
/// byte what the importer wrote.
pub(crate) fn publish_morph_bindings(
    project_root: &Path,
    target: &ImportTarget,
    manifest: &ImportManifest,
    store: &ProjectImportStore,
) -> Result<(), AssetRegistryError> {
    let mut expected: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for asset_id in morph_binding_outputs(manifest) {
        // A record whose object is missing is a store the import pass is
        // already going to complain about; publish what is readable rather than
        // failing the whole tree over it.
        if let Some(bytes) = store.read_output(target, asset_id)? {
            expected.insert(descriptor_file_name(asset_id), bytes);
        }
    }
    reconcile_directory(&morph_bindings_dir(project_root), &expected)?;
    Ok(())
}

/// Every asset id in `manifest` whose output is a morph binding descriptor.
fn morph_binding_outputs(manifest: &ImportManifest) -> impl Iterator<Item = AssetId> + '_ {
    manifest
        .all_records()
        .flat_map(|record| record.outputs.iter())
        .filter(|output| output.type_name == MORPH_BINDING_TYPE_NAME)
        .map(|output| output.asset_id)
}

/// The published name of one descriptor: its asset id, which is already unique
/// across the project and stable across re-imports of the same node.
fn descriptor_file_name(asset_id: AssetId) -> String {
    format!("{asset_id}.{DESCRIPTOR_EXTENSION}")
}

/// Make `dir` hold exactly the entries of `expected`, keyed by file name.
///
/// Only differing bytes are written. MSBuild decides whether to rerun the
/// generator from file timestamps, so rewriting an identical descriptor would
/// cost a full managed rebuild on every import of anything.
fn reconcile_directory(dir: &Path, expected: &BTreeMap<String, Vec<u8>>) -> io::Result<()> {
    if expected.is_empty() && !dir.exists() {
        return Ok(());
    }
    fs::create_dir_all(dir)?;

    for (file_name, bytes) in expected {
        let path = dir.join(file_name);
        if fs::read(&path).is_ok_and(|published| published == *bytes) {
            continue;
        }
        fs::write(&path, bytes)?;
    }

    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let stale = match entry.file_name().to_str() {
            Some(file_name) => !expected.contains_key(file_name),
            // Nothing published here is named anything but a hyphenated uuid,
            // so a name that is not even UTF-8 is certainly not ours to keep.
            None => true,
        };
        if !stale {
            continue;
        }
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(entry.path())?;
        } else {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/morph_bindings/mod.rs"]
mod tests;
