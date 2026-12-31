//! The importers of `.acaciadata` types, by `type` header.

use std::collections::HashMap;
use std::fs;
use std::sync::Arc;

use acacia_asset::{AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult};
use acacia_core::AssetId;

use crate::source::AcaciaDataSource;

pub const ACACIADATA_IMPORTER_ALGORITHM: &str = "binary-value-typed-payload-canonical-output-material-binding-visibility-tiledata3d-source-lighting-streamable-clips";

pub const RESERVED_PACKAGE_TYPE_NAMES: &[(&str, &str)] = &[
    ("Graph", "acacia-graph"),
    ("acacia.animation2d.animationclip2d", "acacia-animation2d"),
    ("acacia.animation2d.skeleton2d", "acacia-animation2d"),
    ("acacia.animation2d.skin2d", "acacia-animation2d"),
    ("acacia.animation2d.spriteanimationclip", "acacia-animation2d"),
    ("acacia.animation3d.animationclip3d", "acacia-animation3d"),
    ("acacia.animation3d.montage", "acacia-animation3d"),
    ("acacia.animation3d.motiondatabase", "acacia-animation3d"),
    ("acacia.animation3d.retargetmap", "acacia-animation3d"),
    ("acacia.audio.audioevent", "acacia-audio"),
    ("acacia.audio.audiosnapshot", "acacia-audio"),
    ("acacia.audio.audiostategroup", "acacia-audio"),
    ("acacia.audio.audiosurfacematerial", "acacia-audio"),
    ("acacia.audio.audioconversionprofile", "acacia-audio"),
    ("acacia.audio.audiolanguagevariants", "acacia-audio"),
    ("acacia.audio.audioreflectsettings", "acacia-audio"),
    ("acacia.audio.midisampler", "acacia-audio"),
    ("acacia.light3d.reflectionprobedata", "acacia-rendering3d"),
    ("acacia.light3d.probevolumedata", "acacia-rendering3d"),
    ("acacia.light3d.lightmapdata", "acacia-rendering3d"),
    ("acacia.terrain.terraindata", "acacia-terrain3d"),
    ("acacia.tilemap.tiledata3d", "acacia-tilemap3d"),
];

/// Imports the `.acaciadata` sources whose `type` header names it. The
/// `.acaciadata` importer reads and parses each source once, reads its header
/// and hands the parsed source to the importer of its type; a type with none
/// bakes as generic typed data.
pub trait TypedDataImporter: Send + Sync {
    /// The `type` header of the sources it imports.
    fn type_name(&self) -> &'static str;

    /// What selects how this type's sources import, as part of their import
    /// action: when it changes, they import again.
    fn action(&self) -> String {
        format!("type:{}", self.type_name())
    }

    /// The asset references `source` names, each with the field that names
    /// it.
    fn references(&self, _source: AcaciaDataSource<'_>) -> Result<Vec<FieldReference>, AssetRegistryError> {
        Ok(Vec::new())
    }

    /// The analysis of `source`: its import action, with its
    /// [`Self::references`] resolved and recorded as dependencies.
    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        resolve_references(request, import_analysis(&self.action())?, self.references(source)?)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError>;
}

/// An analysis whose import action is `action`, under the `.acaciadata`
/// importer's algorithm.
pub fn import_analysis(action: &str) -> Result<ImportAnalysis, AssetRegistryError> {
    Ok(ImportAnalysis::new(format!(
        "{ACACIADATA_IMPORTER_ALGORITHM}|{action}"
    ))?)
}

/// The typed data importers, one per `type` header.
#[derive(Default)]
pub struct TypedDataImporters(HashMap<&'static str, Arc<dyn TypedDataImporter>>);

impl TypedDataImporters {
    pub fn reserved() -> Self {
        let mut importers = Self::default();
        for &(type_name, package) in RESERVED_PACKAGE_TYPE_NAMES {
            importers.insert(Arc::new(UnavailableTypedData { type_name, package }));
        }
        importers
    }

    /// Import the sources of `importer`'s type with it, in place of the
    /// importer of that type before.
    pub fn insert(&mut self, importer: Arc<dyn TypedDataImporter>) {
        self.0.insert(importer.type_name(), importer);
    }

    pub fn get(&self, type_name: &str) -> Option<&Arc<dyn TypedDataImporter>> {
        self.0.get(type_name)
    }

    /// The analysis of the source of `request`, by the importer of its `type`
    /// header; a type with none analyzes as generic typed data.
    pub fn analyze(&self, request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        let text = fs::read_to_string(request.source_path())?;
        let source = AcaciaDataSource::parse(request.source_path(), &text)?;
        let type_name = source.type_name()?;
        match self.get(&type_name) {
            Some(importer) => importer.analyze(request, source),
            None => import_analysis(&format!("type:{type_name}")),
        }
    }

    /// Import the source of `request` with the importer of its `type` header;
    /// a type with none bakes as generic typed data.
    pub fn execute(&self, request: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let text = fs::read_to_string(request.source_path())?;
        let source = AcaciaDataSource::parse(request.source_path(), &text)?;
        let type_name = source.type_name()?;
        match self.get(&type_name) {
            Some(importer) => importer.execute(request, source),
            None => crate::typed::bake_typed_acaciadata(request, type_name, source),
        }
    }
}

/// A type an engine package imports, where that package is not enabled or
/// not built: its sources fail to import rather than bake as generic data.
pub struct UnavailableTypedData {
    pub type_name: &'static str,
    pub package: &'static str,
}

impl TypedDataImporter for UnavailableTypedData {
    fn type_name(&self) -> &'static str {
        self.type_name
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        Err(AssetRegistryError::Import(format!(
            "{} requires engine package {} to import {}",
            request.source_path(),
            self.package,
            self.type_name
        )))
    }
}

/// An asset reference a typed source names, with the path of the field that
/// names it, such as `frames[2].sprite`.
pub struct FieldReference {
    pub field: String,
    pub reference: String,
}

impl FieldReference {
    pub fn new(field: impl Into<String>, reference: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            reference: reference.into(),
        }
    }
}

/// An import error about the source field at `field`.
pub fn field_error(field: impl Into<String>, message: impl Into<String>) -> AssetRegistryError {
    AssetRegistryError::ImportField {
        field: field.into(),
        message: message.into(),
    }
}

/// `analysis` with `references` resolved and recorded as dependencies. A
/// reference that names no asset fails on its field.
pub fn resolve_references(
    request: &ImportAnalyzeRequest,
    analysis: ImportAnalysis,
    references: Vec<FieldReference>,
) -> Result<ImportAnalysis, AssetRegistryError> {
    if let Some(unresolved) = references
        .iter()
        .find(|field| request.resolve_asset_reference(&field.reference).is_none())
    {
        return Err(field_error(
            &unresolved.field,
            format!("'{}' names no asset in the project", unresolved.reference),
        ));
    }
    Ok(analysis.with_resolved_asset_references(request, references.into_iter().map(|field| field.reference))?)
}

/// The asset `reference`, named by the source field `field`, as analysis
/// resolved it.
pub fn resolved_reference(
    request: &ImportExecuteRequest,
    field: &str,
    reference: &str,
) -> Result<AssetId, AssetRegistryError> {
    request
        .resolve_asset_reference(reference)
        .ok_or_else(|| field_error(field, format!("'{reference}' was not resolved during analysis")))
}
