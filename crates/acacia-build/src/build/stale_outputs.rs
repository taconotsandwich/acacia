//! Imported outputs a player build decodes, imported again from source when
//! their bytes do not decode.
//!
//! An import cache key does not change when the shape of compiled data does,
//! so a current import can hold bytes an older engine wrote. Before anything
//! is packed, the build decodes each compiled UI document, particle effect
//! and model skin and asks the import service to clear the cache entry behind
//! one that does not decode and import its source again
//! (`ProjectImportService::retry_failed_load`), once per object. Packing then
//! reads the fresh outputs. One that still does not decode fails the build
//! with both errors.

use std::path::Path;

use acacia_asset::{AssetRegistry, FailedLoad, ImportRecord, ImportTarget, ManifestOutput, ProjectImportStore};
use acacia_core::AssetId;
use acacia_import::{FailedLoadRetry, ProjectImportService};

use crate::error::{AssetBuildError, StaleOutputDecodeError};

use super::content_group_assets::is_ui_document_path;
use super::import_lifetime::import_store_error;
use super::shader_validation::is_particle_effect_type_name;
use super::{BuildContext, BuildError};

const NODE_ASSET_TYPE_NAME: &str = "acacia.node.nodeasset";
/// Type name of the skin a model import writes beside its mesh. acacia-build
/// links acacia-animation3d only with that package, so this is a literal,
/// pinned to `Skin3D` by a test.
pub(super) const SKIN_TYPE_NAME: &str = "acacia.animation3d.skin";

/// Whether `path` and `type_name` identify an imported UI document output.
fn is_ui_document_output(path: &str, type_name: &str) -> bool {
    type_name == NODE_ASSET_TYPE_NAME && is_ui_document_path(path)
}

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
    } in undecodable_outputs(&ctx.project_dir, &target, &ctx.project_ignore)?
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
        if let Some(Err(source)) = decode(&path, &type_name, &bytes) {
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

/// An imported output a player build decodes.
struct Decoded<'a> {
    path: String,
    type_name: &'a str,
    asset_id: AssetId,
    output: &'a ManifestOutput,
}

/// Every output in the project's import for `target` that a player build
/// decodes and that does not decode.
fn undecodable_outputs(
    project_root: &Path,
    target: &ImportTarget,
    ignore: &acacia_project::ignore::ProjectIgnore,
) -> Result<Vec<Undecodable>, BuildError> {
    let store = ProjectImportStore::open(project_root).map_err(import_store_error)?;
    let Some(manifest) = store.manifest(target) else {
        return Ok(Vec::new());
    };
    let filtered_registry = ignore.filter_registry(store.registry());
    let registry = &filtered_registry;
    let sources = registry.all_entries().iter().filter_map(|entry| {
        let type_name = entry.type_name();
        if !is_ui_document_output(entry.path(), type_name) && !is_particle_effect_type_name(type_name) {
            return None;
        }
        manifest.output(entry.id()).map(|output| Decoded {
            path: entry.path().to_owned(),
            type_name,
            asset_id: entry.id(),
            output,
        })
    });
    let skins = manifest.all_records().flat_map(move |record| {
        record
            .outputs
            .iter()
            .filter(move |output| output.type_name == SKIN_TYPE_NAME && registry.lookup(output.asset_id).is_some())
            .map(move |output| Decoded {
                path: subasset_path(registry, record, output),
                type_name: SKIN_TYPE_NAME,
                asset_id: output.asset_id,
                output,
            })
    });
    let mut undecodable = Vec::new();
    for Decoded {
        path,
        type_name,
        asset_id,
        output,
    } in sources.chain(skins)
    {
        let Some(bytes) = store.read_output(target, asset_id).map_err(import_store_error)? else {
            continue;
        };
        if let Some(Err(error)) = decode(&path, type_name, &bytes) {
            undecodable.push(Undecodable {
                path,
                type_name: type_name.to_owned(),
                failed: FailedLoad {
                    asset_id,
                    object_sha256: output.object_sha256.clone(),
                    message: error.to_string(),
                },
            });
        }
    }
    Ok(undecodable)
}

/// The path of `output` of `record`: its source's path, and the subasset as
/// the fragment, as asset keys name a subasset.
fn subasset_path(registry: &AssetRegistry, record: &ImportRecord, output: &ManifestOutput) -> String {
    let primary = record.action.primary();
    let source = registry
        .lookup(primary.asset_id())
        .map_or_else(|| primary.source_key().as_str(), |entry| entry.path());
    match &output.subasset {
        Some(subasset) => format!("{source}#{subasset}"),
        None => source.to_owned(),
    }
}

/// Whether `bytes` of an output of `type_name` decode, or `None` when this
/// build does not decode that type.
fn decode(path: &str, type_name: &str, bytes: &[u8]) -> Option<Result<(), StaleOutputDecodeError>> {
    if is_ui_document_output(path, type_name) {
        decode_ui_document(bytes)
    } else if is_particle_effect_type_name(type_name) {
        decode_particle_effect(bytes)
    } else if type_name == SKIN_TYPE_NAME {
        decode_skin(bytes)
    } else {
        None
    }
}

#[cfg(feature = "acacia-ui")]
fn decode_ui_document(bytes: &[u8]) -> Option<Result<(), StaleOutputDecodeError>> {
    Some(
        acacia_ui_core::UINodeDocument::from_node_bytes(bytes)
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

#[cfg(feature = "acacia-animation3d")]
fn decode_skin(bytes: &[u8]) -> Option<Result<(), StaleOutputDecodeError>> {
    Some(
        acacia_animation3d::asset_codec::decode::<acacia_animation3d::Skin3D>(bytes)
            .map(drop)
            .map_err(StaleOutputDecodeError::from),
    )
}

/// Without the acacia-animation3d package a model imports no skin.
#[cfg(not(feature = "acacia-animation3d"))]
fn decode_skin(_bytes: &[u8]) -> Option<Result<(), StaleOutputDecodeError>> {
    None
}
