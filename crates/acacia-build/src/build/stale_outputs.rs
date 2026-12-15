//! Imported outputs a player build decodes, imported again from source when
//! their bytes do not decode.
//!
//! An import cache key does not change when the shape of compiled data does,
//! so a current import can hold bytes an older engine wrote. Before anything
//! is packed, the build decodes each compiled UI document and particle effect
//! and asks the import service to clear the cache entry behind one that does
//! not decode and import its source again
//! (`ProjectImportService::retry_failed_load`), once per object. Packing then
//! reads the fresh outputs. One that still does not decode fails the build
//! with both errors.

use std::path::Path;

use acacia_asset::{FailedLoad, ImportTarget, ProjectImportStore};
use acacia_import::{FailedLoadRetry, ProjectImportService};

use crate::error::{AssetBuildError, StaleOutputDecodeError};

use super::import_lifetime::import_store_error;
use super::shader_validation::is_particle_effect_type_name;
use super::{BuildContext, BuildError};

const COMPILED_UI_DOCUMENT: &str = "acacia.uicore.compileduidocument";

/// An imported output whose bytes do not decode.
struct Undecodable {
    path: String,
    type_name: String,
    failed: FailedLoad,
}

pub(super) fn step_reimport_undecodable_outputs(
    ctx: &BuildContext,
    import_service: &ProjectImportService,
) -> Result<(), BuildError> {
    let target = ctx.import_target()?;
    for Undecodable {
        path,
        type_name,
        failed,
    } in undecodable_outputs(&ctx.project_dir, &target)?
    {
        let FailedLoadRetry::Reimported { .. } = import_service.retry_failed_load(&failed)? else {
            continue;
        };
        eprintln!(
            "  imported '{path}' again from source: its imported output did not decode: {}",
            failed.message
        );
        let store = ProjectImportStore::open(&ctx.project_dir).map_err(import_store_error)?;
        let Some(bytes) = store
            .read_output(&target, failed.asset_id)
            .map_err(import_store_error)?
        else {
            continue;
        };
        if let Some(Err(source)) = decode(&type_name, &bytes) {
            return Err(AssetBuildError::UndecodableOutputAfterReimport {
                path,
                source,
                first_attempt: failed.message,
            }
            .into());
        }
    }
    Ok(())
}

/// Every output in the project's import for `target` that a player build
/// decodes and that does not decode.
fn undecodable_outputs(project_root: &Path, target: &ImportTarget) -> Result<Vec<Undecodable>, BuildError> {
    let store = ProjectImportStore::open(project_root).map_err(import_store_error)?;
    let Some(manifest) = store.manifest(target) else {
        return Ok(Vec::new());
    };
    let mut undecodable = Vec::new();
    for entry in store.registry().all_entries() {
        let type_name = entry.type_name();
        if type_name != COMPILED_UI_DOCUMENT && !is_particle_effect_type_name(type_name) {
            continue;
        }
        let Some(output) = manifest.output(entry.id()) else {
            continue;
        };
        let Some(bytes) = store.read_output(target, entry.id()).map_err(import_store_error)? else {
            continue;
        };
        if let Some(Err(error)) = decode(type_name, &bytes) {
            undecodable.push(Undecodable {
                path: entry.path().to_owned(),
                type_name: type_name.to_owned(),
                failed: FailedLoad {
                    asset_id: entry.id(),
                    object_sha256: output.object_sha256.clone(),
                    message: error.to_string(),
                },
            });
        }
    }
    Ok(undecodable)
}

/// Whether `bytes` of an output of `type_name` decode, or `None` when this
/// build does not decode that type.
fn decode(type_name: &str, bytes: &[u8]) -> Option<Result<(), StaleOutputDecodeError>> {
    if type_name == COMPILED_UI_DOCUMENT {
        decode_ui_document(bytes)
    } else if is_particle_effect_type_name(type_name) {
        decode_particle_effect(bytes)
    } else {
        None
    }
}

#[cfg(feature = "acacia-ui")]
fn decode_ui_document(bytes: &[u8]) -> Option<Result<(), StaleOutputDecodeError>> {
    Some(
        acacia_ui_core::CompiledUiDocument::from_bytes(bytes)
            .map(drop)
            .map_err(StaleOutputDecodeError::from),
    )
}

/// Without the acacia-ui package a build fails on a compiled UI document
/// before it decodes one.
#[cfg(not(feature = "acacia-ui"))]
fn decode_ui_document(_bytes: &[u8]) -> Option<Result<(), StaleOutputDecodeError>> {
    None
}

#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
fn decode_particle_effect(bytes: &[u8]) -> Option<Result<(), StaleOutputDecodeError>> {
    Some(
        acacia_binary::binary_value::decode(bytes)
            .map_err(StaleOutputDecodeError::from)
            .and_then(|value| {
                acacia_vfx::decode_effect(value)
                    .map(drop)
                    .map_err(StaleOutputDecodeError::from)
            }),
    )
}

/// Without a particle package a build fails on a particle effect before it
/// decodes one.
#[cfg(not(any(feature = "acacia-particles2d", feature = "acacia-particles3d")))]
fn decode_particle_effect(_bytes: &[u8]) -> Option<Result<(), StaleOutputDecodeError>> {
    None
}
