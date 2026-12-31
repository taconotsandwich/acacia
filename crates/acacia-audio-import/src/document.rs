//! Parses, validates, and bakes an audio document with its runtime type, so
//! authored sources and the binary loaders share one schema.

use acacia_audio_core::engine::AssetReferences;
use acacia_audio_core::engine::Validate;
use std::fs;
use std::marker::PhantomData;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use acacia_asset::{AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult};
use acacia_audio_core::AudioError;
use acacia_audio_event_model::engine::event_definition;
use acacia_audio_event_model::event::AudioEventLoader;
use acacia_audio_event_model::schema::{
    AudioConversionProfile, AudioLanguageVariants, AudioLanguageVariantsDefinition, AudioStateGroup,
    MidiSamplerDocument,
};
use acacia_audio_event_model::{AudioEvent, AudioEventDefinition};
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_spatial::schema::{AudioReflectSettings, AudioSurfaceMaterial, AudioSurfaceMaterialDefinition};
use acacia_core::Asset;
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use serde::Serialize;
use serde::de::DeserializeOwned;
use toml::de::{DeTable, DeValue};

use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed::write_typed_acaciadata;
use acacia_import_core::typed_data::{
    FieldReference, TypedDataImporter, field_error, import_analysis, resolve_references, resolved_reference,
};

pub(super) fn importers() -> Vec<Arc<dyn TypedDataImporter>> {
    vec![
        Arc::new(DocumentImporter::<AudioEventDefinition>::new()),
        Arc::new(DocumentImporter::<AudioSnapshot>::new()),
        Arc::new(DocumentImporter::<AudioStateGroup>::new()),
        Arc::new(DocumentImporter::<AudioSurfaceMaterialDefinition>::new()),
        Arc::new(DocumentImporter::<AudioConversionProfile>::new()),
        Arc::new(DocumentImporter::<AudioLanguageVariantsDefinition>::new()),
        Arc::new(DocumentImporter::<AudioReflectSettings>::new()),
        Arc::new(DocumentImporter::<MidiSamplerDocument>::new()),
    ]
}

/// What importing needs of a document beyond its serde form.
trait AudioDocument: Serialize + DeserializeOwned {
    /// What the runtime loads it as.
    type Asset: Asset;

    fn check(&self) -> Result<(), AudioError>;

    /// Check what it nests by the rule the runtime starts events by. `own` is
    /// its key, and `load` reads the event a reference names, with its key.
    fn check_nesting(
        &self,
        _own: &str,
        _load: impl FnMut(&str) -> Option<(String, AudioEventDefinition)>,
    ) -> Result<(), AudioError> {
        Ok(())
    }

    /// Check it against the documents it starts, as they imported. `load`
    /// reads the one a reference names as an event: `None` when it has not
    /// imported, and an error when it is no event.
    fn check_started(
        &self,
        _load: impl Fn(&str) -> Option<Result<AudioEventDefinition, AssetError>>,
    ) -> Result<(), AudioError> {
        Ok(())
    }

    /// The asset references it holds, which bake to asset IDs.
    fn references_mut(&mut self) -> Vec<&mut String> {
        Vec::new()
    }
}

impl AudioDocument for AudioEventDefinition {
    type Asset = AudioEvent;

    fn check(&self) -> Result<(), AudioError> {
        self.validate()
    }

    fn check_nesting(
        &self,
        own: &str,
        load: impl FnMut(&str) -> Option<(String, AudioEventDefinition)>,
    ) -> Result<(), AudioError> {
        self.validate_nesting(own, load)
    }

    fn check_started(
        &self,
        load: impl Fn(&str) -> Option<Result<AudioEventDefinition, AssetError>>,
    ) -> Result<(), AudioError> {
        self.validate_event_targets(|reference| Some(load(reference)?.is_ok()))?;
        self.validate_child_overrides(|reference| load(reference)?.ok())
    }

    fn references_mut(&mut self) -> Vec<&mut String> {
        self.asset_references_mut()
    }
}

impl AudioDocument for AudioSnapshot {
    type Asset = Self;

    fn check(&self) -> Result<(), AudioError> {
        self.validate()
    }
}

impl AudioDocument for AudioStateGroup {
    type Asset = Self;

    fn check(&self) -> Result<(), AudioError> {
        self.validate()
    }

    fn references_mut(&mut self) -> Vec<&mut String> {
        self.asset_references_mut()
    }
}

impl AudioDocument for AudioSurfaceMaterialDefinition {
    type Asset = AudioSurfaceMaterial;

    fn check(&self) -> Result<(), AudioError> {
        self.validate()
    }
}

impl AudioDocument for AudioConversionProfile {
    type Asset = Self;

    fn check(&self) -> Result<(), AudioError> {
        self.validate()
    }
}

impl AudioDocument for AudioLanguageVariantsDefinition {
    type Asset = AudioLanguageVariants;

    fn check(&self) -> Result<(), AudioError> {
        self.validate()
    }

    fn references_mut(&mut self) -> Vec<&mut String> {
        self.asset_references_mut()
    }
}

impl AudioDocument for AudioReflectSettings {
    type Asset = Self;

    fn check(&self) -> Result<(), AudioError> {
        self.validate()
    }
}

impl AudioDocument for MidiSamplerDocument {
    type Asset = Self;

    fn check(&self) -> Result<(), AudioError> {
        self.validate()
    }

    fn references_mut(&mut self) -> Vec<&mut String> {
        self.asset_references_mut()
    }
}

struct DocumentImporter<T>(PhantomData<fn() -> T>);

impl<T> DocumentImporter<T> {
    fn new() -> Self {
        Self(PhantomData)
    }
}

impl<T: AudioDocument> TypedDataImporter for DocumentImporter<T> {
    fn type_name(&self) -> &'static str {
        T::Asset::TYPE_NAME
    }

    fn references(&self, source: AcaciaDataSource<'_>) -> Result<Vec<FieldReference>, AssetRegistryError> {
        let mut document = read_document::<T>(&source)?;
        Ok(field_references(&mut document, source.text()))
    }

    /// Its references as dependencies, held to the nesting rule. The sources
    /// of the events it nests are what the rule reads, so they are inputs: an
    /// edit to any of them imports it again.
    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let mut document = read_document::<T>(&source)?;
        let analysis = resolve_references(
            request,
            import_analysis(&self.action())?,
            field_references(&mut document, source.text()),
        )?;
        let mut nested = Vec::new();
        document
            .check_nesting(&request.source_key().to_string(), |reference| {
                let (key, path, event) = project_event(request, reference)?;
                nested.push(path);
                Some((key, event))
            })
            .map_err(|error| validation_error(source.path(), error))?;
        nested.sort();
        nested.dedup();
        Ok(analysis.with_source_inputs(nested)?)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        let mut document = read_document::<T>(&source)?;
        document
            .check_started(|reference| imported_event(request, reference))
            .map_err(|error| validation_error(source.path(), error))?;
        let fields = named_references(source.text());
        for reference in document.references_mut() {
            let id = resolved_reference(request, field_of(&fields, reference), reference)?;
            *reference = id.to_string();
        }
        let value =
            acacia_binary::to_value(&document).map_err(|error| AssetRegistryError::Import(error.to_string()))?;
        write_typed_acaciadata(request, T::Asset::TYPE_NAME.to_string(), value)
    }
}

/// The document `source` holds, typed and validated. It deserializes from the
/// source text so a failure keeps the span that names its field.
fn read_document<T: AudioDocument>(source: &AcaciaDataSource<'_>) -> Result<T, AssetRegistryError> {
    let text = source.text();
    let document = toml::from_str::<T>(text).map_err(|error| parse_error(source.path(), text, &error))?;
    document
        .check()
        .map_err(|error| validation_error(source.path(), error))?;
    Ok(document)
}

/// Each asset reference of `document`, with the source field that names it.
fn field_references<T: AudioDocument>(document: &mut T, text: &str) -> Vec<FieldReference> {
    let fields = named_references(text);
    document
        .references_mut()
        .into_iter()
        .map(|reference| FieldReference::new(field_of(&fields, reference), reference.as_str()))
        .collect()
}

/// The event document of the project `reference` names, as its source stands:
/// the key that identifies it however it is named, its path, and the event.
/// Anything else, or a source that does not read as an event, nests nothing
/// here and is its own import's to judge.
fn project_event(request: &ImportAnalyzeRequest, reference: &str) -> Option<(String, PathBuf, AudioEventDefinition)> {
    let id = request.resolve_asset_reference(reference)?;
    let key = request
        .asset_ids_by_key()
        .iter()
        .find_map(|(key, known)| (*known == id).then_some(key))?;
    if key.scheme() != "project" || key.fragment().is_some() {
        return None;
    }
    let path = Path::new(request.asset_root()).join(key.path_without_scheme().strip_prefix("assets/")?);
    let text = fs::read_to_string(&path).ok()?;
    let source = AcaciaDataSource::parse(path.to_str()?, &text).ok()?;
    if source.type_name().ok()? != AudioEvent::TYPE_NAME {
        return None;
    }
    let event = source.deserialize().ok()?;
    Some((key.to_string(), path, event))
}

/// What `reference` imported to, read by the loader the runtime reads an event
/// with, which fails on anything else. `None` for one not imported yet, which
/// is left to the checks of references.
fn imported_event(request: &ImportExecuteRequest, reference: &str) -> Option<Result<AudioEventDefinition, AssetError>> {
    let id = request.resolve_asset_reference(reference)?;
    let bytes = request.read_asset_dependency(id).ok()?;
    let event = AudioEventLoader.load(&bytes, &mut LoadContext::new(id));
    Some(event.map(|event| AudioEventDefinition::clone(event_definition(&event))))
}

/// A parse failure on the field it names, or the bare error of a source that
/// is not TOML at all, which already carries its line and column.
fn parse_error(path: &str, text: &str, error: &toml::de::Error) -> AssetRegistryError {
    let message = error.message();
    let (field, reason) = split_field(message).map_or_else(
        || {
            let field = error
                .span()
                .and_then(|span| field_at_span(text, &span))
                .unwrap_or_default();
            (field, message)
        },
        |(field, reason)| (field.to_string(), reason),
    );
    let field = match missing_field(reason) {
        Some(missing) if field.is_empty() => missing.to_string(),
        Some(missing) => format!("{field}.{missing}"),
        None => field,
    };
    if field.is_empty() {
        return AssetRegistryError::Import(format!("failed to parse '{path}': {error}"));
    }
    field_error(field, reason)
}

fn validation_error(path: &str, error: AudioError) -> AssetRegistryError {
    match error {
        AudioError::InvalidEvent(message) => match split_field(&message).or_else(|| split_nested_field(&message)) {
            Some((field, reason)) => field_error(field, reason),
            None => AssetRegistryError::Import(format!("{path}: {message}")),
        },
        AudioError::InvalidParameter { name, reason } => field_error(name, reason),
        other => AssetRegistryError::Import(format!("{path}: {other}")),
    }
}

/// `field: reason`, the convention of audio validation messages.
fn split_field(message: &str) -> Option<(&str, &str)> {
    message.split_once(": ").filter(|(field, _)| is_field_path(field))
}

/// `field.reason`, which a parent's field prefix makes of a child's message
/// with no field of its own.
fn split_nested_field(message: &str) -> Option<(&str, &str)> {
    let head = message.split_whitespace().next()?;
    let (field, _) = head.rsplit_once('.')?;
    let reason = &message[field.len() + 1..];
    is_field_path(field).then_some((field, reason))
}

fn is_field_path(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '[' | ']'))
}

/// The field serde reports absent, as in ``missing field `bus` ``.
fn missing_field(reason: &str) -> Option<&str> {
    reason.strip_prefix("missing field `")?.split('`').next()
}

/// The path of the deepest source field at `span`. A table's own span can
/// cover only its header, so this searches every field rather than only those
/// within a matching parent.
fn field_at_span(text: &str, span: &Range<usize>) -> Option<String> {
    let document = DeTable::parse(text).ok()?;
    let mut best: Option<(usize, String)> = None;
    visit_table(document.get_ref(), "", &mut |path, value_span, depth| {
        let contains = value_span.start <= span.start && span.end <= value_span.end;
        if contains && best.as_ref().is_none_or(|(deepest, _)| depth >= *deepest) {
            best = Some((depth, path.to_string()));
        }
    });
    best.map(|(_, path)| path)
}

/// Every field path of a source that holds a string value, with that value.
fn named_references(text: &str) -> Vec<(String, String)> {
    let mut fields = Vec::new();
    if let Ok(document) = DeTable::parse(text) {
        visit_strings(document.get_ref(), "", &mut fields);
    }
    fields
}

fn field_of<'a>(fields: &'a [(String, String)], reference: &str) -> &'a str {
    fields
        .iter()
        .find(|(_, value)| value == reference)
        .map_or("", |(field, _)| field)
}

fn join(prefix: &str, key: &str) -> String {
    if prefix.is_empty() {
        key.to_string()
    } else {
        format!("{prefix}.{key}")
    }
}

fn visit_table(table: &DeTable<'_>, prefix: &str, visit: &mut impl FnMut(&str, Range<usize>, usize)) {
    for (key, value) in table {
        visit_value(&join(prefix, key.get_ref()), value, 0, visit);
    }
}

fn visit_value(
    path: &str,
    value: &toml::Spanned<DeValue<'_>>,
    depth: usize,
    visit: &mut impl FnMut(&str, Range<usize>, usize),
) {
    visit(path, value.span(), path.split('.').count() + depth);
    match value.get_ref() {
        DeValue::Table(table) => visit_table(table, path, visit),
        DeValue::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                visit_value(&format!("{path}[{index}]"), item, depth + 1, visit);
            }
        }
        _ => {}
    }
}

fn visit_strings(table: &DeTable<'_>, prefix: &str, fields: &mut Vec<(String, String)>) {
    for (key, value) in table {
        visit_string_value(join(prefix, key.get_ref()), value, fields);
    }
}

fn visit_string_value(path: String, value: &toml::Spanned<DeValue<'_>>, fields: &mut Vec<(String, String)>) {
    match value.get_ref() {
        DeValue::String(text) => fields.push((path, text.to_string())),
        DeValue::Table(table) => visit_strings(table, &path, fields),
        DeValue::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                visit_string_value(format!("{path}[{index}]"), item, fields);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
#[path = "tests/document/mod.rs"]
mod tests;
