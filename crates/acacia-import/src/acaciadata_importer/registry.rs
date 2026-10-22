//! The importers of `.acaciadata` types, by `type` header.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
};

use super::ACACIADATA_IMPORTER_ALGORITHM;
use super::source::AcaciaDataSource;

/// Imports the `.acaciadata` sources whose `type` header names it. The
/// `.acaciadata` importer reads and parses each source once, reads its header
/// and hands the parsed source to the importer of its type; a type with none
/// bakes as generic typed data.
pub(crate) trait TypedDataImporter: Send + Sync {
    /// The `type` header of the sources it imports.
    fn type_name(&self) -> &'static str;

    /// What selects how this type's sources import, as part of their import
    /// action: when it changes, they import again.
    fn action(&self) -> String {
        format!("type:{}", self.type_name())
    }

    /// The analysis of `source`: its import action, with the assets it
    /// references or depends on. By default, [`Self::action`] and no assets.
    fn analyze(
        &self,
        _request: &ImportAnalyzeRequest,
        _source: AcaciaDataSource<'_>,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        import_analysis(&self.action())
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError>;
}

/// An analysis whose import action is `action`, under the `.acaciadata`
/// importer's algorithm.
pub(crate) fn import_analysis(action: &str) -> Result<ImportAnalysis, AssetRegistryError> {
    Ok(ImportAnalysis::new(format!(
        "{ACACIADATA_IMPORTER_ALGORITHM}|{action}"
    ))?)
}

/// The typed data importers, one per `type` header.
#[derive(Default)]
pub(super) struct TypedDataImporters(HashMap<&'static str, Arc<dyn TypedDataImporter>>);

impl TypedDataImporters {
    /// Import the sources of `importer`'s type with it, in place of the
    /// importer of that type before.
    pub(super) fn insert(&mut self, importer: Arc<dyn TypedDataImporter>) {
        self.0.insert(importer.type_name(), importer);
    }

    pub(super) fn get(&self, type_name: &str) -> Option<&Arc<dyn TypedDataImporter>> {
        self.0.get(type_name)
    }
}

/// A type an engine package imports, where that package is not enabled or
/// not built: its sources fail to import rather than bake as generic data.
pub(super) struct UnavailableTypedData {
    pub(super) type_name: &'static str,
    pub(super) package: &'static str,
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
