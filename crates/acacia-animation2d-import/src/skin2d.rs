//! Typed `.acaciadata` importer for `acacia.animation2d.skin2d`.

use std::sync::Arc;

use acacia_animation2d::skeleton::{
    MAX_BONES_2D, MAX_CONSTRAINTS_2D, MAX_SLOTS_2D, SKELETON2D_FORMAT_VERSION, Skin2D, StoredSkin2D,
};
use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};
use acacia_core::{Asset, AssetId};
use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed::write_single_output;
use acacia_import_core::typed_data::{FieldReference, TypedDataImporter, field_error, resolved_reference};
use serde::Deserialize;

use crate::skin_document::{
    SkinEntryDocument, build_stored_skin_entries, collect_skin_entry_references, resolve_document_name,
};

const SKIN2D_TYPE_NAME: &str = Skin2D::TYPE_NAME;
const SKIN2D_SCHEMA: &str = "acacia.skin_2d";

pub(crate) fn skin2d() -> Arc<dyn TypedDataImporter> {
    Arc::new(Skin2DImporter)
}

struct Skin2DImporter;

impl TypedDataImporter for Skin2DImporter {
    fn type_name(&self) -> &'static str {
        SKIN2D_TYPE_NAME
    }

    fn references(&self, source: AcaciaDataSource<'_>) -> Result<Vec<FieldReference>, AssetRegistryError> {
        let doc: Skin2DDocument = source.deserialize()?;
        let mut refs = Vec::new();
        if let Some(skeleton) = doc.skeleton {
            refs.push(FieldReference::new("skeleton", skeleton));
        }
        collect_skin_entry_references(&doc.entries, "entries", &mut refs);
        Ok(refs)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        import_skin2d(request, source)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Skin2DDocument {
    #[serde(rename = "type")]
    type_name: String,
    schema: String,
    #[serde(default)]
    version: u32,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    skeleton: Option<String>,
    #[serde(default)]
    bones: Vec<u16>,
    #[serde(default)]
    ik_constraints: Vec<u16>,
    #[serde(default)]
    transform_constraints: Vec<u16>,
    #[serde(default)]
    path_constraints: Vec<u16>,
    #[serde(default)]
    physics_constraints: Vec<u16>,
    #[serde(default)]
    entries: Vec<SkinEntryDocument>,
}

fn import_skin2d(ctx: &ImportExecuteRequest, source: AcaciaDataSource<'_>) -> Result<ImportResult, AssetRegistryError> {
    let file: Skin2DDocument = source.deserialize()?;
    if file.type_name != SKIN2D_TYPE_NAME {
        return Err(field_error("type", "must be Skin2D"));
    }
    if file.schema != SKIN2D_SCHEMA {
        return Err(field_error("schema", format!("must be {SKIN2D_SCHEMA}")));
    }
    if file.version != SKELETON2D_FORMAT_VERSION {
        return Err(field_error("version", format!("must be {SKELETON2D_FORMAT_VERSION}")));
    }

    let name = resolve_document_name(file.name, ctx.source_path(), "skin")?;
    let skeleton = match file.skeleton {
        Some(reference) => resolved_reference(ctx, "skeleton", &reference)?,
        None => AssetId::NIL,
    };

    check_bounded(&file.bones, MAX_BONES_2D as u16, "bones")?;
    check_bounded(&file.ik_constraints, MAX_CONSTRAINTS_2D as u16, "ik_constraints")?;
    check_bounded(
        &file.transform_constraints,
        MAX_CONSTRAINTS_2D as u16,
        "transform_constraints",
    )?;
    check_bounded(&file.path_constraints, MAX_CONSTRAINTS_2D as u16, "path_constraints")?;
    check_bounded(
        &file.physics_constraints,
        MAX_CONSTRAINTS_2D as u16,
        "physics_constraints",
    )?;

    let entries = build_stored_skin_entries(ctx, file.entries, "entries", MAX_BONES_2D as u16, MAX_SLOTS_2D as u16)?;

    let stored = StoredSkin2D {
        version: SKELETON2D_FORMAT_VERSION,
        name,
        skeleton,
        bones: file.bones,
        ik_constraints: file.ik_constraints,
        transform_constraints: file.transform_constraints,
        path_constraints: file.path_constraints,
        physics_constraints: file.physics_constraints,
        entries,
    };

    acacia_animation2d::engine::skin_from_stored(&stored, None)
        .map_err(|err| AssetRegistryError::Import(format!("invalid Skin2D: {err}")))?;
    let bytes = acacia_binary::typed_payload::encode(SKIN2D_TYPE_NAME, &stored)
        .map_err(|err| AssetRegistryError::Import(format!("failed to encode Skin2D: {err}")))?;
    let dependencies = ctx
        .asset_dependencies()
        .iter()
        .map(acacia_asset::ImportAssetDependency::asset_id)
        .collect();
    write_single_output(ctx, SKIN2D_TYPE_NAME, &bytes, dependencies)
}

fn check_bounded(indices: &[u16], max_exclusive: u16, field: &str) -> Result<(), AssetRegistryError> {
    for (idx, &value) in indices.iter().enumerate() {
        if value >= max_exclusive {
            return Err(field_error(
                format!("{field}[{idx}]"),
                format!("index {value} exceeds maximum {max_exclusive}"),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/skin2d/mod.rs"]
mod tests;
